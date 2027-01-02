use crate::config::AccountConfig;
use crate::error::{MailError, Result};
use crate::mime::{parse_raw_email, ParsedEmail};
use crate::models::{AuthMethod, Folder, FolderRole, MessageFlags, TlsMode};
use crate::protocols::tls::{connect_implicit_tls, connect_tcp, upgrade_to_tls, IO_TIMEOUT};
use async_imap::types::Flag;
use async_imap::{Authenticator, Client, Session};
use futures_util::TryStreamExt;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;

type ImapTlsSession = Session<TlsStream<TcpStream>>;

struct XOAuth2Auth {
    payload: String,
    sent: bool,
}

impl Authenticator for XOAuth2Auth {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> Self::Response {
        if self.sent {
            // If server responds with a continuation error challenge, return empty line
            // per Gmail/RFC 7628 XOAUTH2 so the server finishes with tagged NO.
            String::new()
        } else {
            self.sent = true;
            self.payload.clone()
        }
    }
}

/// Establishes an authenticated TLS-encrypted IMAP4rev1 session (Implicit TLS or STARTTLS).
async fn connect_imap(
    account: &AccountConfig,
    secret: &str,
    strict_tls: bool,
) -> Result<ImapTlsSession> {
    let tls_stream = match account.incoming_tls {
        TlsMode::ImplicitTls => {
            connect_implicit_tls(&account.incoming_host, account.incoming_port, strict_tls).await?
        }
        TlsMode::StartTls => {
            let tcp = connect_tcp(&account.incoming_host, account.incoming_port).await?;
            let mut reader = BufReader::new(tcp);
            let mut greeting = String::new();
            timeout(IO_TIMEOUT, reader.read_line(&mut greeting))
                .await
                .map_err(|_| MailError::Imap("Timed out waiting for IMAP greeting".into()))??;
            if !greeting.starts_with("* OK") {
                return Err(MailError::Imap(format!(
                    "Unexpected IMAP greeting: {}",
                    greeting.trim()
                )));
            }
            reader
                .get_mut()
                .write_all(b"A001 STARTTLS\r\n")
                .await?;
            reader.get_mut().flush().await?;
            let mut resp = String::new();
            timeout(IO_TIMEOUT, reader.read_line(&mut resp))
                .await
                .map_err(|_| MailError::Imap("Timed out waiting for STARTTLS response".into()))??;
            if !resp.starts_with("A001 OK") {
                return Err(MailError::Imap(format!(
                    "IMAP server rejected STARTTLS: {}",
                    resp.trim()
                )));
            }
            let tcp = reader.into_inner();
            upgrade_to_tls(tcp, &account.incoming_host, strict_tls).await?
        }
    };

    let mut client = Client::new(tls_stream);
    // For implicit TLS we still need to consume the server greeting.
    if account.incoming_tls == TlsMode::ImplicitTls {
        let _ = client
            .read_response()
            .await
            .map_err(|e| MailError::Imap(format!("Failed reading IMAP greeting: {e}")))?;
    }

    let session = match account.auth_method {
        AuthMethod::Password => client
            .login(&account.username, secret)
            .await
            .map_err(|(e, _)| MailError::Imap(format!("IMAP login failed: {e}")))?,
        AuthMethod::OAuth2 => {
            if account
                .username
                .chars()
                .any(|c| matches!(c, '\x01' | '\r' | '\n' | '\0'))
                || secret
                    .chars()
                    .any(|c| matches!(c, '\x01' | '\r' | '\n' | '\0'))
            {
                return Err(MailError::Validation(
                    "IMAP XOAUTH2 credentials contain illegal control characters".into(),
                ));
            }
            let auth = XOAuth2Auth {
                payload: format!("user={}\x01auth=Bearer {}\x01\x01", account.username, secret),
                sent: false,
            };
            client
                .authenticate("XOAUTH2", auth)
                .await
                .map_err(|(e, _)| MailError::Imap(format!("IMAP XOAUTH2 failed: {e}")))?
        }
    };

    Ok(session)
}

