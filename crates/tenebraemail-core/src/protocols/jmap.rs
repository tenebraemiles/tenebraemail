use crate::cache::CachedBodyPayload;
use crate::composer::BuiltOutgoingEmail;
use crate::config::{AccountAlias, AccountConfig};
use crate::error::{MailError, Result};
use crate::mime::ParsedEmail;
use crate::models::{
    EmailAddress, Folder, FolderRole, MessageEnvelope, MessageFlags, SecurityMetadata,
};
use crate::sanitize::make_snippet;
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JmapSession {
    api_url: String,
    primary_accounts: HashMap<String, String>,
}

#[derive(Debug, Clone)]
enum JmapAuth {
    Bearer(String),
    Basic { username: String, password: String },
}

impl JmapAuth {
    fn apply(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self {
            JmapAuth::Bearer(tok) => req.bearer_auth(tok),
            JmapAuth::Basic { username, password } => req.basic_auth(username, Some(password)),
        }
    }
}

#[derive(Clone)]
struct JmapSessionInfo {
    api_url: String,
    mail_account_id: String,
    submission_account_id: String,
    auth: JmapAuth,
}

static STRICT_JMAP_CLIENT: OnceLock<std::result::Result<Client, String>> = OnceLock::new();
static INSECURE_JMAP_CLIENT: OnceLock<std::result::Result<Client, String>> = OnceLock::new();
static JMAP_SESSION_CACHE: OnceLock<Mutex<HashMap<String, (Instant, JmapSessionInfo)>>> =
    OnceLock::new();

const JMAP_SESSION_TTL: Duration = Duration::from_secs(600);

fn build_http_client(strict_tls: bool) -> Result<Client> {
    let slot = if strict_tls {
        &STRICT_JMAP_CLIENT
    } else {
        &INSECURE_JMAP_CLIENT
    };
    let cached = slot.get_or_init(|| {
        Client::builder()
            .timeout(Duration::from_secs(25))
            .pool_max_idle_per_host(6)
            .danger_accept_invalid_certs(!strict_tls)
            .user_agent("TenebraeMail/0.4")
            .build()
            .map_err(|e| format!("Failed to build HTTP client: {e}"))
    });
    cached.clone().map_err(MailError::Jmap)
}

fn validate_jmap_https_url(raw: &str, label: &str) -> Result<String> {
    let parsed = url::Url::parse(raw.trim())
        .map_err(|e| MailError::Jmap(format!("Invalid {label} URL: {e}")))?;
    let scheme = parsed.scheme();
    #[cfg(not(test))]
    let allowed = scheme == "https";
    #[cfg(test)]
    let allowed = scheme == "https"
        || (scheme == "http"
            && matches!(parsed.host_str(), Some("localhost" | "127.0.0.1" | "::1")));
    if !allowed {
        return Err(MailError::Jmap(format!(
            "{label} URL must use HTTPS (got '{scheme}://')"
        )));
    }
    Ok(parsed.to_string())
}

pub(crate) fn session_url(account: &AccountConfig) -> String {
    if let Some(ref url) = account.jmap_url {
        if !url.trim().is_empty() {
            return url.trim().to_string();
        }
    }
    let host = account.incoming_host.trim();
    if host.starts_with("https://") || host.starts_with("http://") {
        host.to_string()
    } else if crate::protocols::autoconfig::is_fastmail_host(host)
        || crate::protocols::autoconfig::is_fastmail_host(&account.smtp_host)
    {
        "https://api.fastmail.com/jmap/session".to_string()
    } else {
        format!("https://{host}/.well-known/jmap")
    }
}

/// Builds candidate authentication strategies for JMAP in priority order:
/// - Fastmail API tokens (`fmu1-...`, `fmo1-...`), OAuth2 tokens, or long bearer tokens try
///   `Authorization: Bearer` first, then fall back to HTTP Basic Auth.
/// - Standard App Passwords (e.g. Fastmail 16-char app passwords) try HTTP Basic Auth with
///   `account.username` (and `account.email` if different) first, then fall back to Bearer.
fn candidate_jmap_auths(account: &AccountConfig, secret: &str) -> Vec<JmapAuth> {
    let trimmed = secret.trim();
    let looks_like_bearer = account.auth_method == crate::models::AuthMethod::OAuth2
        || trimmed.starts_with("fmu1-")
        || trimmed.starts_with("fmo1-")
        || trimmed.starts_with("fm1-")
        || trimmed.len() > 36;

    let mut basics = Vec::new();
    let uname = account.username.trim();
    let email = account.email.trim();
    if !uname.is_empty() {
        basics.push(JmapAuth::Basic {
            username: uname.to_string(),
            password: secret.to_string(),
        });
    }
    if !email.is_empty() && !email.eq_ignore_ascii_case(uname) {
        basics.push(JmapAuth::Basic {
            username: email.to_string(),
            password: secret.to_string(),
        });
    }

    let mut out = Vec::with_capacity(basics.len() + 1);
    if looks_like_bearer {
        out.push(JmapAuth::Bearer(secret.to_string()));
        out.extend(basics);
    } else {
        out.extend(basics);
        out.push(JmapAuth::Bearer(secret.to_string()));
    }
    out
}

