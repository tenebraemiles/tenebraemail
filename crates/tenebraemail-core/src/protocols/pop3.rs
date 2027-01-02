use crate::config::AccountConfig;
use crate::error::{MailError, Result};
use crate::mime::{parse_raw_email, ParsedEmail};
use crate::models::{AuthMethod, MessageFlags, TlsMode};
use crate::protocols::tls::{connect_implicit_tls, connect_tcp, upgrade_to_tls, IO_TIMEOUT};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;

/// Maximum size of a single POP3 multiline response (64 MiB) to guard against OOM.
const MAX_POP3_MULTILINE_BYTES: usize = 64 * 1024 * 1024;

/// Async POP3 (RFC 1939) + STLS (RFC 2595) client over TLS.
pub struct Pop3Client {
    reader: BufReader<TlsStream<TcpStream>>,
}

impl Pop3Client {
    /// Connects and authenticates over POP3S (port 995) or POP3+STLS (port 110).
    pub async fn connect(
        account: &AccountConfig,
        password: &str,
        strict_tls: bool,
    ) -> Result<Self> {
        let tls_stream = match account.incoming_tls {
            TlsMode::ImplicitTls => {
                let s = connect_implicit_tls(
                    &account.incoming_host,
                    account.incoming_port,
                    strict_tls,
                )
                .await?;
                let mut reader = BufReader::new(s);
                read_ok_line(&mut reader).await?;
                reader
            }
            TlsMode::StartTls => {
                let tcp = connect_tcp(&account.incoming_host, account.incoming_port).await?;
                let mut plain_reader = BufReader::new(tcp);
                let mut greeting = String::new();
                timeout(IO_TIMEOUT, plain_reader.read_line(&mut greeting))
                    .await
                    .map_err(|_| MailError::Pop3("POP3 greeting timed out".into()))??;
                if !greeting.starts_with("+OK") {
                    return Err(MailError::Pop3(format!(
                        "Unexpected POP3 greeting: {}",
                        greeting.trim()
                    )));
                }
                plain_reader.get_mut().write_all(b"STLS\r\n").await?;
                plain_reader.get_mut().flush().await?;
                let mut resp = String::new();
                timeout(IO_TIMEOUT, plain_reader.read_line(&mut resp))
                    .await
                    .map_err(|_| MailError::Pop3("POP3 STLS timed out".into()))??;
                if !resp.starts_with("+OK") {
                    return Err(MailError::Pop3(format!(
                        "POP3 server rejected STLS: {}",
                        resp.trim()
                    )));
                }
                let tcp = plain_reader.into_inner();
                let tls = upgrade_to_tls(tcp, &account.incoming_host, strict_tls).await?;
                BufReader::new(tls)
            }
        };

        let mut client = Self { reader: tls_stream };
        match account.auth_method {
            AuthMethod::Password => {
                client
                    .command_ok(&format!("USER {}", sanitize_pop3_arg(&account.username)?))
                    .await?;
                client
                    .command_ok(&format!("PASS {}", sanitize_pop3_arg(password)?))
                    .await?;
            }
            AuthMethod::OAuth2 => {
                if account
                    .username
                    .chars()
                    .any(|c| matches!(c, '\x01' | '\r' | '\n' | '\0'))
                    || password
                        .chars()
                        .any(|c| matches!(c, '\x01' | '\r' | '\n' | '\0'))
                {
                    return Err(MailError::Validation(
                        "POP3 XOAUTH2 credentials contain illegal control characters".into(),
                    ));
                }
                let xoauth = format!("user={}\x01auth=Bearer {}\x01\x01", account.username, password);
                let encoded = B64.encode(xoauth.as_bytes());
                client
                    .command_ok(&format!("AUTH XOAUTH2 {encoded}"))
                    .await?;
            }
        }
        Ok(client)
    }

    /// Executes `STAT` -> `(message_count, total_octets)`.
    pub async fn stat(&mut self) -> Result<(u32, u64)> {
        let line = self.command_ok("STAT").await?;
        let mut parts = line.split_whitespace();
        let _ok = parts.next();
        let count: u32 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        let octets: u64 = parts
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        Ok((count, octets))
    }

    /// Executes `UIDL` -> list of `(msg_number, unique_id)`.
    pub async fn uidl(&mut self) -> Result<Vec<(u32, String)>> {
        self.command_ok("UIDL").await?;
        let raw = self.read_multiline().await?;
        let mut out = Vec::new();
        for line in String::from_utf8_lossy(&raw).lines() {
            let mut parts = line.split_whitespace();
            if let (Some(num_s), Some(uid)) = (parts.next(), parts.next()) {
                if let Ok(num) = num_s.parse::<u32>() {
                    out.push((num, uid.to_string()));
                }
            }
        }
        Ok(out)
    }

    /// Retrieves full RFC 5322 message bytes via `RETR <msg_num>` with RFC 1939 dot-unstuffing.
    pub async fn retr(&mut self, msg_num: u32) -> Result<Vec<u8>> {
        self.command_ok(&format!("RETR {msg_num}")).await?;
        self.read_multiline().await
    }

    /// Marks a message for deletion (`DELE <msg_num>`), committed on `QUIT`.
    pub async fn dele(&mut self, msg_num: u32) -> Result<()> {
        self.command_ok(&format!("DELE {msg_num}")).await?;
        Ok(())
    }

    pub async fn quit(mut self) -> Result<()> {
        let _ = self.command_ok("QUIT").await;
        Ok(())
    }