/// Tests connectivity and authentication against an IMAP server.
pub async fn test_connection(
    account: &AccountConfig,
    secret: &str,
    strict_tls: bool,
) -> Result<String> {
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let caps = session
        .capabilities()
        .await
        .map_err(|e| MailError::Imap(format!("CAPABILITY failed: {e}")))?;
    let summary = format!(
        "IMAP connected over TLS ({} capabilities advertised)",
        caps.len()
    );
    let _ = session.logout().await;
    Ok(summary)
}

/// Lists remote IMAP mailboxes using an already-open session.
async fn list_folders_on_session(
    session: &mut ImapTlsSession,
    account: &AccountConfig,
) -> Result<Vec<Folder>> {
    let names_stream = session
        .list(None, Some("*"))
        .await
        .map_err(|e| MailError::Imap(format!("LIST failed: {e}")))?;
    let names: Vec<_> = names_stream
        .try_collect()
        .await
        .map_err(|e| MailError::Imap(format!("Reading LIST stream failed: {e}")))?;

    let mut folders = Vec::new();
    for mb in names {
        let delimiter = mb.delimiter().unwrap_or("/");
        let raw_remote = mb.name().to_string();
        // Normalize non-'/' IMAP hierarchy delimiters (like '.' on Dovecot/Cyrus) to '/' for full_path.
        let normalized_path = if delimiter != "/" && !delimiter.is_empty() {
            raw_remote.replace(delimiter, "/")
        } else {
            raw_remote.clone()
        };

        let attrs: Vec<String> = mb.attributes().iter().map(|a| format!("{a:?}")).collect();
        let is_noselect = attrs
            .iter()
            .any(|a| a.to_ascii_lowercase().contains("noselect"));

        // Skip Gmail's top-level container `[Gmail]` / `[Google Mail]`; its children are promoted cleanly.
        if raw_remote.eq_ignore_ascii_case("[gmail]")
            || raw_remote.eq_ignore_ascii_case("[google mail]")
        {
            continue;
        }

        let role = FolderRole::from_name_or_attr(&normalized_path, &attrs);
        let display_name = match role {
            FolderRole::Inbox => "Inbox".to_string(),
            _ => normalized_path
                .rsplit('/')
                .next()
                .unwrap_or(&normalized_path)
                .to_string(),
        };
        folders.push(Folder {
            id: format!("{}:{}", account.id, raw_remote),
            account_id: account.id.clone(),
            name: display_name,
            remote_path: raw_remote,
            full_path: normalized_path,
            parent_path: None,
            depth: 0,
            selectable: !is_noselect,
            has_children: false,
            role,
            unread_count: 0,
            total_count: 0,
            uid_validity: None,
            has_new_messages: false,
        });
    }
    Ok(crate::models::organize_folder_hierarchy(&account.id, folders))
}

/// Lists remote IMAP mailboxes and maps Special-Use attributes to semantic `FolderRole`s.
pub async fn list_folders(
    account: &AccountConfig,
    secret: &str,
    strict_tls: bool,
) -> Result<Vec<Folder>> {
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let folders = list_folders_on_session(&mut session, account).await?;
    let _ = session.logout().await;
    Ok(folders)
}

/// Fetches recent or new messages on an existing IMAP session using `BODY.PEEK[]`
/// (preserving unread `\Seen` flags) and sequence-windowing for huge mailboxes (e.g. Gmail).
async fn fetch_folder_on_session(
    session: &mut ImapTlsSession,
    account: &AccountConfig,
    folder: &Folder,
    since_uid: u32,
    max_fetch: usize,
) -> Result<Vec<ParsedEmail>> {
    let mailbox = session
        .select(&folder.remote_path)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{}' failed: {e}", folder.remote_path)))?;

    if mailbox.exists == 0 {
        return Ok(Vec::new());
    }

    let max_n = max_fetch.max(1) as u32;
    let fetches: Vec<_> = if since_uid == 0 {
        // Initial sync: fetch only the most recent `max_fetch` messages by sequence number!
        let start = mailbox.exists.saturating_sub(max_n.saturating_sub(1)).max(1);
        let range = format!("{start}:{}", mailbox.exists);
        let stream = session
            .fetch(&range, "(UID FLAGS BODY.PEEK[])")
            .await
            .map_err(|e| MailError::Imap(format!("FETCH {range} failed: {e}")))?;
        stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading FETCH stream failed: {e}")))?
    } else {
        // Incremental sync: fetch UIDs strictly greater than `since_uid`.
        let uid_range = format!("{}:*", since_uid.saturating_add(1));
        let stream = session
            .uid_fetch(&uid_range, "(UID FLAGS BODY.PEEK[])")
            .await
            .map_err(|e| MailError::Imap(format!("UID FETCH {uid_range} failed: {e}")))?;
        stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading UID FETCH stream failed: {e}")))?
    };

    let mut parsed = Vec::with_capacity(fetches.len());
    for fetch in fetches {
        let Some(uid) = fetch.uid else { continue };
        if since_uid > 0 && uid <= since_uid {
            continue;
        }
        let Some(raw) = fetch.body() else { continue };
        let flags = map_imap_flags(fetch.flags());
        if let Ok(email) = parse_raw_email(
            &account.id,
            &folder.id,
            &uid.to_string(),
            raw,
            flags,
            true,
        ) {
            parsed.push(email);
        }
    }

    Ok(parsed)
}