async fn discover_session(
    client: &Client,
    account: &AccountConfig,
    token: &str,
) -> Result<JmapSessionInfo> {
    let url = validate_jmap_https_url(&session_url(account), "JMAP session")?;
    let cache_key = format!("{}|{}|{}", account.id, url, token.len());
    let cache = JMAP_SESSION_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some((ts, info)) = map.get(&cache_key) {
            if ts.elapsed() < JMAP_SESSION_TTL {
                return Ok(info.clone());
            }
        }
    }

    let auths = candidate_jmap_auths(account, token);
    let mut last_status = None;

    for auth in auths {
        let resp = auth
            .apply(client.get(&url))
            .send()
            .await
            .map_err(|e| MailError::Jmap(format!("JMAP session discovery failed: {e}")))?;

        let status = resp.status();
        if status.is_success() {
            let session: JmapSession = resp
                .json()
                .await
                .map_err(|e| MailError::Jmap(format!("Invalid JMAP session JSON: {e}")))?;

            let api_url = validate_jmap_https_url(&session.api_url, "JMAP API")?;

            let mail_account_id = session
                .primary_accounts
                .get("urn:ietf:params:jmap:mail")
                .or_else(|| session.primary_accounts.get("urn:ietf:params:jmap:submission"))
                .cloned()
                .ok_or_else(|| {
                    MailError::Jmap("No primary urn:ietf:params:jmap:mail account".into())
                })?;
            let submission_account_id = session
                .primary_accounts
                .get("urn:ietf:params:jmap:submission")
                .cloned()
                .unwrap_or_else(|| mail_account_id.clone());

            let info = JmapSessionInfo {
                api_url,
                mail_account_id,
                submission_account_id,
                auth,
            };
            if let Ok(mut map) = cache.lock() {
                if map.len() > 32 {
                    map.clear();
                }
                map.insert(cache_key, (Instant::now(), info.clone()));
            }
            return Ok(info);
        }
        last_status = Some(status);
        // Only retry alternate auth mode on HTTP 401/403 Unauthorized/Forbidden.
        if status != reqwest::StatusCode::UNAUTHORIZED && status != reqwest::StatusCode::FORBIDDEN {
            break;
        }
    }

    Err(MailError::Jmap(format!(
        "JMAP session endpoint returned HTTP {}",
        last_status
            .map(|s| s.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    )))
}

pub async fn test_connection(
    account: &AccountConfig,
    token: &str,
    strict_tls: bool,
) -> Result<String> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;
    Ok(format!(
        "JMAP session authenticated (account {} at {})",
        session.mail_account_id, session.api_url
    ))
}

pub async fn list_folders(
    account: &AccountConfig,
    token: &str,
    strict_tls: bool,
) -> Result<Vec<Folder>> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    let body = json!({
        "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
        "methodCalls": [
            ["Mailbox/get", { "accountId": session.mail_account_id, "ids": null }, "m0"]
        ]
    });

    let resp: Value = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP Mailbox/get failed: {e}")))?
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP response: {e}")))?;

    let list = resp["methodResponses"][0][1]["list"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    let mut folders = Vec::new();
    for item in list {
        let remote_id = item["id"].as_str().unwrap_or_default().to_string();
        let name = item["name"].as_str().unwrap_or("Folder").to_string();
        let role_str = item["role"].as_str().map(str::to_string);
        let role = FolderRole::from_name_or_attr(
            &name,
            &role_str.into_iter().collect::<Vec<_>>(),
        );
        let unread_count = item["unreadEmails"].as_u64().unwrap_or(0) as u32;
        let total_count = item["totalEmails"].as_u64().unwrap_or(0) as u32;

        folders.push(Folder {
            id: format!("{}:{}", account.id, remote_id),
            account_id: account.id.clone(),
            name: name.clone(),
            remote_path: remote_id,
            full_path: name,
            parent_path: None,
            depth: 0,
            selectable: true,
            has_children: false,
            role,
            unread_count,
            total_count,
            uid_validity: None,
            has_new_messages: false,
        });
    }
    Ok(folders)
}

pub async fn fetch_folder_messages(
    account: &AccountConfig,
    token: &str,
    folder: &Folder,
    max_fetch: usize,
    strict_tls: bool,
) -> Result<Vec<ParsedEmail>> {
    let (msgs, _) =
        fetch_folder_messages_page(account, token, folder, 0, max_fetch, strict_tls).await?;
    Ok(msgs)
}

