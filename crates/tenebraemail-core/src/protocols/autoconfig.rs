use crate::error::{MailError, Result};
use crate::models::{AuthMethod, IncomingProtocol, ProviderSettings, TlsMode};
use crate::protocols::oauth2;
use reqwest::Client;
use std::time::Duration;

/// Auto-discovers mail server settings for an email address using:
/// 1. Built-in verified provider table (Gmail, Outlook/Office365, Fastmail, iCloud, Yahoo, Zoho, Posteo, Mailbox.org, Disroot, GMX)
/// 2. Mozilla ISPDB (`https://autoconfig.thunderbird.net/v1.1/<domain>`)
/// 3. Standard convention fallback (`imap.<domain>:993`, `smtp.<domain>:465`)
pub async fn autodiscover(email: &str) -> Result<ProviderSettings> {
    let trimmed = email.trim();
    let domain = trimmed
        .split('@')
        .nth(1)
        .map(|d| d.trim().to_ascii_lowercase())
        .filter(|d| !d.is_empty() && d.contains('.'))
        .ok_or_else(|| MailError::Autoconfig(format!("Invalid email address: {email}")))?;

    if let Some(known) = lookup_builtin_provider(&domain, trimmed) {
        return Ok(known);
    }

    if let Ok(Some(ispdb)) = query_mozilla_ispdb(&domain, trimmed).await {
        return Ok(ispdb);
    }

    Ok(ProviderSettings {
        provider_name: format!("Custom ({domain})"),
        incoming_protocol: IncomingProtocol::Imap,
        incoming_host: format!("imap.{domain}"),
        incoming_port: 993,
        incoming_tls: TlsMode::ImplicitTls,
        smtp_host: format!("smtp.{domain}"),
        smtp_port: 465,
        smtp_tls: TlsMode::ImplicitTls,
        jmap_url: None,
        username_hint: trimmed.to_string(),
        recommended_auth: AuthMethod::Password,
        oauth_provider_id: None,
    })
}

fn lookup_builtin_provider(domain: &str, email: &str) -> Option<ProviderSettings> {
    let oauth_id = oauth2::detect_provider_for_email(email).map(|p| p.id);
    let make_imap = |name: &str,
                     ih: &str,
                     ip: u16,
                     it: TlsMode,
                     sh: &str,
                     sp: u16,
                     st: TlsMode,
                     oauth: Option<String>| {
        ProviderSettings {
            provider_name: name.to_string(),
            incoming_protocol: IncomingProtocol::Imap,
            incoming_host: ih.to_string(),
            incoming_port: ip,
            incoming_tls: it,
            smtp_host: sh.to_string(),
            smtp_port: sp,
            smtp_tls: st,
            jmap_url: None,
            username_hint: email.to_string(),
            recommended_auth: if oauth.is_some() {
                AuthMethod::OAuth2
            } else {
                AuthMethod::Password
            },
            oauth_provider_id: oauth,
        }
    };

    match domain {
        "gmail.com" | "googlemail.com" => Some(make_imap(
            "Gmail",
            "imap.gmail.com",
            993,
            TlsMode::ImplicitTls,
            "smtp.gmail.com",
            465,
            TlsMode::ImplicitTls,
            oauth_id,
        )),
        "outlook.com" | "hotmail.com" | "live.com" | "msn.com" => Some(make_imap(
            "Outlook / Microsoft 365",
            "outlook.office365.com",
            993,
            TlsMode::ImplicitTls,
            "smtp.office365.com",
            587,
            TlsMode::StartTls,
            oauth_id,
        )),
        "fastmail.com" | "fastmail.fm" => Some(ProviderSettings {
            provider_name: "Fastmail (JMAP / IMAP)".to_string(),
            incoming_protocol: IncomingProtocol::Jmap,
            incoming_host: "imap.fastmail.com".to_string(),
            incoming_port: 993,
            incoming_tls: TlsMode::ImplicitTls,
            smtp_host: "smtp.fastmail.com".to_string(),
            smtp_port: 465,
            smtp_tls: TlsMode::ImplicitTls,
            jmap_url: Some("https://api.fastmail.com/jmap/session".to_string()),
            username_hint: email.to_string(),
            recommended_auth: AuthMethod::Password,
            oauth_provider_id: None,
        }),
        "icloud.com" | "me.com" | "mac.com" => Some(make_imap(
            "iCloud Mail",
            "imap.mail.me.com",
            993,
            TlsMode::ImplicitTls,
            "smtp.mail.me.com",
            587,
            TlsMode::StartTls,
            None,
        )),
        "yahoo.com" | "ymail.com" => Some(make_imap(
            "Yahoo Mail",
            "imap.mail.yahoo.com",
            993,
            TlsMode::ImplicitTls,
            "smtp.mail.yahoo.com",
            465,
            TlsMode::ImplicitTls,
            oauth_id,
        )),
        "zoho.com" | "zohomail.com" => Some(make_imap(
            "Zoho Mail",
            "imappro.zoho.com",
            993,
            TlsMode::ImplicitTls,
            "smtppro.zoho.com",
            465,
            TlsMode::ImplicitTls,
            oauth_id,
        )),
        "aol.com" => Some(make_imap(
            "AOL Mail",
            "imap.aol.com",
            993,
            TlsMode::ImplicitTls,
            "smtp.aol.com",
            465,
            TlsMode::ImplicitTls,
            oauth_id,
        )),
        "posteo.de" | "posteo.net" | "posteo.org" => Some(make_imap(
            "Posteo",
            "posteo.de",
            993,
            TlsMode::ImplicitTls,
            "posteo.de",
            465,
            TlsMode::ImplicitTls,
            None,
        )),
        "mailbox.org" => Some(make_imap(
            "Mailbox.org",
            "imap.mailbox.org",
            993,
            TlsMode::ImplicitTls,
            "smtp.mailbox.org",
            465,
            TlsMode::ImplicitTls,
            None,
        )),
        "disroot.org" => Some(make_imap(
            "Disroot",
            "disroot.org",
            993,
            TlsMode::ImplicitTls,
            "disroot.org",
            587,
            TlsMode::StartTls,
            None,
        )),
        "gmx.com" | "gmx.net" | "gmx.de" => Some(make_imap(
            "GMX Mail",
            "imap.gmx.com",
            993,
            TlsMode::ImplicitTls,
            "mail.gmx.com",
            587,
            TlsMode::StartTls,
            None,
        )),
        _ => None,
    }
}

