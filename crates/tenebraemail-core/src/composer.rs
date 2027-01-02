use crate::config::AccountConfig;
use crate::error::{MailError, Result};
use crate::models::{
    DraftAttachment, DraftMessage, EmailAddress, MessageDetail, MessagePriority,
};
use crate::sanitize::{html_to_plain_text, sanitize_attachment_filename, sanitize_email_html};
use chrono::Utc;
use mail_builder::headers::address::Address as MbAddress;
use mail_builder::MessageBuilder;
use std::fs;
use std::path::Path;

const MAX_TOTAL_ATTACHMENT_BYTES: u64 = 50 * 1024 * 1024; // 50 MiB safety cap

const ATTACHMENT_KEYWORDS: &[&str] = &[
    "attach",
    "attached",
    "attachment",
    "attachments",
    "attaching",
    "enclosed",
    "enclosing",
    "see attached",
    "find attached",
    "anexo",
    "anexado",
    "em anexo",
    "adjunto",
    "anhang",
    "beigefügt",
    "pièce jointe",
    "ci-joint",
];

/// Composer initialization mode (matching standard desktop mail clients).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposeMode {
    New,
    Reply,
    ReplyAll,
    Forward,
}

/// Validates a single email address string and blocks CRLF header injection.
pub fn validate_email_address(raw: &str) -> Result<EmailAddress> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MailError::Validation("Empty email address".to_string()));
    }
    if trimmed.contains('\r') || trimmed.contains('\n') {
        return Err(MailError::Validation(
            "Header injection characters (CR/LF) are not allowed".to_string(),
        ));
    }

    // Parse optional "Display Name <user@domain.tld>" format.
    let (name, addr) = if let (Some(lt), Some(gt)) = (trimmed.rfind('<'), trimmed.rfind('>')) {
        if lt < gt {
            let n = trimmed[..lt].trim().trim_matches('"').to_string();
            let a = trimmed[lt + 1..gt].trim().to_string();
            (if n.is_empty() { None } else { Some(n) }, a)
        } else {
            (None, trimmed.to_string())
        }
    } else {
        (None, trimmed.to_string())
    };

    let parts: Vec<&str> = addr.split('@').collect();
    if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() || !parts[1].contains('.') {
        return Err(MailError::Validation(format!(
            "Invalid email address: {trimmed}"
        )));
    }
    if addr.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(MailError::Validation(format!(
            "Email address contains illegal whitespace/control chars: {trimmed}"
        )));
    }
    Ok(EmailAddress::new(name, addr))
}

/// Parses a comma- or semicolon-separated recipient string into validated addresses.
pub fn parse_recipient_list(input: &str) -> Result<Vec<EmailAddress>> {
    let mut out = Vec::new();
    for token in input.split([',', ';']) {
        let t = token.trim();
        if !t.is_empty() {
            out.push(validate_email_address(t)?);
        }
    }
    Ok(out)
}

/// Rejects CRLF injection in arbitrary header values (Subject, Reply-To, etc.).
pub fn validate_header_text(field: &str, value: &str) -> Result<()> {
    if value.contains('\r') || value.contains('\n') {
        return Err(MailError::Validation(format!(
            "{field} must not contain CR or LF characters"
        )));
    }
    Ok(())
}

/// Checks if the message body mentions attachments while `attachments` is empty.
pub fn should_warn_missing_attachment(draft: &DraftMessage) -> bool {
    if !draft.attachments.is_empty() {
        return false;
    }
    let body_text = if draft.is_html {
        html_to_plain_text(&draft.html_body)
    } else {
        draft.plain_body.clone()
    };
    // Only inspect the newly typed text (ignore quoted lines starting with '>').
    let typed: String = body_text
        .lines()
        .filter(|l| !l.trim_start().starts_with('>'))
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();

    ATTACHMENT_KEYWORDS.iter().any(|kw| typed.contains(kw))
}

