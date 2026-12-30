use crate::cache::CachedBodyPayload;
use crate::error::{MailError, Result};
use crate::models::{
    AttachmentData, AttachmentMeta, EmailAddress, MessageEnvelope, MessageFlags, SecurityMetadata,
};
use crate::sanitize::{make_snippet, sanitize_attachment_filename};
use chrono::{DateTime, Utc};
use mail_parser::{AddressList, MessageParser};

/// Parsed representation of an incoming RFC 5322 / MIME email.
#[derive(Debug, Clone)]
pub struct ParsedEmail {
    pub envelope: MessageEnvelope,
    pub body: CachedBodyPayload,
    pub attachments: Vec<AttachmentData>,
}

/// Parses raw RFC 5322 message bytes into TenebraeMail's internal structures.
pub fn parse_raw_email(
    account_id: &str,
    folder_id: &str,
    remote_uid: &str,
    raw_bytes: &[u8],
    flags: MessageFlags,
    tls_encrypted: bool,
) -> Result<ParsedEmail> {
    let parser = MessageParser::default();
    let msg = parser
        .parse(raw_bytes)
        .ok_or_else(|| MailError::Mime("Failed to parse RFC 5322 message".to_string()))?;

    let msg_id = format!("{account_id}:{folder_id}:{remote_uid}");
    let subject = msg
        .subject()
        .map(normalize_subject)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "(No Subject)".to_string());

    let from = extract_addresses(msg.from());
    let to = extract_addresses(msg.to());
    let cc = extract_addresses(msg.cc());
    let reply_to = extract_addresses(msg.reply_to());

    let date = msg
        .date()
        .and_then(|d| DateTime::from_timestamp(d.to_timestamp(), 0))
        .unwrap_or_else(Utc::now);

    let message_id_header = msg.message_id().map(|s| format!("<{s}>"));
    let in_reply_to = msg
        .in_reply_to()
        .and_then(|list| list.iter().next())
        .map(|t| format!("<{t}>"));
    let references = msg
        .references()
        .map(|list| list.iter().map(|t| format!("<{t}>")).collect())
        .unwrap_or_default();

    let security = parse_security_headers(&msg, tls_encrypted);

    let text_body = msg.body_text(0).map(|c| c.into_owned());
    let raw_html_body = msg.body_html(0).map(|c| c.into_owned());

    let snippet = make_snippet(text_body.as_deref(), raw_html_body.as_deref(), 160);

    let mut attachments = Vec::new();
    for (idx, part) in msg.attachments().enumerate() {
        let raw_name = part
            .attachment_name()
            .map(str::to_string)
            .unwrap_or_else(|| format!("attachment-{}.bin", idx + 1));
        let filename = sanitize_attachment_filename(&raw_name);
        let content_type = part
            .content_type()
            .map(|ct| match ct.subtype() {
                Some(sub) => format!("{}/{}", ct.ctype(), sub),
                None => ct.ctype().to_string(),
            })
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let content_id = part.content_id().map(|s| s.trim_matches(['<', '>']).to_string());
        let is_inline = content_id.is_some();
        let data = part.decoded().into_owned();
        let size_bytes = data.len() as u64;
        let att_id = format!("{msg_id}:att:{idx}");

        attachments.push(AttachmentData {
            meta: AttachmentMeta {
                id: att_id,
                message_id: msg_id.clone(),
                filename,
                content_type,
                content_id,
                size_bytes,
                is_inline,
                is_cached: false,
            },
            data,
        });
    }

    let has_attachments = attachments.iter().any(|a| !a.meta.is_inline);

    let envelope = MessageEnvelope {
        id: msg_id,
        account_id: account_id.to_string(),
        folder_id: folder_id.to_string(),
        remote_uid: remote_uid.to_string(),
        message_id_header,
        in_reply_to,
        references,
        subject,
        from,
        to,
        cc,
        reply_to,
        date,
        snippet,
        flags,
        has_attachments,
        has_body_cached: true,
        size_bytes: raw_bytes.len() as u64,
        is_pinned: false,
        security,
    };

    Ok(ParsedEmail {
        envelope,
        body: CachedBodyPayload {
            text_body,
            raw_html_body,
        },
        attachments,
    })
}