async fn query_mozilla_ispdb(domain: &str, email: &str) -> Result<Option<ProviderSettings>> {
    let client = Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent("TenebraeMail/0.1")
        .build()
        .map_err(|e| MailError::Autoconfig(e.to_string()))?;

    let url = format!("https://autoconfig.thunderbird.net/v1.1/{domain}");
    let resp = match client.get(&url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(None),
    };
    let xml = resp
        .text()
        .await
        .map_err(|e| MailError::Autoconfig(e.to_string()))?;

    let provider_name = extract_xml_tag(&xml, "displayShortName")
        .or_else(|| extract_xml_tag(&xml, "displayName"))
        .unwrap_or_else(|| domain.to_string());

    let incoming_block = extract_server_block(&xml, "incomingServer", "imap")
        .or_else(|| extract_server_block(&xml, "incomingServer", "pop3"));
    let outgoing_block = extract_server_block(&xml, "outgoingServer", "smtp");

    let (Some((proto, in_xml)), Some((_, out_xml))) = (incoming_block, outgoing_block) else {
        return Ok(None);
    };

    let incoming_host = extract_xml_tag(&in_xml, "hostname").unwrap_or_default();
    let incoming_port = extract_xml_tag(&in_xml, "port")
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(993);
    let incoming_tls = parse_socket_type(extract_xml_tag(&in_xml, "socketType").as_deref());

    let smtp_host = extract_xml_tag(&out_xml, "hostname").unwrap_or_default();
    let smtp_port = extract_xml_tag(&out_xml, "port")
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(465);
    let smtp_tls = parse_socket_type(extract_xml_tag(&out_xml, "socketType").as_deref());

    if incoming_host.is_empty() || smtp_host.is_empty() {
        return Ok(None);
    }

    Ok(Some(ProviderSettings {
        provider_name,
        incoming_protocol: if proto == "pop3" {
            IncomingProtocol::Pop3
        } else {
            IncomingProtocol::Imap
        },
        incoming_host,
        incoming_port,
        incoming_tls,
        smtp_host,
        smtp_port,
        smtp_tls,
        jmap_url: None,
        username_hint: email.to_string(),
        recommended_auth: AuthMethod::Password,
        oauth_provider_id: None,
    }))
}

fn extract_server_block(xml: &str, tag: &str, proto: &str) -> Option<(String, String)> {
    let marker = format!("<{tag} type=\"{proto}\"");
    let start = xml.find(&marker)?;
    let close = format!("</{tag}>");
    let end = xml[start..].find(&close)?;
    Some((
        proto.to_string(),
        xml[start..start + end + close.len()].to_string(),
    ))
}

fn extract_xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(xml[start..start + end].trim().to_string())
}

fn parse_socket_type(st: Option<&str>) -> TlsMode {
    match st.map(|s| s.to_ascii_uppercase()).as_deref() {
        Some("STARTTLS") => TlsMode::StartTls,
        _ => TlsMode::ImplicitTls,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn builtin_providers_discover_instantly() {
        let gmail = autodiscover("alice@gmail.com").await.unwrap();
        assert_eq!(gmail.incoming_host, "imap.gmail.com");
        assert_eq!(gmail.incoming_port, 993);
        assert_eq!(gmail.smtp_host, "smtp.gmail.com");

        let fastmail = autodiscover("bob@fastmail.com").await.unwrap();
        assert_eq!(fastmail.incoming_protocol, IncomingProtocol::Jmap);
        assert!(fastmail.jmap_url.is_some());
    }
}