/// Fetches a paginated slice of messages (`position = offset`, `limit = max_fetch`) sorted
/// newest-first from a JMAP mailbox, returning `(messages, has_more_older_on_server)`.
pub async fn fetch_folder_messages_page(
    account: &AccountConfig,
    token: &str,
    folder: &Folder,
    offset: usize,
    max_fetch: usize,
    strict_tls: bool,
) -> Result<(Vec<ParsedEmail>, bool)> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;
    fetch_folder_messages_on_session(&client, &session, account, folder, offset, max_fetch).await
}

async fn fetch_folder_messages_on_session(
    client: &Client,
    session: &JmapSessionInfo,
    account: &AccountConfig,
    folder: &Folder,
    offset: usize,
    max_fetch: usize,
) -> Result<(Vec<ParsedEmail>, bool)> {

    let body = json!({
        "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
        "methodCalls": [
            ["Email/query", {
                "accountId": session.mail_account_id,
                "filter": { "inMailbox": folder.remote_path },
                "sort": [{ "property": "receivedAt", "isAscending": false }],
                "position": offset,
                "limit": max_fetch,
                "calculateTotal": true
            }, "q0"],
            ["Email/get", {
                "accountId": session.mail_account_id,
                "#ids": { "resultOf": "q0", "name": "Email/query", "path": "/ids" },
                "properties": [
                    "id", "subject", "from", "to", "cc", "replyTo", "receivedAt",
                    "preview", "keywords", "hasAttachment", "size", "messageId",
                    "inReplyTo", "references", "textBody", "htmlBody", "bodyValues"
                ],
                "fetchTextBodyValues": true,
                "fetchHTMLBodyValues": true
            }, "g0"]
        ]
    });

    let resp: Value = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP Email/get failed: {e}")))?
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP Email/get JSON: {e}")))?;

    let total_opt = resp["methodResponses"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|r| r[1]["total"].as_u64())
        .map(|t| t as usize);

    let list = resp["methodResponses"]
        .as_array()
        .and_then(|arr| arr.get(1))
        .and_then(|r| r[1]["list"].as_array())
        .cloned()
        .unwrap_or_default();

    let fetched_len = list.len();
    let has_more = match total_opt {
        Some(total) => offset.saturating_add(fetched_len) < total,
        None => fetched_len >= max_fetch && max_fetch > 0,
    };

    let mut out = Vec::new();
    for item in list {
        let uid = item["id"].as_str().unwrap_or_default().to_string();
        if uid.is_empty() {
            continue;
        }
        let subject = item["subject"]
            .as_str()
            .map(crate::mime::normalize_subject)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "(No Subject)".to_string());
        let from = parse_jmap_addrs(&item["from"]);
        let to = parse_jmap_addrs(&item["to"]);
        let cc = parse_jmap_addrs(&item["cc"]);
        let reply_to = parse_jmap_addrs(&item["replyTo"]);
        let date = item["receivedAt"]
            .as_str()
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc))
            .unwrap_or_else(Utc::now);

        let kw = item["keywords"].as_object();
        let flags = MessageFlags {
            seen: kw.and_then(|m| m.get("$seen")).and_then(Value::as_bool).unwrap_or(false),
            flagged: kw.and_then(|m| m.get("$flagged")).and_then(Value::as_bool).unwrap_or(false),
            answered: kw.and_then(|m| m.get("$answered")).and_then(Value::as_bool).unwrap_or(false),
            deleted: false,
            draft: kw.and_then(|m| m.get("$draft")).and_then(Value::as_bool).unwrap_or(false),
        };

        let body_values = item["bodyValues"].as_object();
        let text_body = item["textBody"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|p| p["partId"].as_str())
            .and_then(|pid| body_values.and_then(|bv| bv.get(pid)))
            .and_then(|v| v["value"].as_str())
            .map(str::to_string);
        let raw_html_body = item["htmlBody"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|p| p["partId"].as_str())
            .and_then(|pid| body_values.and_then(|bv| bv.get(pid)))
            .and_then(|v| v["value"].as_str())
            .map(str::to_string);

        let snippet = item["preview"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| make_snippet(text_body.as_deref(), raw_html_body.as_deref(), 160));

        let env = MessageEnvelope {
            id: format!("{}:{}:{}", account.id, folder.id, uid),
            account_id: account.id.clone(),
            folder_id: folder.id.clone(),
            remote_uid: uid,
            message_id_header: item["messageId"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .map(|s| format!("<{s}>")),
            in_reply_to: item["inReplyTo"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_str)
                .map(|s| format!("<{s}>")),
            references: item["references"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| format!("<{s}>"))
                        .collect()
                })
                .unwrap_or_default(),
            subject,
            from,
            to,
            cc,
            reply_to,
            date,
            snippet,
            flags,
            has_attachments: item["hasAttachment"].as_bool().unwrap_or(false),
            has_body_cached: true,
            size_bytes: item["size"].as_u64().unwrap_or(0),
            is_pinned: false,
            security: SecurityMetadata {
                tls_encrypted: true,
                ..Default::default()
            },
        };

        out.push(ParsedEmail {
            envelope: env,
            body: CachedBodyPayload {
                text_body,
                raw_html_body,
            },
            attachments: Vec::new(),
        });
    }
    Ok((out, has_more))
}