/// Synchronizes recent or new messages (above `since_uid`) from a single remote IMAP mailbox.
pub async fn fetch_folder_messages(
    account: &AccountConfig,
    secret: &str,
    folder: &Folder,
    since_uid: u32,
    max_fetch: usize,
    strict_tls: bool,
) -> Result<Vec<ParsedEmail>> {
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let msgs = fetch_folder_on_session(&mut session, account, folder, since_uid, max_fetch).await?;
    let _ = session.logout().await;
    Ok(msgs)
}

/// Fetches the next page of older messages (with UID strictly less than `before_uid`) from a
/// remote IMAP mailbox for infinite-scroll pagination.
///
/// Returns `(parsed_messages, has_more_older_on_server)`.
pub async fn fetch_older_folder_messages(
    account: &AccountConfig,
    secret: &str,
    folder: &Folder,
    before_uid: u32,
    max_fetch: usize,
    strict_tls: bool,
) -> Result<(Vec<ParsedEmail>, bool)> {
    if before_uid <= 1 || max_fetch == 0 {
        return Ok((Vec::new(), false));
    }
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let mailbox = session
        .select(&folder.remote_path)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{}' failed: {e}", folder.remote_path)))?;
    if mailbox.exists == 0 {
        let _ = session.logout().await;
        return Ok((Vec::new(), false));
    }

    let search_query = format!("UID 1:{}", before_uid - 1);
    let uid_set = session
        .uid_search(&search_query)
        .await
        .map_err(|e| MailError::Imap(format!("UID SEARCH {search_query} failed: {e}")))?;

    let mut older_uids: Vec<u32> = uid_set
        .into_iter()
        .filter(|&u| u > 0 && u < before_uid)
        .collect();
    older_uids.sort_unstable_by(|a, b| b.cmp(a));

    if older_uids.is_empty() {
        let _ = session.logout().await;
        return Ok((Vec::new(), false));
    }

    let has_more = older_uids.len() > max_fetch;
    older_uids.truncate(max_fetch);

    let uid_list: String = older_uids
        .iter()
        .map(|u| u.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let fetches: Vec<_> = {
        let stream = session
            .uid_fetch(&uid_list, "(UID FLAGS BODY.PEEK[])")
            .await
            .map_err(|e| MailError::Imap(format!("UID FETCH older batch failed: {e}")))?;
        stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading older UID FETCH stream failed: {e}")))?
    };
    let _ = session.logout().await;

    let mut parsed = Vec::with_capacity(fetches.len());
    for fetch in fetches {
        let Some(uid) = fetch.uid else { continue };
        let Some(raw) = fetch.body() else { continue };
        let flags = map_imap_flags(fetch.flags());
        if let Ok(email) = parse_raw_email(
            &account.id,
            &folder.id,
            &uid.to_string(),
            raw,
            flags,
            true,
        ) {
            parsed.push(email);
        }
    }

    Ok((parsed, has_more))
}

/// Reuses a single TLS IMAP session to list remote folders, query authoritative
/// `STATUS (MESSAGES UNSEEN UIDNEXT)` across **all** selectable folders (skipping
/// `SELECT`/`FETCH` for folders with no new UIDs), and fetch new messages for every
/// folder that has unread/new items.
///
/// Returns `(folders, newly_fetched_messages, authoritative_status_counts)` where each
/// status tuple is `(folder_id, total_messages, unseen_messages)`.
pub async fn sync_account_single_session<F>(
    account: &AccountConfig,
    secret: &str,
    max_fetch_per_folder: usize,
    strict_tls: bool,
    mut highest_uid_for_folder: F,
) -> Result<(Vec<Folder>, Vec<ParsedEmail>, Vec<(String, u32, u32)>)>
where
    F: FnMut(&str) -> u32,
{
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let mut folders = list_folders_on_session(&mut session, account).await?;

    // Pass 1 (no mailbox selected — RFC 3501 compliant):
    // Fast STATUS check across EVERY selectable folder to refresh server unread counts
    // and determine which folders actually have new messages to fetch.
    let mut folders_to_fetch: Vec<(usize, u32, usize)> = Vec::new();
    let mut status_counts: Vec<(String, u32, u32)> = Vec::new();

    for (idx, folder) in folders.iter_mut().enumerate() {
        if !folder.selectable {
            continue;
        }
        let since_uid = highest_uid_for_folder(&folder.id);
        let is_primary = matches!(
            folder.role,
            FolderRole::Inbox | FolderRole::Sent | FolderRole::Drafts
        );
        let fetch_limit = if is_primary {
            max_fetch_per_folder
        } else {
            max_fetch_per_folder.min(25)
        };

        match session
            .status(&folder.remote_path, "(MESSAGES UNSEEN UIDNEXT)")
            .await
        {
            Ok(mbox) => {
                folder.total_count = mbox.exists;
                if let Some(unseen) = mbox.unseen {
                    folder.unread_count = unseen;
                    status_counts.push((folder.id.clone(), mbox.exists, unseen));
                }
                let has_new_uids = if mbox.exists == 0 {
                    false
                } else if since_uid == 0 {
                    true
                } else if let Some(uid_next) = mbox.uid_next {
                    uid_next > since_uid.saturating_add(1)
                } else {
                    true
                };
                if has_new_uids {
                    folders_to_fetch.push((idx, since_uid, fetch_limit));
                }
            }
            Err(e) => {
                tracing::debug!(
                    "STATUS failed for IMAP folder '{}', will attempt direct sync: {e}",
                    folder.remote_path
                );
                // Fall back to direct SELECT/FETCH if STATUS isn't supported for this folder.
                folders_to_fetch.push((idx, since_uid, fetch_limit));
            }
        }
    }

    // Pass 2: Fetch new messages from every folder that has new UIDs (prioritizing Inbox first).
    folders_to_fetch.sort_by_key(|(idx, _, _)| match folders[*idx].role {
        FolderRole::Inbox => 0u8,
        FolderRole::Sent => 1,
        FolderRole::Drafts => 2,
        FolderRole::Important | FolderRole::Starred => 3,
        FolderRole::Custom => 4,
        FolderRole::Archive => 5,
        FolderRole::Junk => 6,
        FolderRole::Trash => 7,
    });

    let mut all_msgs = Vec::new();
    for (idx, since_uid, fetch_limit) in folders_to_fetch {
        let folder = &folders[idx];
        match fetch_folder_on_session(&mut session, account, folder, since_uid, fetch_limit).await {
            Ok(mut msgs) => {
                all_msgs.append(&mut msgs);
            }
            Err(e) => {
                tracing::warn!(
                    "Skipping IMAP folder '{}' during sync: {e}",
                    folder.remote_path
                );
            }
        }
    }

    let _ = session.logout().await;
    Ok((folders, all_msgs, status_counts))
}

/// Permanently expunges a `\Deleted` message on the currently selected mailbox,
/// preferring RFC 4315 `UID EXPUNGE` and falling back to `EXPUNGE`.
async fn expunge_uid_on_session(session: &mut ImapTlsSession, remote_uid: &str) -> Result<()> {
    let uid_expunge_done = {
        match session.uid_expunge(remote_uid).await {
            Ok(stream) => {
                let _: Vec<_> = stream.try_collect().await.map_err(|e| {
                    MailError::Imap(format!("Reading UID EXPUNGE stream failed: {e}"))
                })?;
                true
            }
            Err(_) => false,
        }
    };
    if uid_expunge_done {
        return Ok(());
    }
    let stream = session
        .expunge()
        .await
        .map_err(|e| MailError::Imap(format!("EXPUNGE failed: {e}")))?;
    let _: Vec<_> = stream
        .try_collect()
        .await
        .map_err(|e| MailError::Imap(format!("Reading EXPUNGE stream failed: {e}")))?;
    Ok(())
}

/// Queries authoritative `(MESSAGES, UNSEEN)` counts for `status_folders` on an active IMAP session.
async fn collect_status_counts_on_session(
    session: &mut ImapTlsSession,
    selected_folder: &str,
    status_folders: &[String],
) -> Vec<(String, u32, u32)> {
    let mut updated_counts = Vec::new();
    for target in status_folders {
        if target == selected_folder {
            // RFC 3501: avoid STATUS on the currently selected mailbox; query via UID SEARCH instead.
            if let (Ok(all_uids), Ok(unseen_uids)) = (
                session.uid_search("ALL").await,
                session.uid_search("UNSEEN").await,
            ) {
                updated_counts.push((
                    target.clone(),
                    all_uids.len() as u32,
                    unseen_uids.len() as u32,
                ));
            }
        } else if let Ok(mbox) = session.status(target, "(MESSAGES UNSEEN)").await {
            if let Some(unseen) = mbox.unseen {
                updated_counts.push((target.clone(), mbox.exists, unseen));
            }
        }
    }
    updated_counts
}

fn validate_imap_uid(uid: &str) -> Result<String> {
    let trimmed = uid.trim();
    let parsed: u32 = trimmed
        .parse()
        .map_err(|_| MailError::Validation(format!("Invalid IMAP UID: '{trimmed}'")))?;
    if parsed == 0 {
        return Err(MailError::Validation("IMAP UID must be non-zero".into()));
    }
    Ok(parsed.to_string())
}

fn validate_imap_uids(uids: &[String]) -> Result<Vec<String>> {
    uids.iter().map(|u| validate_imap_uid(u)).collect()
}

fn validate_draft_id(draft_id: &str) -> Result<&str> {
    let trimmed = draft_id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(MailError::Validation(
            "Invalid draft ID characters".into(),
        ));
    }
    Ok(trimmed)
}