    async fn command_ok(&mut self, cmd: &str) -> Result<String> {
        let wire = format!("{cmd}\r\n");
        timeout(IO_TIMEOUT, self.reader.get_mut().write_all(wire.as_bytes()))
            .await
            .map_err(|_| MailError::Pop3("POP3 write timed out".into()))??;
        self.reader.get_mut().flush().await?;
        read_ok_line(&mut self.reader).await
    }

    async fn read_multiline(&mut self) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        let mut line = Vec::new();
        loop {
            line.clear();
            let n = timeout(IO_TIMEOUT, self.reader.read_until(b'\n', &mut line))
                .await
                .map_err(|_| MailError::Pop3("POP3 multiline read timed out".into()))??;
            if n == 0 {
                return Err(MailError::Pop3("Unexpected EOF during multiline response".into()));
            }
            if line == b".\r\n" || line == b".\n" {
                break;
            }
            // RFC 1939 byte-stuffing: leading ".." becomes "."
            let slice = if line.starts_with(b"..") {
                &line[1..]
            } else {
                &line[..]
            };
            if buf.len().saturating_add(slice.len()) > MAX_POP3_MULTILINE_BYTES {
                return Err(MailError::Pop3(
                    "POP3 multiline response exceeded 64 MiB safety limit".into(),
                ));
            }
            buf.extend_from_slice(slice);
        }
        Ok(buf)
    }
}

async fn read_ok_line(reader: &mut BufReader<TlsStream<TcpStream>>) -> Result<String> {
    let mut line = String::new();
    let n = timeout(IO_TIMEOUT, reader.read_line(&mut line))
        .await
        .map_err(|_| MailError::Pop3("POP3 read timed out".into()))??;
    if n == 0 {
        return Err(MailError::Pop3("Connection closed by POP3 server".into()));
    }
    let trimmed = line.trim().to_string();
    if trimmed.starts_with("+OK") {
        Ok(trimmed)
    } else {
        Err(MailError::Pop3(format!("POP3 server error: {trimmed}")))
    }
}

fn sanitize_pop3_arg(arg: &str) -> Result<&str> {
    if arg.contains('\r') || arg.contains('\n') {
        return Err(MailError::Validation(
            "POP3 credential cannot contain CR/LF".into(),
        ));
    }
    Ok(arg)
}

/// Tests connectivity and returns `STAT` summary.
pub async fn test_connection(
    account: &AccountConfig,
    password: &str,
    strict_tls: bool,
) -> Result<String> {
    let mut client = Pop3Client::connect(account, password, strict_tls).await?;
    let (count, octets) = client.stat().await?;
    client.quit().await?;
    Ok(format!(
        "POP3 connected over TLS ({count} messages, {:.1} KiB in mailbox)",
        octets as f64 / 1024.0
    ))
}

/// Fetches unseen POP3 messages (skipping UIDLs already present in `is_seen`) and optionally
/// deletes fetched messages if `account.pop3_leave_on_server == false`.
pub async fn fetch_new_messages<F>(
    account: &AccountConfig,
    password: &str,
    inbox_folder_id: &str,
    max_fetch: usize,
    strict_tls: bool,
    mut is_seen: F,
) -> Result<Vec<(String, ParsedEmail)>>
where
    F: FnMut(&str) -> bool,
{
    let mut client = Pop3Client::connect(account, password, strict_tls).await?;
    let uidls = client.uidl().await?;

    let mut unseen: Vec<(u32, String)> = uidls
        .into_iter()
        .filter(|(_, uidl)| !is_seen(uidl))
        .collect();
    if unseen.len() > max_fetch {
        unseen = unseen.split_off(unseen.len() - max_fetch);
    }

    let mut fetched = Vec::with_capacity(unseen.len());
    for (num, uidl) in unseen {
        let raw = client.retr(num).await?;
        if let Ok(parsed) = parse_raw_email(
            &account.id,
            inbox_folder_id,
            &uidl,
            &raw,
            MessageFlags::default(),
            true,
        ) {
            if !account.pop3_leave_on_server {
                let _ = client.dele(num).await;
            }
            fetched.push((uidl, parsed));
        }
    }

    client.quit().await?;
    Ok(fetched)
}

/// Permanently deletes a POP3 message by its `UIDL` (`DELE <num>` followed by `QUIT` to commit).
pub async fn delete_message_by_uidl(
    account: &AccountConfig,
    password: &str,
    target_uidl: &str,
    strict_tls: bool,
) -> Result<()> {
    let _ = delete_messages_by_uidls(account, password, &[target_uidl.to_string()], strict_tls)
        .await?;
    Ok(())
}

/// Permanently deletes multiple POP3 messages by their `UIDL`s in a single session.
pub async fn delete_messages_by_uidls(
    account: &AccountConfig,
    password: &str,
    target_uidls: &[String],
    strict_tls: bool,
) -> Result<usize> {
    if target_uidls.is_empty() {
        return Ok(0);
    }
    let targets: std::collections::HashSet<&str> = target_uidls.iter().map(String::as_str).collect();
    let mut client = Pop3Client::connect(account, password, strict_tls).await?;
    let uidls = client.uidl().await?;
    let mut deleted = 0usize;
    for (num, uidl) in uidls {
        if targets.contains(uidl.as_str()) {
            client.dele(num).await?;
            deleted += 1;
        }
    }
    client.quit().await?;
    Ok(deleted)
}