/// Returns true if `alias_pattern` matches `candidate_email` either exactly
/// (case-insensitive) or via a Fastmail/JMAP catch-all wildcard (`*@example.com`).
fn alias_matches_address(alias_pattern: &str, candidate_email: &str) -> bool {
    let pat = alias_pattern.trim();
    let cand = candidate_email.trim();
    if pat.eq_ignore_ascii_case(cand) {
        return true;
    }
    if let Some(domain) = pat.strip_prefix("*@") {
        if let Some((local, cand_domain)) = cand.split_once('@') {
            return !local.is_empty() && cand_domain.eq_ignore_ascii_case(domain);
        }
    }
    false
}

/// Builds a `DraftMessage` pre-populated for New, Reply, Reply All, or Forward,
/// including proper `In-Reply-To`, `References`, attribution, quoting, and signature.
pub fn prepare_draft(
    mode: ComposeMode,
    account: &AccountConfig,
    original: Option<&MessageDetail>,
    default_html: bool,
    request_read_receipt: bool,
) -> DraftMessage {
    // When replying/forwarding, automatically select the matching alias if the incoming
    // email was addressed to one of this account's configured/discovered aliases.
    // Prefer exact alias matches first, then fall back to wildcard catch-all aliases (*@domain).
    let matched_alias: Option<(&crate::config::AccountAlias, String)> = original.and_then(|orig| {
        let rcpts = || orig.envelope.to.iter().chain(orig.envelope.cc.iter());
        rcpts()
            .find_map(|rcpt| {
                account
                    .aliases
                    .iter()
                    .find(|al| al.email.trim().eq_ignore_ascii_case(rcpt.address.trim()))
                    .map(|al| (al, al.email.clone()))
            })
            .or_else(|| {
                rcpts().find_map(|rcpt| {
                    account
                        .aliases
                        .iter()
                        .find(|al| {
                            al.email.trim().starts_with("*@")
                                && alias_matches_address(&al.email, &rcpt.address)
                        })
                        .map(|al| (al, rcpt.address.trim().to_string()))
                })
            })
    });

    let from_addr = if let Some((al, concrete_email)) = &matched_alias {
        let name = if al.display_name.trim().is_empty() {
            account.display_name.clone()
        } else {
            al.display_name.clone()
        };
        EmailAddress::new(Some(name), concrete_email.clone())
    } else {
        EmailAddress::new(Some(account.display_name.clone()), account.email.clone())
    };

    let effective_reply_to = matched_alias
        .as_ref()
        .and_then(|(al, _)| al.reply_to.clone())
        .or_else(|| account.reply_to.clone());

    let effective_sig_plain = matched_alias
        .as_ref()
        .and_then(|(al, _)| al.signature_plain.as_deref())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(account.signature_plain.as_str());

    let mut draft = DraftMessage {
        id: uuid::Uuid::new_v4().to_string(),
        account_id: account.id.clone(),
        from: Some(from_addr),
        reply_to: effective_reply_to,
        is_html: default_html,
        request_read_receipt,
        updated_at: Utc::now(),
        ..Default::default()
    };

    let sig_plain = if effective_sig_plain.trim().is_empty() {
        String::new()
    } else {
        format!("\n\n-- \n{}", effective_sig_plain.trim())
    };
    let sig_html = if matched_alias.is_none() && !account.signature_html.trim().is_empty() {
        format!("<br><br><div class=\"signature\">-- <br>{}</div>", account.signature_html.trim())
    } else if !effective_sig_plain.trim().is_empty() {
        format!(
            "<br><br><div class=\"signature\">-- <br>{}</div>",
            escape_html(effective_sig_plain.trim()).replace('\n', "<br>")
        )
    } else {
        String::new()
    };

    let Some(orig) = original else {
        draft.plain_body = sig_plain;
        draft.html_body = sig_html;
        return draft;
    };

    let env = &orig.envelope;
    let own_email = account.email.trim().to_ascii_lowercase();
    let date_str = env.date.format("%Y-%m-%d %H:%M UTC").to_string();
    let sender_disp = env
        .from
        .first()
        .map(EmailAddress::format_display)
        .unwrap_or_else(|| "Unknown".to_string());

    let orig_plain = orig
        .text_body
        .clone()
        .unwrap_or_else(|| {
            orig.html_body_sanitized
                .as_deref()
                .map(html_to_plain_text)
                .unwrap_or_default()
        });
    let orig_html = orig
        .html_body_sanitized
        .clone()
        .unwrap_or_else(|| escape_html(&orig_plain).replace('\n', "<br>"));

    match mode {
        ComposeMode::New => {
            draft.plain_body = sig_plain;
            draft.html_body = sig_html;
        }
        ComposeMode::Reply | ComposeMode::ReplyAll => {
            draft.subject = ensure_prefix(&env.subject, "Re: ");

            // Reply target: prefer Reply-To header if present, otherwise From.
            let reply_targets = if !env.reply_to.is_empty() {
                &env.reply_to
            } else {
                &env.from
            };
            draft.to = reply_targets
                .iter()
                .map(EmailAddress::format_display)
                .collect();

            if mode == ComposeMode::ReplyAll {
                let mut seen: std::collections::HashSet<String> = draft
                    .to
                    .iter()
                    .filter_map(|s| validate_email_address(s).ok())
                    .map(|a| a.address.to_ascii_lowercase())
                    .collect();
                seen.insert(own_email);
                if let Some(ref chosen) = draft.from {
                    seen.insert(chosen.address.trim().to_ascii_lowercase());
                }
                for al in &account.aliases {
                    seen.insert(al.email.trim().to_ascii_lowercase());
                }

                for addr in env.to.iter().chain(env.cc.iter()) {
                    let lower = addr.address.to_ascii_lowercase();
                    let matches_own_alias = account
                        .aliases
                        .iter()
                        .any(|al| alias_matches_address(&al.email, &lower));
                    if !matches_own_alias && seen.insert(lower) {
                        draft.cc.push(addr.format_display());
                    }
                }
            }

            // Threading headers (RFC 5322).
            draft.in_reply_to = env.message_id_header.clone();
            let mut refs = env.references.clone();
            if let Some(mid) = &env.message_id_header {
                if !refs.contains(mid) {
                    refs.push(mid.clone());
                }
            }
            draft.references = refs;

            let quoted_plain = orig_plain
                .lines()
                .map(|l| format!("> {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            let attr_plain = format!("On {date_str}, {sender_disp} wrote:\n{quoted_plain}");
            let attr_html = format!(
                "<p>On {}, {} wrote:</p><blockquote style=\"border-left: 2px solid #888; margin: 8px 0; padding-left: 10px;\">{}</blockquote>",
                escape_html(&date_str),
                escape_html(&sender_disp),
                orig_html
            );

            if account.signature_above_quote {
                draft.plain_body = format!("{sig_plain}\n\n{attr_plain}");
                draft.html_body = format!("<p></p>{sig_html}<br>{attr_html}");
            } else {
                draft.plain_body = format!("\n\n{attr_plain}{sig_plain}");
                draft.html_body = format!("<p></p>{attr_html}{sig_html}");
            }
        }
        ComposeMode::Forward => {
            draft.subject = ensure_prefix(&env.subject, "Fwd: ");
            let to_list = env
                .to
                .iter()
                .map(EmailAddress::format_display)
                .collect::<Vec<_>>()
                .join(", ");
            let fwd_header_plain = format!(
                "---------- Forwarded message ----------\nFrom: {sender_disp}\nDate: {date_str}\nSubject: {}\nTo: {to_list}\n\n{orig_plain}",
                env.subject
            );
            let fwd_header_html = format!(
                "<hr><p><b>---------- Forwarded message ----------</b><br><b>From:</b> {}<br><b>Date:</b> {}<br><b>Subject:</b> {}<br><b>To:</b> {}</p><br>{}",
                escape_html(&sender_disp),
                escape_html(&date_str),
                escape_html(&env.subject),
                escape_html(&to_list),
                orig_html
            );
            draft.plain_body = format!("{sig_plain}\n\n{fwd_header_plain}");
            draft.html_body = format!("<p></p>{sig_html}<br>{fwd_header_html}");
        }
    }

    draft
}

/// Inspects a local file and creates a `DraftAttachment` descriptor.
pub fn draft_attachment_from_path(path: &Path, is_inline: bool) -> Result<DraftAttachment> {
    let meta = fs::metadata(path).map_err(|e| {
        MailError::Validation(format!(
            "Cannot attach file '{}': {e}",
            path.display()
        ))
    })?;
    if !meta.is_file() {
        return Err(MailError::Validation(format!(
            "'{}' is not a regular file",
            path.display()
        )));
    }
    let raw_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("attachment.bin");
    let filename = sanitize_attachment_filename(raw_name);
    let content_type = mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_string();
    let id = uuid::Uuid::new_v4().to_string();
    let content_id = if is_inline {
        Some(format!("{id}@tenebraemail"))
    } else {
        None
    };

    Ok(DraftAttachment {
        id,
        path: path.to_string_lossy().to_string(),
        filename,
        content_type,
        size_bytes: meta.len(),
        is_inline,
        content_id,
    })
}

/// Validated outgoing envelope + complete RFC 5322 MIME payload ready for SMTP or JMAP.
#[derive(Debug, Clone)]
pub struct BuiltOutgoingEmail {
    pub from: EmailAddress,
    pub to: Vec<EmailAddress>,
    pub cc: Vec<EmailAddress>,
    pub recipients: Vec<EmailAddress>,
    pub raw_rfc5322: Vec<u8>,
    pub message_id: String,
}

/// Validates a `DraftMessage` and builds a standards-compliant RFC 5322 MIME message:
/// - `multipart/alternative` (plain text + sanitized HTML) for rich text emails
/// - `multipart/related` for inline CID images
/// - `multipart/mixed` for file attachments
/// - Threading headers (`In-Reply-To`, `References`), `Reply-To`, `X-Priority`, `Importance`,
///   and `Disposition-Notification-To` (read receipts).
pub fn build_rfc5322_message(
    draft: &DraftMessage,
    account: &AccountConfig,
) -> Result<BuiltOutgoingEmail> {
    let from = draft.from.clone().unwrap_or_else(|| {
        EmailAddress::new(Some(account.display_name.clone()), account.email.clone())
    });
    let from_valid = validate_email_address(&from.format_display())?;
    validate_header_text("Subject", &draft.subject)?;

    let to_addrs: Vec<EmailAddress> = draft
        .to
        .iter()
        .flat_map(|s| s.split([',', ';']))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_email_address)
        .collect::<Result<Vec<_>>>()?;

    let cc_addrs: Vec<EmailAddress> = draft
        .cc
        .iter()
        .flat_map(|s| s.split([',', ';']))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_email_address)
        .collect::<Result<Vec<_>>>()?;

    let bcc_addrs: Vec<EmailAddress> = draft
        .bcc
        .iter()
        .flat_map(|s| s.split([',', ';']))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_email_address)
        .collect::<Result<Vec<_>>>()?;

    if to_addrs.is_empty() && cc_addrs.is_empty() && bcc_addrs.is_empty() {
        return Err(MailError::Validation(
            "At least one recipient (To, CC, or BCC) is required".to_string(),
        ));
    }

    let total_att_bytes: u64 = draft.attachments.iter().map(|a| a.size_bytes).sum();
    if total_att_bytes > MAX_TOTAL_ATTACHMENT_BYTES {
        return Err(MailError::Validation(format!(
            "Total attachment size ({:.1} MiB) exceeds 50 MiB limit",
            total_att_bytes as f64 / (1024.0 * 1024.0)
        )));
    }

    let domain = from_valid
        .address
        .split('@')
        .nth(1)
        .unwrap_or("localhost");
    let message_id = format!("{}@{}", uuid::Uuid::new_v4(), domain);

    let mut builder = MessageBuilder::new()
        .from(to_mb_address(&from_valid))
        .subject(draft.subject.trim())
        .message_id(message_id.clone())
        .header("User-Agent", mail_builder::headers::text::Text::new("TenebraeMail/0.1 (Rust; KDE Frameworks)"));

    if !to_addrs.is_empty() {
        builder = builder.to(to_addrs.iter().map(to_mb_address).collect::<Vec<_>>());
    }
    if !cc_addrs.is_empty() {
        builder = builder.cc(cc_addrs.iter().map(to_mb_address).collect::<Vec<_>>());
    }
    // Note: BCC is passed in SMTP envelope recipients, never exposed in RFC 5322 headers.

    if let Some(ref rt) = draft.reply_to {
        if !rt.trim().is_empty() {
            let rt_valid = validate_email_address(rt)?;
            builder = builder.reply_to(to_mb_address(&rt_valid));
        }
    }

    if let Some(ref irt) = draft.in_reply_to {
        let clean = irt.trim().trim_matches(['<', '>']);
        if !clean.is_empty() {
            validate_header_text("In-Reply-To", clean)?;
            builder = builder.in_reply_to(clean.to_string());
        }
    }

    if !draft.references.is_empty() {
        let clean_refs: Vec<String> = draft
            .references
            .iter()
            .map(|r| r.trim().trim_matches(['<', '>']).to_string())
            .filter(|r| !r.is_empty() && !r.contains('\r') && !r.contains('\n'))
            .collect();
        if !clean_refs.is_empty() {
            builder = builder.references(clean_refs);
        }
    }

    match draft.priority {
        MessagePriority::High => {
            builder = builder
                .header("X-Priority", mail_builder::headers::text::Text::new("1 (Highest)"))
                .header("Importance", mail_builder::headers::text::Text::new("High"));
        }
        MessagePriority::Low => {
            builder = builder
                .header("X-Priority", mail_builder::headers::text::Text::new("5 (Lowest)"))
                .header("Importance", mail_builder::headers::text::Text::new("Low"));
        }
        MessagePriority::Normal => {}
    }

    if draft.request_read_receipt {
        builder = builder.header(
            "Disposition-Notification-To",
            to_mb_address(&from_valid),
        );
    }

    if draft.is_html {
        let clean_html = sanitize_email_html(&draft.html_body, false, false).html;
        let plain_fallback = if draft.plain_body.trim().is_empty() {
            html_to_plain_text(&clean_html)
        } else {
            draft.plain_body.clone()
        };
        builder = builder.text_body(plain_fallback).html_body(clean_html);
    } else {
        builder = builder.text_body(draft.plain_body.clone());
    }

    for att in &draft.attachments {
        let bytes = fs::read(&att.path).map_err(|e| {
            MailError::Validation(format!(
                "Failed to read attachment '{}': {e}",
                att.filename
            ))
        })?;
        if att.is_inline {
            let cid = att
                .content_id
                .clone()
                .unwrap_or_else(|| format!("{}@tenebraemail", att.id));
            builder = builder.inline(att.content_type.clone(), cid, bytes);
        } else {
            builder = builder.attachment(att.content_type.clone(), att.filename.clone(), bytes);
        }
    }

    let raw_rfc5322 = builder
        .write_to_vec()
        .map_err(|e| MailError::Mime(format!("Failed to assemble RFC 5322 message: {e}")))?;

    let mut all_recipients = Vec::with_capacity(to_addrs.len() + cc_addrs.len() + bcc_addrs.len());
    all_recipients.extend(to_addrs.iter().cloned());
    all_recipients.extend(cc_addrs.iter().cloned());
    all_recipients.extend(bcc_addrs);

    Ok(BuiltOutgoingEmail {
        from: from_valid,
        to: to_addrs,
        cc: cc_addrs,
        recipients: all_recipients,
        raw_rfc5322,
        message_id: format!("<{message_id}>"),
    })
}