/// Updates `\Seen` / `\Flagged` / `\Deleted` flags on a remote IMAP message and
/// immediately checks authoritative `(MESSAGES UNSEEN)` counts for `status_folders`
/// (e.g. Gmail's `[Gmail]/All Mail` and `INBOX`) on the same IMAP session.
pub async fn update_remote_flags_and_check_status(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    remote_uid: &str,
    flags: MessageFlags,
    status_folders: &[String],
    strict_tls: bool,
) -> Result<Vec<(String, u32, u32)>> {
    let remote_uid = validate_imap_uid(remote_uid)?;
    let mut session = connect_imap(account, secret, strict_tls).await?;
    session
        .select(remote_folder)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{remote_folder}' failed: {e}")))?;

    let mut flag_tokens = Vec::new();
    if flags.seen {
        flag_tokens.push("\\Seen");
    }
    if flags.flagged {
        flag_tokens.push("\\Flagged");
    }
    if flags.answered {
        flag_tokens.push("\\Answered");
    }
    if flags.deleted {
        flag_tokens.push("\\Deleted");
    }
    let query = format!("FLAGS.SILENT ({})", flag_tokens.join(" "));
    let stream = session
        .uid_store(&remote_uid, &query)
        .await
        .map_err(|e| MailError::Imap(format!("UID STORE failed: {e}")))?;
    let _: Vec<_> = stream
        .try_collect()
        .await
        .map_err(|e| MailError::Imap(format!("Reading UID STORE response failed: {e}")))?;

    if flags.deleted {
        expunge_uid_on_session(&mut session, &remote_uid).await?;
    }

    let updated_counts =
        collect_status_counts_on_session(&mut session, remote_folder, status_folders).await;

    let _ = session.logout().await;
    Ok(updated_counts)
}