fn extract_addresses(addr: Option<AddressList<'_>>) -> Vec<EmailAddress> {
    let Some(address) = addr else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in address.mailboxes() {
        if let Some(email) = item.address() {
            out.push(EmailAddress::new(
                item.name().map(str::to_string),
                email.to_string(),
            ));
        }
    }
    out
}

fn parse_security_headers(msg: &mail_parser::Message<'_>, tls_encrypted: bool) -> SecurityMetadata {
    let mut meta = SecurityMetadata {
        spf: None,
        dkim: None,
        dmarc: None,
        tls_encrypted,
    };

    for header in msg.headers().iter() {
        if header.name().as_str().eq_ignore_ascii_case("Authentication-Results") {
            let text_owned = String::from_utf8_lossy(header.raw_value()).into_owned();
            let lower = text_owned.to_ascii_lowercase();
            if meta.spf.is_none() {
                meta.spf = extract_auth_result(&lower, "spf=");
            }
            if meta.dkim.is_none() {
                meta.dkim = extract_auth_result(&lower, "dkim=");
            }
            if meta.dmarc.is_none() {
                meta.dmarc = extract_auth_result(&lower, "dmarc=");
            }
        }
    }
    meta
}

/// Normalizes an email subject by stripping control / invisible zero-width characters
/// and collapsing whitespace into single spaces.
pub fn normalize_subject(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_control()
                || matches!(
                    c,
                    '\u{00AD}'
                        | '\u{200B}'..='\u{200F}'
                        | '\u{2028}'
                        | '\u{2029}'
                        | '\u{FEFF}'
                )
            {
                ' '
            } else {
                c
            }
        })
        .collect();
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_auth_result(header_lower: &str, token: &str) -> Option<String> {
    let idx = header_lower.find(token)?;
    let rest = &header_lower[idx + token.len()..];
    let val: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multipart_email_with_auth_results() {
        let raw = concat!(
            "From: Alice <alice@example.com>\r\n",
            "To: Bob <bob@example.com>\r\n",
            "Subject: Quarterly Security Review\r\n",
            "Message-ID: <msg-123@example.com>\r\n",
            "Authentication-Results: mx.example.com; spf=pass; dkim=pass; dmarc=pass\r\n",
            "MIME-Version: 1.0\r\n",
            "Content-Type: multipart/alternative; boundary=\"b1\"\r\n\r\n",
            "--b1\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n",
            "Plain text summary.\r\n",
            "--b1\r\nContent-Type: text/html; charset=utf-8\r\n\r\n",
            "<p><b>HTML</b> summary.</p>\r\n",
            "--b1--\r\n"
        );

        let parsed = parse_raw_email(
            "acct1",
            "acct1:INBOX",
            "101",
            raw.as_bytes(),
            MessageFlags::default(),
            true,
        )
        .unwrap();

        assert_eq!(parsed.envelope.subject, "Quarterly Security Review");
        assert_eq!(parsed.envelope.from[0].address, "alice@example.com");
        assert_eq!(parsed.envelope.security.spf.as_deref(), Some("pass"));
        assert_eq!(parsed.envelope.security.dkim.as_deref(), Some("pass"));
        assert_eq!(parsed.envelope.security.dmarc.as_deref(), Some("pass"));
        assert!(parsed.body.text_body.unwrap().contains("Plain text summary"));
        assert!(parsed.body.raw_html_body.unwrap().contains("<b>HTML</b>"));

        // Blank or invisible-only subject normalizes to "(No Subject)".
        let no_subj_raw = "From: Alice <alice@example.com>\r\nSubject: \u{200B}  \t \r\n\r\nHello\r\n";
        let no_subj = parse_raw_email(
            "acct1",
            "acct1:INBOX",
            "102",
            no_subj_raw.as_bytes(),
            MessageFlags::default(),
            true,
        )
        .unwrap();
        assert_eq!(no_subj.envelope.subject, "(No Subject)");
    }
}