/// Builds RFC 5322 MIME bytes for saving a draft remotely (e.g. IMAP `APPEND (\Draft \Seen)`).
/// Unlike `build_rfc5322_message`, this allows empty recipients and empty subjects, and stamps
/// `X-Tenebrae-Draft-Id` so subsequent saves cleanly supersede the previous remote copy.
pub fn build_rfc5322_draft_bytes(
    draft: &DraftMessage,
    account: &AccountConfig,
) -> Result<Vec<u8>> {
    let from = draft.from.clone().unwrap_or_else(|| {
        EmailAddress::new(Some(account.display_name.clone()), account.email.clone())
    });
    let from_valid = validate_email_address(&from.format_display()).unwrap_or_else(|_| {
        EmailAddress::new(Some(account.display_name.clone()), account.email.clone())
    });
    let clean_subject = draft.subject.replace(['\r', '\n'], " ");

    let parse_lenient = |list: &[String]| -> Vec<EmailAddress> {
        list.iter()
            .flat_map(|s| s.split([',', ';']))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .filter_map(|s| validate_email_address(s).ok())
            .collect()
    };
    let to_addrs = parse_lenient(&draft.to);
    let cc_addrs = parse_lenient(&draft.cc);
    let bcc_addrs = parse_lenient(&draft.bcc);

    let domain = from_valid
        .address
        .split('@')
        .nth(1)
        .unwrap_or("localhost");
    let message_id = format!("draft-{}@{}", uuid::Uuid::new_v4(), domain);

    let mut builder = MessageBuilder::new()
        .from(to_mb_address(&from_valid))
        .subject(clean_subject.trim())
        .message_id(message_id)
        .header(
            "User-Agent",
            mail_builder::headers::text::Text::new("TenebraeMail (Rust; KDE Frameworks)"),
        )
        .header(
            "X-Tenebrae-Draft-Id",
            mail_builder::headers::text::Text::new(draft.id.clone()),
        );

    if !to_addrs.is_empty() {
        builder = builder.to(to_addrs.iter().map(to_mb_address).collect::<Vec<_>>());
    }
    if !cc_addrs.is_empty() {
        builder = builder.cc(cc_addrs.iter().map(to_mb_address).collect::<Vec<_>>());
    }
    if !bcc_addrs.is_empty() {
        builder = builder.bcc(bcc_addrs.iter().map(to_mb_address).collect::<Vec<_>>());
    }

    if let Some(ref rt) = draft.reply_to {
        if let Ok(rt_valid) = validate_email_address(rt) {
            builder = builder.reply_to(to_mb_address(&rt_valid));
        }
    }

    if let Some(ref irt) = draft.in_reply_to {
        let clean = irt.trim().trim_matches(['<', '>']);
        if !clean.is_empty() && !clean.contains('\r') && !clean.contains('\n') {
            builder = builder.in_reply_to(clean.to_string());
        }
    }

    if !draft.references.is_empty() {
        let clean_refs: Vec<String> = draft
            .references
            .iter()
            .map(|r| r.trim().trim_matches(['<', '>']).to_string())
            .filter(|r| !r.is_empty() && !r.contains('\r') && !r.contains('\n'))
            .collect();
        if !clean_refs.is_empty() {
            builder = builder.references(clean_refs);
        }
    }

    if draft.is_html {
        let clean_html = sanitize_email_html(&draft.html_body, false, false).html;
        let plain_fallback = if draft.plain_body.trim().is_empty() {
            html_to_plain_text(&clean_html)
        } else {
            draft.plain_body.clone()
        };
        builder = builder.text_body(plain_fallback).html_body(clean_html);
    } else {
        builder = builder.text_body(draft.plain_body.clone());
    }

    for att in &draft.attachments {
        if let Ok(bytes) = fs::read(&att.path) {
            if att.is_inline {
                let cid = att
                    .content_id
                    .clone()
                    .unwrap_or_else(|| format!("{}@tenebraemail", att.id));
                builder = builder.inline(att.content_type.clone(), cid, bytes);
            } else {
                builder = builder.attachment(
                    att.content_type.clone(),
                    sanitize_attachment_filename(&att.filename),
                    bytes,
                );
            }
        }
    }

    builder
        .write_to_vec()
        .map_err(|e| MailError::Mime(format!("Failed to assemble RFC 5322 draft: {e}")))
}