/// Adds or removes a single IMAP flag token (`\Seen` or `\Flagged`) across a batch of
/// UIDs in one IMAP session, then queries authoritative folder counts.
pub async fn set_remote_flag_batch_and_check_status(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    remote_uids: &[String],
    flag_token: &str,
    add: bool,
    status_folders: &[String],
    strict_tls: bool,
) -> Result<Vec<(String, u32, u32)>> {
    if remote_uids.is_empty() {
        return Ok(Vec::new());
    }
    if !matches!(
        flag_token,
        "\\Seen" | "\\Flagged" | "\\Answered" | "\\Deleted" | "\\Draft"
    ) {
        return Err(MailError::Validation(format!(
            "Unsupported IMAP flag token: '{flag_token}'"
        )));
    }
    let valid_uids = validate_imap_uids(remote_uids)?;
    let mut session = connect_imap(account, secret, strict_tls).await?;
    session
        .select(remote_folder)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{remote_folder}' failed: {e}")))?;

    let op = if add { "+FLAGS.SILENT" } else { "-FLAGS.SILENT" };
    let query = format!("{op} ({flag_token})");
    for chunk in valid_uids.chunks(150) {
        let uid_set = chunk.join(",");
        let stream = session
            .uid_store(&uid_set, &query)
            .await
            .map_err(|e| MailError::Imap(format!("UID STORE batch failed: {e}")))?;
        let _: Vec<_> = stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading UID STORE response failed: {e}")))?;
    }

    let updated_counts =
        collect_status_counts_on_session(&mut session, remote_folder, status_folders).await;

    let _ = session.logout().await;
    Ok(updated_counts)
}