/// Performs a full JMAP account sync (folders, sending identities/aliases, and recent messages)
/// reusing ONE HTTP client and ONE JMAP session discovery call, returning authoritative
/// `(folder_id, total_emails, unread_emails)` server counts alongside newly fetched messages.
pub async fn sync_account_single_session(
    account: &AccountConfig,
    token: &str,
    max_fetch: usize,
    strict_tls: bool,
) -> Result<(
    Vec<Folder>,
    Vec<AccountAlias>,
    Vec<ParsedEmail>,
    Vec<(String, u32, u32)>,
)> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    // Fetch mailboxes and sending identities together in a single JMAP round-trip.
    let meta_body = json!({
        "using": [
            "urn:ietf:params:jmap:core",
            "urn:ietf:params:jmap:mail",
            "urn:ietf:params:jmap:submission"
        ],
        "methodCalls": [
            ["Mailbox/get", { "accountId": session.mail_account_id, "ids": null }, "m0"],
            ["Identity/get", { "accountId": session.submission_account_id, "ids": null }, "i0"]
        ]
    });

    let meta_resp: Value = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&meta_body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP Mailbox/get + Identity/get failed: {e}")))?
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP metadata response: {e}")))?;

    let mb_list = meta_resp["methodResponses"]
        .as_array()
        .and_then(|arr| arr.iter().find(|r| r[2].as_str() == Some("m0")))
        .and_then(|r| r[1]["list"].as_array())
        .cloned()
        .unwrap_or_default();

    let mut folders = Vec::with_capacity(mb_list.len());
    let mut status_counts = Vec::with_capacity(mb_list.len());
    for item in mb_list {
        let remote_id = item["id"].as_str().unwrap_or_default().to_string();
        let name = item["name"].as_str().unwrap_or("Folder").to_string();
        let role_str = item["role"].as_str().map(str::to_string);
        let role = FolderRole::from_name_or_attr(
            &name,
            &role_str.into_iter().collect::<Vec<_>>(),
        );
        let unread_count = item["unreadEmails"].as_u64().unwrap_or(0) as u32;
        let total_count = item["totalEmails"].as_u64().unwrap_or(0) as u32;
        let folder_id = format!("{}:{}", account.id, remote_id);
        status_counts.push((folder_id.clone(), total_count, unread_count));

        folders.push(Folder {
            id: folder_id,
            account_id: account.id.clone(),
            name: name.clone(),
            remote_path: remote_id,
            full_path: name,
            parent_path: None,
            depth: 0,
            selectable: true,
            has_children: false,
            role,
            unread_count,
            total_count,
            uid_validity: None,
            has_new_messages: false,
        });
    }

    let id_list = meta_resp["methodResponses"]
        .as_array()
        .and_then(|arr| arr.iter().find(|r| r[2].as_str() == Some("i0")))
        .and_then(|r| r[1]["list"].as_array())
        .cloned()
        .unwrap_or_default();

    let primary_lower = account.email.trim().to_ascii_lowercase();
    let mut aliases = Vec::new();
    let mut seen_aliases = std::collections::HashSet::new();
    seen_aliases.insert(primary_lower);
    for item in id_list {
        let Some(email) = item["email"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if !seen_aliases.insert(email.to_ascii_lowercase()) {
            continue;
        }
        aliases.push(AccountAlias {
            email: email.to_string(),
            display_name: item["name"].as_str().unwrap_or("").trim().to_string(),
            reply_to: item["replyTo"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(|r| r["email"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            signature_plain: item["textSignature"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            jmap_identity_id: item["id"].as_str().map(str::to_string),
        });
    }

    let mut fetch_order: Vec<usize> = folders
        .iter()
        .enumerate()
        .filter(|(_, f)| f.selectable && f.total_count > 0)
        .map(|(idx, _)| idx)
        .collect();
    // Fetch Inbox and Custom folders before Archive/All Mail/Junk/Trash so cross-folder
    // notification attribution always prefers Inbox/Custom over Archive.
    fetch_order.sort_by_key(|&idx| match folders[idx].role {
        FolderRole::Inbox => 0u8,
        FolderRole::Custom => 1,
        FolderRole::Important | FolderRole::Starred => 2,
        FolderRole::Archive => 3,
        FolderRole::Sent => 4,
        FolderRole::Drafts => 5,
        FolderRole::Junk => 6,
        FolderRole::Trash => 7,
    });

    let mut all_msgs = Vec::new();
    for idx in fetch_order {
        let folder = &folders[idx];
        let folder_limit = if matches!(
            folder.role,
            FolderRole::Inbox | FolderRole::Sent | FolderRole::Drafts
        ) {
            max_fetch
        } else {
            max_fetch.min(25)
        };
        match fetch_folder_messages_on_session(
            &client,
            &session,
            account,
            folder,
            0,
            folder_limit,
        )
        .await
        {
            Ok((mut msgs, _)) => all_msgs.append(&mut msgs),
            Err(e) => {
                tracing::warn!(
                    "Skipping JMAP folder '{}' during sync: {e}",
                    folder.remote_path
                );
            }
        }
    }

    Ok((folders, aliases, all_msgs, status_counts))
}

/// Queries JMAP `Identity/get` (`urn:ietf:params:jmap:submission`) to discover all
/// sending identities / aliases configured on the account (e.g. Fastmail aliases,
/// custom domains, and wildcard catch-all `*@domain` identities).
pub async fn list_identities(
    account: &AccountConfig,
    token: &str,
    strict_tls: bool,
) -> Result<Vec<AccountAlias>> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    let body = json!({
        "using": [
            "urn:ietf:params:jmap:core",
            "urn:ietf:params:jmap:submission"
        ],
        "methodCalls": [
            ["Identity/get", { "accountId": session.submission_account_id, "ids": null }, "i0"]
        ]
    });

    let http_resp = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP Identity/get failed: {e}")))?;
    if !http_resp.status().is_success() {
        return Err(MailError::Jmap(format!(
            "JMAP Identity/get returned HTTP {}",
            http_resp.status()
        )));
    }
    let resp: Value = http_resp
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP Identity/get response: {e}")))?;

    if resp["methodResponses"][0][0].as_str() == Some("error") {
        let err_type = resp["methodResponses"][0][1]["type"]
            .as_str()
            .unwrap_or("unknown");
        let desc = resp["methodResponses"][0][1]["description"]
            .as_str()
            .unwrap_or("");
        return Err(MailError::Jmap(format!(
            "JMAP Identity/get error ({err_type}): {desc}"
        )));
    }

    let list = resp["methodResponses"][0][1]["list"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    let primary_lower = account.email.trim().to_ascii_lowercase();
    let mut aliases = Vec::new();
    let mut seen = std::collections::HashSet::new();
    seen.insert(primary_lower);

    for item in list {
        let Some(email) = item["email"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let lower = email.to_ascii_lowercase();
        if !seen.insert(lower) {
            continue;
        }
        let display_name = item["name"].as_str().unwrap_or("").trim().to_string();
        let reply_to = item["replyTo"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|r| r["email"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let signature_plain = item["textSignature"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let jmap_identity_id = item["id"].as_str().map(str::to_string);

        aliases.push(AccountAlias {
            email: email.to_string(),
            display_name,
            reply_to,
            signature_plain,
            jmap_identity_id,
        });
    }

    Ok(aliases)
}

/// Sends an email via JMAP (`Email/set` + `EmailSubmission/set`) when SMTP is not configured.
pub async fn send_email(
    account: &AccountConfig,
    token: &str,
    built: &BuiltOutgoingEmail,
    subject: &str,
    plain_body: &str,
    strict_tls: bool,
) -> Result<()> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    // Resolve matching JMAP identityId for the chosen From address / alias (exact or *@domain wildcard).
    let from_lower = built.from.address.trim().to_ascii_lowercase();
    let from_domain_wildcard = from_lower
        .split_once('@')
        .map(|(_, d)| format!("*@{d}"));

    let mut identity_id = account
        .aliases
        .iter()
        .find(|a| a.email.trim().eq_ignore_ascii_case(&from_lower))
        .or_else(|| {
            from_domain_wildcard.as_deref().and_then(|wc| {
                account
                    .aliases
                    .iter()
                    .find(|a| a.email.trim().eq_ignore_ascii_case(wc))
            })
        })
        .and_then(|a| a.jmap_identity_id.clone());

    if identity_id.is_none() {
        let id_body = json!({
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:submission"],
            "methodCalls": [["Identity/get", { "accountId": session.submission_account_id, "ids": null }, "i0"]]
        });
        if let Ok(r) = session
            .auth
            .apply(client.post(&session.api_url))
            .json(&id_body)
            .send()
            .await
        {
            if let Ok(v) = r.json::<Value>().await {
                if let Some(arr) = v["methodResponses"][0][1]["list"].as_array() {
                    identity_id = arr
                        .iter()
                        .find(|item| {
                            item["email"]
                                .as_str()
                                .map(|e| e.trim().eq_ignore_ascii_case(&from_lower))
                                .unwrap_or(false)
                        })
                        .or_else(|| {
                            from_domain_wildcard.as_deref().and_then(|wc| {
                                arr.iter().find(|item| {
                                    item["email"]
                                        .as_str()
                                        .map(|e| e.trim().eq_ignore_ascii_case(wc))
                                        .unwrap_or(false)
                                })
                            })
                        })
                        .or_else(|| arr.first())
                        .and_then(|item| item["id"].as_str())
                        .map(str::to_string);
                }
            }
        }
    }

    // Keep To and CC separate so BCC recipients are NEVER leaked in visible email headers.
    // BCC recipients are passed exclusively in EmailSubmission/set.envelope.rcptTo.
    let to_json: Vec<Value> = built
        .to
        .iter()
        .map(|r| json!({ "name": r.name, "email": r.address }))
        .collect();
    let cc_json: Vec<Value> = built
        .cc
        .iter()
        .map(|r| json!({ "name": r.name, "email": r.address }))
        .collect();

    let mut sub_obj = json!({
        "emailId": "#draft1",
        "envelope": {
            "mailFrom": { "email": built.from.address },
            "rcptTo": built.recipients.iter().map(|r| json!({ "email": r.address })).collect::<Vec<_>>()
        }
    });
    if let Some(id_val) = identity_id {
        sub_obj["identityId"] = json!(id_val);
    }

    let mut email_obj = json!({
        "from": [{ "name": built.from.name, "email": built.from.address }],
        "subject": subject,
        "keywords": { "$seen": true },
        "bodyValues": { "body": { "value": plain_body } },
        "textBody": [{ "partId": "body", "type": "text/plain" }]
    });
    if !to_json.is_empty() {
        email_obj["to"] = json!(to_json);
    }
    if !cc_json.is_empty() {
        email_obj["cc"] = json!(cc_json);
    }

    let body = json!({
        "using": [
            "urn:ietf:params:jmap:core",
            "urn:ietf:params:jmap:mail",
            "urn:ietf:params:jmap:submission"
        ],
        "methodCalls": [
            ["Email/set", {
                "accountId": session.mail_account_id,
                "create": {
                    "draft1": email_obj
                }
            }, "e0"],
            ["EmailSubmission/set", {
                "accountId": session.submission_account_id,
                "create": {
                    "sub1": sub_obj
                }
            }, "s0"]
        ]
    });

    let resp = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP submission failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(MailError::Jmap(format!(
            "JMAP submission returned HTTP {}",
            resp.status()
        )));
    }
    let resp_json: Value = resp
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP submission response: {e}")))?;
    if let Some(calls) = resp_json["methodResponses"].as_array() {
        for call in calls {
            let method = call[0].as_str().unwrap_or("");
            if method == "error" {
                let desc = call[1]["description"]
                    .as_str()
                    .or_else(|| call[1]["type"].as_str())
                    .unwrap_or("unknown JMAP error");
                return Err(MailError::Jmap(format!("JMAP send error: {desc}")));
            }
            if let Some(not_created) = call[1]["notCreated"].as_object() {
                if !not_created.is_empty() {
                    return Err(MailError::Jmap(format!(
                        "JMAP {method} rejected message: {not_created:?}"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Updates `$seen`, `$flagged`, and `$answered` keywords on a remote JMAP email via `Email/set`.
pub async fn update_message_flags(
    account: &AccountConfig,
    token: &str,
    email_id: &str,
    flags: MessageFlags,
    strict_tls: bool,
) -> Result<()> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    let mut patch = serde_json::Map::new();
    patch.insert(
        "keywords/$seen".to_string(),
        if flags.seen { json!(true) } else { Value::Null },
    );
    patch.insert(
        "keywords/$flagged".to_string(),
        if flags.flagged { json!(true) } else { Value::Null },
    );
    patch.insert(
        "keywords/$answered".to_string(),
        if flags.answered { json!(true) } else { Value::Null },
    );

    let body = json!({
        "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
        "methodCalls": [
            ["Email/set", {
                "accountId": session.mail_account_id,
                "update": {
                    email_id: Value::Object(patch)
                }
            }, "u0"]
        ]
    });

    let resp = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP Email/set flags failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(MailError::Jmap(format!(
            "JMAP Email/set flags returned HTTP {}",
            resp.status()
        )));
    }
    let json_resp: Value = resp
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP Email/set JSON: {e}")))?;
    if let Some(err_obj) = json_resp["methodResponses"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(|r| r[1]["notUpdated"].as_object())
        .and_then(|m| m.get(email_id))
    {
        return Err(MailError::Jmap(format!(
            "JMAP server rejected flag update: {err_obj}"
        )));
    }
    Ok(())
}

/// Sets or clears a single JMAP keyword (e.g. `"$seen"` or `"$flagged"`) across a batch of emails.
pub async fn set_messages_keyword(
    account: &AccountConfig,
    token: &str,
    email_ids: &[String],
    keyword: &str,
    enabled: bool,
    strict_tls: bool,
) -> Result<()> {
    if email_ids.is_empty() {
        return Ok(());
    }
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;
    let patch_key = format!("keywords/{keyword}");
    let patch_val = if enabled { json!(true) } else { Value::Null };

    for chunk in email_ids.chunks(200) {
        let mut updates = serde_json::Map::new();
        for id in chunk {
            let mut patch = serde_json::Map::new();
            patch.insert(patch_key.clone(), patch_val.clone());
            updates.insert(id.clone(), Value::Object(patch));
        }
        let body = json!({
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
            "methodCalls": [
                ["Email/set", {
                    "accountId": session.mail_account_id,
                    "update": Value::Object(updates)
                }, "u0"]
            ]
        });
        let resp = session
            .auth
            .apply(client.post(&session.api_url))
            .json(&body)
            .send()
            .await
            .map_err(|e| MailError::Jmap(format!("JMAP Email/set batch flags failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(MailError::Jmap(format!(
                "JMAP Email/set batch flags returned HTTP {}",
                resp.status()
            )));
        }
    }
    Ok(())
}

/// Moves a JMAP email into `trash_mailbox_id` (if provided) or permanently destroys it via `Email/set`.
pub async fn delete_or_trash_message(
    account: &AccountConfig,
    token: &str,
    email_id: &str,
    trash_mailbox_id: Option<&str>,
    strict_tls: bool,
) -> Result<()> {
    delete_or_trash_messages(
        account,
        token,
        &[email_id.to_string()],
        trash_mailbox_id,
        strict_tls,
    )
    .await
}

/// Moves a batch of JMAP emails into `trash_mailbox_id` (if provided) or permanently destroys them.
pub async fn delete_or_trash_messages(
    account: &AccountConfig,
    token: &str,
    email_ids: &[String],
    trash_mailbox_id: Option<&str>,
    strict_tls: bool,
) -> Result<()> {
    if email_ids.is_empty() {
        return Ok(());
    }
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;
    let trash_opt = trash_mailbox_id.filter(|s| !s.is_empty());

    for chunk in email_ids.chunks(200) {
        let call_args = if let Some(trash_id) = trash_opt {
            let mut updates = serde_json::Map::new();
            for id in chunk {
                updates.insert(
                    id.clone(),
                    json!({ "mailboxIds": { trash_id: true } }),
                );
            }
            json!({
                "accountId": session.mail_account_id,
                "update": Value::Object(updates)
            })
        } else {
            json!({
                "accountId": session.mail_account_id,
                "destroy": chunk
            })
        };

        let body = json!({
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
            "methodCalls": [
                ["Email/set", call_args, "d0"]
            ]
        });

        let resp = session
            .auth
            .apply(client.post(&session.api_url))
            .json(&body)
            .send()
            .await
            .map_err(|e| MailError::Jmap(format!("JMAP Email/set delete failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(MailError::Jmap(format!(
                "JMAP Email/set delete returned HTTP {}",
                resp.status()
            )));
        }
        let json_resp: Value = resp
            .json()
            .await
            .map_err(|e| MailError::Jmap(format!("Invalid JMAP Email/set JSON: {e}")))?;
        if let Some(first_resp) = json_resp["methodResponses"]
            .as_array()
            .and_then(|arr| arr.first())
        {
            if let Some(not_upd) = first_resp[1]["notUpdated"].as_object() {
                if !not_upd.is_empty() {
                    return Err(MailError::Jmap(format!(
                        "JMAP server failed to move {} message(s) to Trash",
                        not_upd.len()
                    )));
                }
            }
            if let Some(not_des) = first_resp[1]["notDestroyed"].as_object() {
                if !not_des.is_empty() {
                    return Err(MailError::Jmap(format!(
                        "JMAP server failed to destroy {} message(s)",
                        not_des.len()
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Moves a batch of JMAP emails into `target_mailbox_id` via `Email/set`.
pub async fn move_messages(
    account: &AccountConfig,
    token: &str,
    email_ids: &[String],
    target_mailbox_id: &str,
    strict_tls: bool,
) -> Result<()> {
    if email_ids.is_empty() || target_mailbox_id.is_empty() {
        return Ok(());
    }
    delete_or_trash_messages(account, token, email_ids, Some(target_mailbox_id), strict_tls).await
}

/// Saves (or replaces) a draft remotely in the JMAP Drafts mailbox with `$draft` & `$seen`
/// keywords, destroying any superseded `previous_email_id` in the same `Email/set` request.
/// Returns the newly created JMAP email ID.
pub async fn save_remote_draft(
    account: &AccountConfig,
    token: &str,
    drafts_mailbox_id: &str,
    draft: &crate::models::DraftMessage,
    previous_email_id: Option<&str>,
    strict_tls: bool,
) -> Result<String> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    let from_addr = draft
        .from
        .as_ref()
        .filter(|f| !f.address.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| {
            EmailAddress::new(Some(account.display_name.clone()), account.email.clone())
        });

    let map_list = |items: &[String]| -> Vec<Value> {
        items
            .iter()
            .filter_map(|s| crate::composer::validate_email_address(s).ok())
            .map(|a| json!({ "name": a.name, "email": a.address }))
            .collect()
    };

    let mut body_values = serde_json::Map::new();
    let mut text_parts = Vec::new();
    let mut html_parts = Vec::new();

    let plain_text = if draft.is_html && draft.plain_body.trim().is_empty() {
        crate::sanitize::html_to_plain_text(&draft.html_body)
    } else {
        draft.plain_body.clone()
    };
    body_values.insert("text".to_string(), json!({ "value": plain_text }));
    text_parts.push(json!({ "partId": "text", "type": "text/plain" }));

    if draft.is_html && !draft.html_body.trim().is_empty() {
        body_values.insert("html".to_string(), json!({ "value": draft.html_body }));
        html_parts.push(json!({ "partId": "html", "type": "text/html" }));
    }

    let mut create_obj = json!({
        "mailboxIds": { drafts_mailbox_id: true },
        "keywords": { "$draft": true, "$seen": true },
        "from": [{ "name": from_addr.name, "email": from_addr.address }],
        "to": map_list(&draft.to),
        "cc": map_list(&draft.cc),
        "bcc": map_list(&draft.bcc),
        "subject": draft.subject,
        "bodyValues": Value::Object(body_values),
        "textBody": text_parts,
    });
    if !html_parts.is_empty() {
        create_obj["htmlBody"] = Value::Array(html_parts);
    }

    let mut set_args = json!({
        "accountId": session.mail_account_id,
        "create": { "draft1": create_obj }
    });
    if let Some(prev) = previous_email_id.filter(|s| !s.trim().is_empty()) {
        set_args["destroy"] = json!([prev]);
    }

    let body = json!({
        "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
        "methodCalls": [
            ["Email/set", set_args, "sd0"]
        ]
    });

    let resp = session
        .auth
        .apply(client.post(&session.api_url))
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP save draft failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(MailError::Jmap(format!(
            "JMAP save draft returned HTTP {}",
            resp.status()
        )));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP save draft JSON: {e}")))?;
    let created_id = val["methodResponses"][0][1]["created"]["draft1"]["id"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| {
            MailError::Jmap(format!(
                "JMAP server did not create draft: {}",
                val["methodResponses"][0][1]["notCreated"]
            ))
        })?;
    Ok(created_id)
}

/// Permanently destroys all emails currently inside a JMAP mailbox (e.g. Trash).
pub async fn empty_mailbox(
    account: &AccountConfig,
    token: &str,
    mailbox_id: &str,
    strict_tls: bool,
) -> Result<usize> {
    let client = build_http_client(strict_tls)?;
    let session = discover_session(&client, account, token).await?;

    let mut total_destroyed = 0usize;
    loop {
        let query_body = json!({
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
            "methodCalls": [
                ["Email/query", {
                    "accountId": session.mail_account_id,
                    "filter": { "inMailbox": mailbox_id },
                    "limit": 250
                }, "q0"]
            ]
        });

        let resp = session
            .auth
            .apply(client.post(&session.api_url))
            .json(&query_body)
            .send()
            .await
            .map_err(|e| MailError::Jmap(format!("JMAP Email/query failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(MailError::Jmap(format!(
                "JMAP Email/query returned HTTP {}",
                resp.status()
            )));
        }
        let query_json: Value = resp
            .json()
            .await
            .map_err(|e| MailError::Jmap(format!("Invalid JMAP Email/query JSON: {e}")))?;
        let ids: Vec<String> = query_json["methodResponses"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|r| r[1]["ids"].as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();

        if ids.is_empty() {
            break;
        }

        let batch_len = ids.len();
        let destroy_body = json!({
            "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
            "methodCalls": [
                ["Email/set", {
                    "accountId": session.mail_account_id,
                    "destroy": ids
                }, "d0"]
            ]
        });
        let del_resp = session
            .auth
            .apply(client.post(&session.api_url))
            .json(&destroy_body)
            .send()
            .await
            .map_err(|e| MailError::Jmap(format!("JMAP Email/set destroy failed: {e}")))?;
        if !del_resp.status().is_success() {
            return Err(MailError::Jmap(format!(
                "JMAP Email/set destroy returned HTTP {}",
                del_resp.status()
            )));
        }
        let del_json: Value = del_resp
            .json()
            .await
            .map_err(|e| MailError::Jmap(format!("Invalid JMAP Email/set JSON: {e}")))?;
        let destroyed_now = del_json["methodResponses"]
            .as_array()
            .and_then(|arr| arr.first())
            .and_then(|r| r[1]["destroyed"].as_array())
            .map(Vec::len)
            .unwrap_or(0);
        total_destroyed += destroyed_now;
        if destroyed_now == 0 || batch_len < 250 {
            break;
        }
    }
    Ok(total_destroyed)
}

fn parse_jmap_addrs(val: &Value) -> Vec<EmailAddress> {
    val.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let email = a["email"].as_str()?;
                    let name = a["name"].as_str().map(str::to_string);
                    Some(EmailAddress::new(name, email))
                })
                .collect()
        })
        .unwrap_or_default()
}
