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

/// Reuses a single TLS IMAP session to list remote folders, sync primary folders
/// (Inbox, Sent, Drafts), and query authoritative `STATUS (MESSAGES UNSEEN)` counts
/// for Inbox and Gmail's All Mail / Archive folder.
pub async fn sync_account_single_session<F>(
    account: &AccountConfig,
    secret: &str,
    max_fetch_per_folder: usize,
    strict_tls: bool,
    mut highest_uid_for_folder: F,
) -> Result<(Vec<Folder>, Vec<ParsedEmail>)>
where
    F: FnMut(&str) -> u32,
{
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let mut folders = list_folders_on_session(&mut session, account).await?;

    let mut all_msgs = Vec::new();
    let mut last_selected: Option<String> = None;
    for folder in folders.iter().filter(|f| {
        f.selectable
            && matches!(
                f.role,
                FolderRole::Inbox | FolderRole::Sent | FolderRole::Drafts
            )
    }) {
        let since_uid = highest_uid_for_folder(&folder.id);
        match fetch_folder_on_session(&mut session, account, folder, since_uid, max_fetch_per_folder)
            .await
        {
            Ok(mut msgs) => {
                last_selected = Some(folder.remote_path.clone());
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

    // Query authoritative server UNSEEN counts for All Mail / Archive (and Inbox if not currently selected).
    for folder in folders.iter_mut() {
        if !folder.selectable {
            continue;
        }
        if matches!(folder.role, FolderRole::Archive | FolderRole::Inbox)
            && last_selected.as_deref() != Some(folder.remote_path.as_str())
        {
            if let Ok(mbox) = session.status(&folder.remote_path, "(MESSAGES UNSEEN)").await {
                folder.total_count = mbox.exists;
                if let Some(unseen) = mbox.unseen {
                    folder.unread_count = unseen;
                }
            }
        }
    }

    let _ = session.logout().await;
    Ok((folders, all_msgs))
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
    let mut session = connect_imap(account, secret, strict_tls).await?;
    let selected_mbox = session
        .select(remote_folder)
        .await
        .map_err(|e| MailError::Imap(format!("SELECT failed: {e}")))?;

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
        .uid_store(remote_uid, &query)
        .await
        .map_err(|e| MailError::Imap(format!("UID STORE failed: {e}")))?;
    let _: Vec<_> = stream.try_collect().await.unwrap_or_default();

    if flags.deleted {
        let _ = session.expunge().await;
    }

    let mut updated_counts = Vec::new();
    for target in status_folders {
        if target == remote_folder {
            // RFC 3501: query UNSEEN on currently selected mailbox via UID SEARCH UNSEEN.
            if let Ok(unseen_uids) = session.uid_search("UNSEEN").await {
                updated_counts.push((
                    target.clone(),
                    selected_mbox.exists,
                    unseen_uids.len() as u32,
                ));
            }
        } else if let Ok(mbox) = session.status(target, "(MESSAGES UNSEEN)").await {
            if let Some(unseen) = mbox.unseen {
                updated_counts.push((target.clone(), mbox.exists, unseen));
            }
        }
    }

    let _ = session.logout().await;
    Ok(updated_counts)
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