/// Moves one or more IMAP messages to `trash_remote_folder` (using RFC 6851 `UID MOVE` with
/// `UID COPY` + `\Deleted` + `EXPUNGE` fallback), or permanently deletes & expunges them
/// when `trash_remote_folder` is `None` or equals `remote_folder`.
pub async fn delete_or_trash_message_and_check_status(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    remote_uid: &str,
    trash_remote_folder: Option<&str>,
    status_folders: &[String],
    strict_tls: bool,
) -> Result<Vec<(String, u32, u32)>> {
    delete_or_trash_messages_and_check_status(
        account,
        secret,
        remote_folder,
        &[remote_uid.to_string()],
        trash_remote_folder,
        status_folders,
        strict_tls,
    )
    .await
}

/// Moves or permanently deletes a batch of IMAP UIDs in a single TLS session (chunked safely
/// at 150 UIDs per command), then returns authoritative `(MESSAGES, UNSEEN)` status counts.
pub async fn delete_or_trash_messages_and_check_status(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    remote_uids: &[String],
    trash_remote_folder: Option<&str>,
    status_folders: &[String],
    strict_tls: bool,
) -> Result<Vec<(String, u32, u32)>> {
    if remote_uids.is_empty() {
        return Ok(Vec::new());
    }
    let valid_uids = validate_imap_uids(remote_uids)?;
    let mut session = connect_imap(account, secret, strict_tls).await?;
    session
        .select(remote_folder)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{remote_folder}' failed: {e}")))?;

    let move_to_trash = trash_remote_folder.filter(|t| !t.is_empty() && *t != remote_folder);

    for chunk in valid_uids.chunks(150) {
        let uid_set = chunk.join(",");
        if let Some(trash_path) = move_to_trash {
            if let Err(mv_err) = session.uid_mv(&uid_set, trash_path).await {
                tracing::debug!(
                    "UID MOVE batch to '{trash_path}' failed ({mv_err}); falling back to UID COPY + EXPUNGE"
                );
                session
                    .uid_copy(&uid_set, trash_path)
                    .await
                    .map_err(|e| MailError::Imap(format!("UID COPY to '{trash_path}' failed: {e}")))?;
                let stream = session
                    .uid_store(&uid_set, "+FLAGS.SILENT (\\Deleted)")
                    .await
                    .map_err(|e| MailError::Imap(format!("UID STORE \\Deleted failed: {e}")))?;
                let _: Vec<_> = stream
                    .try_collect()
                    .await
                    .map_err(|e| MailError::Imap(format!("Reading UID STORE response failed: {e}")))?;
                expunge_uid_on_session(&mut session, &uid_set).await?;
            }
        } else {
            let stream = session
                .uid_store(&uid_set, "+FLAGS.SILENT (\\Deleted)")
                .await
                .map_err(|e| MailError::Imap(format!("UID STORE \\Deleted failed: {e}")))?;
            let _: Vec<_> = stream
                .try_collect()
                .await
                .map_err(|e| MailError::Imap(format!("Reading UID STORE response failed: {e}")))?;
            expunge_uid_on_session(&mut session, &uid_set).await?;
        }
    }

    let updated_counts =
        collect_status_counts_on_session(&mut session, remote_folder, status_folders).await;

    let _ = session.logout().await;
    Ok(updated_counts)
}

