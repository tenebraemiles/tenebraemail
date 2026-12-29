use crate::cache::CachedBodyPayload;
use crate::composer::BuiltOutgoingEmail;
use crate::config::AccountConfig;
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
use std::time::Duration;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JmapSession {
    api_url: String,
    primary_accounts: HashMap<String, String>,
}

fn build_http_client(strict_tls: bool) -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(25))
        .danger_accept_invalid_certs(!strict_tls)
        .user_agent("TenebraeMail/0.1")
        .build()
        .map_err(|e| MailError::Jmap(format!("Failed to build HTTP client: {e}")))
}

fn session_url(account: &AccountConfig) -> String {
    if let Some(ref url) = account.jmap_url {
        if !url.trim().is_empty() {
            return url.trim().to_string();
        }
    }
    let host = account.incoming_host.trim();
    if host.starts_with("https://") || host.starts_with("http://") {
        host.to_string()
    } else {
        format!("https://{host}/.well-known/jmap")
    }
}

async fn discover_session(
    client: &Client,
    account: &AccountConfig,
    token: &str,
) -> Result<(String, String)> {
    let url = session_url(account);
    let resp = client
        .get(&url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP session discovery failed: {e}")))?;

    if !resp.status().is_success() {
        return Err(MailError::Jmap(format!(
            "JMAP session endpoint returned HTTP {}",
            resp.status()
        )));
    }
    let session: JmapSession = resp
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP session JSON: {e}")))?;

    let primary_account_id = session
        .primary_accounts
        .get("urn:ietf:params:jmap:mail")
        .cloned()
        .ok_or_else(|| MailError::Jmap("No primary urn:ietf:params:jmap:mail account".into()))?;

    Ok((session.api_url, primary_account_id))
}

pub async fn test_connection(
    account: &AccountConfig,
    token: &str,
    strict_tls: bool,
) -> Result<String> {
    let client = build_http_client(strict_tls)?;
    let (api_url, jmap_acct) = discover_session(&client, account, token).await?;
    Ok(format!(
        "JMAP session authenticated (account {jmap_acct} at {api_url})"
    ))
}

pub async fn list_folders(
    account: &AccountConfig,
    token: &str,
    strict_tls: bool,
) -> Result<Vec<Folder>> {
    let client = build_http_client(strict_tls)?;
    let (api_url, jmap_acct) = discover_session(&client, account, token).await?;

    let body = json!({
        "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
        "methodCalls": [
            ["Mailbox/get", { "accountId": jmap_acct, "ids": null }, "m0"]
        ]
    });

    let resp: Value = client
        .post(&api_url)
        .bearer_auth(token)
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
    let client = build_http_client(strict_tls)?;
    let (api_url, jmap_acct) = discover_session(&client, account, token).await?;

    let body = json!({
        "using": ["urn:ietf:params:jmap:core", "urn:ietf:params:jmap:mail"],
        "methodCalls": [
            ["Email/query", {
                "accountId": jmap_acct,
                "filter": { "inMailbox": folder.remote_path },
                "sort": [{ "property": "receivedAt", "isAscending": false }],
                "limit": max_fetch
            }, "q0"],
            ["Email/get", {
                "accountId": jmap_acct,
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

    let resp: Value = client
        .post(&api_url)
        .bearer_auth(token)
        .json(&body)
        .send()
        .await
        .map_err(|e| MailError::Jmap(format!("JMAP Email/get failed: {e}")))?
        .json()
        .await
        .map_err(|e| MailError::Jmap(format!("Invalid JMAP Email/get JSON: {e}")))?;

    let list = resp["methodResponses"]
        .as_array()
        .and_then(|arr| arr.get(1))
        .and_then(|r| r[1]["list"].as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in list {
        let uid = item["id"].as_str().unwrap_or_default().to_string();
        if uid.is_empty() {
            continue;
        }
        let subject = item["subject"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("(No Subject)")
            .to_string();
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
    Ok(out)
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
    let (api_url, jmap_acct) = discover_session(&client, account, token).await?;

    let to_json: Vec<Value> = built
        .recipients
        .iter()
        .map(|r| json!({ "name": r.name, "email": r.address }))
        .collect();

    let body = json!({
        "using": [
            "urn:ietf:params:jmap:core",
            "urn:ietf:params:jmap:mail",
            "urn:ietf:params:jmap:submission"
        ],
        "methodCalls": [
            ["Identity/get", { "accountId": jmap_acct }, "i0"],
            ["Email/set", {
                "accountId": jmap_acct,
                "create": {
                    "draft1": {
                        "from": [{ "name": built.from.name, "email": built.from.address }],
                        "to": to_json,
                        "subject": subject,
                        "keywords": { "$seen": true },
                        "bodyValues": { "body": { "value": plain_body } },
                        "textBody": [{ "partId": "body", "type": "text/plain" }]
                    }
                }
            }, "e0"],
            ["EmailSubmission/set", {
                "accountId": jmap_acct,
                "create": {
                    "sub1": {
                        "emailId": "#draft1",
                        "envelope": {
                            "mailFrom": { "email": built.from.address },
                            "rcptTo": built.recipients.iter().map(|r| json!({ "email": r.address })).collect::<Vec<_>>()
                        }
                    }
                }
            }, "s0"]
        ]
    });

    let resp = client
        .post(&api_url)
        .bearer_auth(token)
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
    Ok(())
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