fn to_mb_address(addr: &EmailAddress) -> MbAddress<'static> {
    match &addr.name {
        Some(n) if !n.is_empty() => {
            MbAddress::new_address(Some(n.clone()), addr.address.clone())
        }
        _ => MbAddress::new_address(None::<String>, addr.address.clone()),
    }
}

fn ensure_prefix(subject: &str, prefix: &str) -> String {
    let trimmed = subject.trim();
    if trimmed
        .to_ascii_lowercase()
        .starts_with(&prefix.to_ascii_lowercase())
    {
        trimmed.to_string()
    } else {
        format!("{prefix}{trimmed}")
    }
}

fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, IncomingProtocol, TlsMode};

    fn test_account() -> AccountConfig {
        AccountConfig {
            id: "acc1".into(),
            display_name: "Ada Lovelace".into(),
            email: "ada@example.com".into(),
            username: "ada@example.com".into(),
            incoming_protocol: IncomingProtocol::Imap,
            incoming_host: "imap.example.com".into(),
            incoming_port: 993,
            incoming_tls: TlsMode::ImplicitTls,
            jmap_url: None,
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            smtp_tls: TlsMode::ImplicitTls,
            auth_method: AuthMethod::Password,
            oauth_provider: None,
            oauth_client_id: None,
            oauth_auth_url: None,
            oauth_token_url: None,
            reply_to: None,
            signature_plain: "Best,\nAda".into(),
            signature_html: String::new(),
            signature_above_quote: true,
            check_interval_secs: 300,
            pop3_leave_on_server: true,
            sync_sent_folder: true,
            enabled: true,
            notifications_enabled: true,
            aliases: vec![],
        }
    }

    #[test]
    fn builds_multipart_alternative_with_priority_and_receipt() {
        let acct = test_account();
        let mut draft = DraftMessage::default();
        draft.account_id = acct.id.clone();
        draft.to = vec!["Bob <bob@example.com>".into()];
        draft.bcc = vec!["secret@example.com".into()];
        draft.subject = "Launch Plan".into();
        draft.is_html = true;
        draft.html_body = "<p>Hello <b>Bob</b>, please find attached report.</p>".into();
        draft.priority = MessagePriority::High;
        draft.request_read_receipt = true;

        assert!(should_warn_missing_attachment(&draft));

        let built = build_rfc5322_message(&draft, &acct).unwrap();
        let raw_str = String::from_utf8_lossy(&built.raw_rfc5322);
        assert!(raw_str.contains("Launch Plan"));
        assert!(raw_str.contains("X-Priority: 1 (Highest)"));
        assert!(raw_str.contains("Disposition-Notification-To:"));
        assert!(raw_str.contains("text/plain"));
        assert!(raw_str.contains("text/html"));
        // BCC must NOT leak in headers, only in envelope recipients!
        assert!(!raw_str.contains("secret@example.com"));
        assert_eq!(built.recipients.len(), 2);
    }

    #[test]
    fn rejects_crlf_header_injection() {
        let acct = test_account();
        let mut draft = DraftMessage::default();
        draft.to = vec!["bob@example.com".into()];
        draft.subject = "Hello\r\nBcc: attacker@evil.com".into();
        assert!(build_rfc5322_message(&draft, &acct).is_err());
    }

    #[test]
    fn reply_auto_selects_matching_alias_and_excludes_from_reply_all() {
        use crate::config::AccountAlias;
        use crate::models::{MessageEnvelope, MessageFlags, SecurityMetadata};

        let mut acct = test_account();
        acct.aliases.push(AccountAlias {
            email: "support@mydomain.com".into(),
            display_name: "Alice Support".into(),
            reply_to: None,
            signature_plain: Some("Support Team".into()),
            jmap_identity_id: Some("id-42".into()),
        });

        let orig = MessageDetail {
            envelope: MessageEnvelope {
                id: "m1".into(),
                account_id: acct.id.clone(),
                folder_id: "f1".into(),
                remote_uid: "1".into(),
                message_id_header: Some("<orig@client.org>".into()),
                in_reply_to: None,
                references: vec![],
                subject: "Need help".into(),
                from: vec![EmailAddress::new(Some("Client".into()), "client@org.com")],
                to: vec![EmailAddress::new(None, "support@mydomain.com")],
                cc: vec![EmailAddress::new(Some("Colleague".into()), "colleague@org.com")],
                reply_to: vec![],
                date: Utc::now(),
                snippet: "Hi".into(),
                flags: MessageFlags::default(),
                has_attachments: false,
                has_body_cached: true,
                size_bytes: 120,
                is_pinned: false,
                security: SecurityMetadata::default(),
            },
            text_body: Some("Hi there".into()),
            html_body_sanitized: None,
            has_blocked_remote_images: false,
            raw_html_available: false,
            attachments: vec![],
        };

        let draft = prepare_draft(ComposeMode::ReplyAll, &acct, Some(&orig), false, false);
        let from = draft.from.as_ref().unwrap();
        assert_eq!(from.address, "support@mydomain.com");
        assert_eq!(from.name.as_deref(), Some("Alice Support"));
        assert!(draft.plain_body.contains("Support Team"));
        assert!(draft.cc.iter().all(|c| !c.contains("support@mydomain.com")));
        assert!(draft.cc.iter().any(|c| c.contains("colleague@org.com")));
    }

    #[test]
    fn reply_auto_selects_wildcard_custom_domain_alias() {
        use crate::config::AccountAlias;
        use crate::models::{MessageEnvelope, MessageFlags, SecurityMetadata};

        let mut acct = test_account();
        acct.aliases.push(AccountAlias {
            email: "*@chucrutes.com".into(),
            display_name: "Alice Custom".into(),
            reply_to: None,
            signature_plain: Some("Chucrutes Sig".into()),
            jmap_identity_id: Some("id-wc".into()),
        });

        let orig = MessageDetail {
            envelope: MessageEnvelope {
                id: "m2".into(),
                account_id: acct.id.clone(),
                folder_id: "f1".into(),
                remote_uid: "2".into(),
                message_id_header: Some("<orig2@shop.com>".into()),
                in_reply_to: None,
                references: vec![],
                subject: "Order #123".into(),
                from: vec![EmailAddress::new(Some("Shop".into()), "orders@shop.com")],
                to: vec![EmailAddress::new(None, "shop@chucrutes.com")],
                cc: vec![EmailAddress::new(Some("Friend".into()), "friend@example.org")],
                reply_to: vec![],
                date: Utc::now(),
                snippet: "Thanks".into(),
                flags: MessageFlags::default(),
                has_attachments: false,
                has_body_cached: true,
                size_bytes: 120,
                is_pinned: false,
                security: SecurityMetadata::default(),
            },
            text_body: Some("Order confirmed".into()),
            html_body_sanitized: None,
            has_blocked_remote_images: false,
            raw_html_available: false,
            attachments: vec![],
        };

        let draft = prepare_draft(ComposeMode::ReplyAll, &acct, Some(&orig), false, false);
        let from = draft.from.as_ref().unwrap();
        assert_eq!(from.address, "shop@chucrutes.com");
        assert_eq!(from.name.as_deref(), Some("Alice Custom"));
        assert!(draft.plain_body.contains("Chucrutes Sig"));
        assert!(draft.cc.iter().all(|c| !c.contains("shop@chucrutes.com")));
        assert!(draft.cc.iter().any(|c| c.contains("friend@example.org")));
    }

    #[test]
    fn draft_builder_allows_empty_recipients_and_stamps_draft_id() {
        let acct = test_account();
        let mut draft = DraftMessage::default();
        draft.id = "draft-abc-123".into();
        draft.account_id = acct.id.clone();
        draft.subject = "".into();
        draft.is_html = false;
        draft.plain_body = "Work in progress note".into();

        let bytes = build_rfc5322_draft_bytes(&draft, &acct).unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        assert!(raw.contains("X-Tenebrae-Draft-Id: draft-abc-123"));
        assert!(raw.contains("Work in progress note"));
    }
}