/// Permanently deletes and expunges every message in `remote_folder` (e.g. Trash).
pub async fn empty_folder_and_check_status(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    status_folders: &[String],
    strict_tls: bool,
) -> Result<(u32, Vec<(String, u32, u32)>)> {
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let mailbox = session
        .select(remote_folder)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{remote_folder}' failed: {e}")))?;

    let removed = mailbox.exists;
    if removed > 0 {
        let stream = session
            .store("1:*", "+FLAGS.SILENT (\\Deleted)")
            .await
            .map_err(|e| MailError::Imap(format!("STORE 1:* \\Deleted failed: {e}")))?;
        let _: Vec<_> = stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading STORE response failed: {e}")))?;

        let exp_stream = session
            .expunge()
            .await
            .map_err(|e| MailError::Imap(format!("EXPUNGE failed: {e}")))?;
        let _: Vec<_> = exp_stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading EXPUNGE stream failed: {e}")))?;
    }

    let updated_counts =
        collect_status_counts_on_session(&mut session, remote_folder, status_folders).await;

    let _ = session.logout().await;
    Ok((removed, updated_counts))
}

/// Moves a batch of IMAP UIDs from `remote_folder` to `target_remote_folder` in a single TLS
/// session (preferring RFC 6851 `UID MOVE` with `UID COPY` + `\Deleted` + `EXPUNGE` fallback),
/// then returns authoritative `(MESSAGES, UNSEEN)` counts for `status_folders`.
pub async fn move_messages_and_check_status(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    remote_uids: &[String],
    target_remote_folder: &str,
    status_folders: &[String],
    strict_tls: bool,
) -> Result<Vec<(String, u32, u32)>> {
    if remote_uids.is_empty()
        || target_remote_folder.is_empty()
        || target_remote_folder == remote_folder
    {
        return Ok(Vec::new());
    }
    delete_or_trash_messages_and_check_status(
        account,
        secret,
        remote_folder,
        remote_uids,
        Some(target_remote_folder),
        status_folders,
        strict_tls,
    )
    .await
}

/// Appends an outgoing RFC 5322 message to a remote IMAP folder (e.g. Sent or Drafts).
pub async fn append_message(
    account: &AccountConfig,
    secret: &str,
    remote_folder: &str,
    raw_rfc5322: &[u8],
    flags: &str,
    strict_tls: bool,
) -> Result<()> {
    let mut session = connect_imap(account, secret, strict_tls).await?;
    session
        .append(remote_folder, Some(flags), None, raw_rfc5322)
        .await
        .map_err(|e| MailError::Imap(format!("APPEND to '{remote_folder}' failed: {e}")))?;
    let _ = session.logout().await;
    Ok(())
}

/// Appends a draft message with `(\Draft \Seen)` to the remote IMAP Drafts folder, replaces any
/// previous remote copy matching `previous_uid` or `X-Tenebrae-Draft-Id: <draft_id>`, and returns
/// `(new_remote_uid, updated_drafts_counts)`.
pub async fn save_remote_draft(
    account: &AccountConfig,
    secret: &str,
    drafts_folder: &str,
    draft_id: &str,
    raw_rfc5322: &[u8],
    previous_uid: Option<&str>,
    strict_tls: bool,
) -> Result<(Option<String>, Vec<(String, u32, u32)>)> {
    let draft_id = validate_draft_id(draft_id)?;
    let mut session = connect_imap(account, secret, strict_tls).await?;

    // Collect any prior remote draft UIDs before appending so we replace cleanly without duplicates.
    let mut old_uids: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    if let Some(prev) = previous_uid.and_then(|s| s.trim().parse::<u32>().ok()) {
        if prev > 0 {
            old_uids.insert(prev);
        }
    }
    if session.select(drafts_folder).await.is_ok() {
        let search_q = format!("HEADER X-Tenebrae-Draft-Id \"{draft_id}\"");
        if let Ok(found) = session.uid_search(&search_q).await {
            old_uids.extend(found);
        }
    }

    session
        .append(drafts_folder, Some("(\\Draft \\Seen)"), None, raw_rfc5322)
        .await
        .map_err(|e| MailError::Imap(format!("APPEND draft to '{drafts_folder}' failed: {e}")))?;

    let mut new_uid: Option<u32> = None;
    let mut updated_counts = Vec::new();
    if session.select(drafts_folder).await.is_ok() {
        let search_q = format!("HEADER X-Tenebrae-Draft-Id \"{draft_id}\"");
        if let Ok(found) = session.uid_search(&search_q).await {
            new_uid = found.iter().copied().max();
        }
        // Delete any superseded previous draft UIDs (keeping only the newest appended copy).
        let to_remove: Vec<String> = old_uids
            .into_iter()
            .filter(|u| Some(*u) != new_uid)
            .map(|u| u.to_string())
            .collect();
        if !to_remove.is_empty() {
            let uid_set = to_remove.join(",");
            let marked_deleted = {
                if let Ok(stream) = session.uid_store(&uid_set, "+FLAGS.SILENT (\\Deleted)").await {
                    let _: std::result::Result<Vec<_>, _> = stream.try_collect().await;
                    true
                } else {
                    false
                }
            };
            if marked_deleted {
                let _ = expunge_uid_on_session(&mut session, &uid_set).await;
            }
        }
        updated_counts = collect_status_counts_on_session(
            &mut session,
            drafts_folder,
            &[drafts_folder.to_string()],
        )
        .await;
    }

    let _ = session.logout().await;
    Ok((new_uid.map(|u| u.to_string()), updated_counts))
}

/// Removes a remote draft from the IMAP Drafts folder by `remote_uid` and/or `X-Tenebrae-Draft-Id`.
pub async fn delete_remote_draft(
    account: &AccountConfig,
    secret: &str,
    drafts_folder: &str,
    draft_id: &str,
    remote_uid: Option<&str>,
    strict_tls: bool,
) -> Result<Vec<(String, u32, u32)>> {
    let draft_id = validate_draft_id(draft_id)?;
    let mut session = connect_imap(account, secret, strict_tls).await?;
    session
        .select(drafts_folder)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT '{drafts_folder}' failed: {e}")))?;

    let mut targets: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    if let Some(u) = remote_uid.and_then(|s| s.trim().parse::<u32>().ok()) {
        if u > 0 {
            targets.insert(u);
        }
    }
    let search_q = format!("HEADER X-Tenebrae-Draft-Id \"{draft_id}\"");
    if let Ok(found) = session.uid_search(&search_q).await {
        targets.extend(found);
    }

    if !targets.is_empty() {
        let uid_set: String = targets
            .into_iter()
            .map(|u| u.to_string())
            .collect::<Vec<_>>()
            .join(",");
        let stream = session
            .uid_store(&uid_set, "+FLAGS.SILENT (\\Deleted)")
            .await
            .map_err(|e| MailError::Imap(format!("UID STORE \\Deleted draft failed: {e}")))?;
        let _: Vec<_> = stream
            .try_collect()
            .await
            .map_err(|e| MailError::Imap(format!("Reading UID STORE response failed: {e}")))?;
        expunge_uid_on_session(&mut session, &uid_set).await?;
    }

    let updated_counts = collect_status_counts_on_session(
        &mut session,
        drafts_folder,
        &[drafts_folder.to_string()],
    )
    .await;
    let _ = session.logout().await;
    Ok(updated_counts)
}

fn map_imap_flags<'a>(iter: impl Iterator<Item = Flag<'a>>) -> MessageFlags {
    let mut out = MessageFlags::default();
    for f in iter {
        match f {
            Flag::Seen => out.seen = true,
            Flag::Flagged => out.flagged = true,
            Flag::Answered => out.answered = true,
            Flag::Deleted => out.deleted = true,
            Flag::Draft => out.draft = true,
            _ => {}
        }
    }
    out
}
