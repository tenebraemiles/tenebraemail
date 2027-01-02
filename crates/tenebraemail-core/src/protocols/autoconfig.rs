use crate::error::{MailError, Result};
use crate::models::{AuthMethod, IncomingProtocol, ProviderSettings, TlsMode};
use crate::protocols::oauth2;
use reqwest::{redirect, Client};
use serde::Deserialize;
use std::cmp::Reverse;
use std::sync::OnceLock;
use std::time::Duration;

const MAX_AUTOCONFIG_XML_BYTES: usize = 256 * 1024;
static AUTOCONFIG_CLIENT: OnceLock<Client> = OnceLock::new();

/// Auto-discovers mail server settings for an email address using:
/// 1. Built-in verified provider table (Gmail, Outlook/M365, Fastmail, iCloud, Yahoo, Zoho, Posteo, Mailbox.org, Disroot, GMX)
/// 2. RFC 6186 / RFC 8314 / RFC 8620 DNS SRV records (`_imaps`, `_imap`, `_submissions`, `_submission`, `_jmap`) and DNS MX host detection (e.g. custom domains hosted on Fastmail, Google Workspace, Microsoft 365, Zoho, iCloud)
/// 3. Domain-hosted Autoconfig XML & Mozilla ISPDB (`https://autoconfig.thunderbird.net/v1.1/<domain>`)
/// 4. Standard convention fallback (`imap.<domain>:993`, `smtp.<domain>:465`)
pub async fn autodiscover(email: &str) -> Result<ProviderSettings> {
    let trimmed = email.trim();
    let domain = extract_domain(trimmed)
        .ok_or_else(|| MailError::Autoconfig(format!("Invalid email address: {email}")))?;

    if let Some(known) = lookup_builtin_provider(&domain, trimmed) {
        return Ok(known);
    }

    let client = build_client()?;

    // Run DNS SRV + MX discovery and Autoconfig XML / Mozilla ISPDB concurrently.
    let (dns_res, xml_res) = tokio::join!(
        discover_via_dns(client, &domain, trimmed),
        discover_via_autoconfig_xml(client, &domain, trimmed),
    );

    if let Some(dns_settings) = dns_res {
        return Ok(dns_settings);
    }

    if let Ok(Some(ispdb)) = xml_res {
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

/// Discovers a JMAP session URL for an email address's domain (via `_jmap._tcp.<domain>` SRV
/// or Fastmail MX records), enabling automatic alias discovery even for custom-domain accounts
/// configured over IMAP.
pub async fn discover_jmap_session_url(email: &str) -> Option<String> {
    let domain = extract_domain(email)?;
    if is_fastmail_public_domain(&domain) {
        return Some("https://api.fastmail.com/jmap/session".to_string());
    }
    let client = build_client().ok()?;
    let jmap_name = format!("_jmap._tcp.{domain}");
    let (jmap_srvs, mx_hosts) = tokio::join!(
        query_srv_records(client, &jmap_name),
        query_mx_records(client, &domain),
    );
    if let Some(best) = jmap_srvs.first() {
        return Some(jmap_session_url_from_srv(best));
    }
    if mx_hosts.iter().any(|h| is_fastmail_host(h)) {
        return Some("https://api.fastmail.com/jmap/session".to_string());
    }
    None
}

fn extract_domain(email: &str) -> Option<String> {
    let trimmed = email.trim();
    let (local, raw_domain) = trimmed.rsplit_once('@')?;
    if local.is_empty() || local.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let domain = raw_domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if domain.is_empty() || domain.len() > 253 || !domain.contains('.') {
        return None;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    for label in &labels {
        if label.is_empty()
            || label.len() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return None;
        }
    }
    // Reject IPv4 literals (all-numeric TLD like `127.0.0.1`) or non-alpha TLDs.
    if labels.last()?.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(domain)
}

fn build_client() -> Result<&'static Client> {
    if let Some(c) = AUTOCONFIG_CLIENT.get() {
        return Ok(c);
    }
    let policy = redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 3 || attempt.url().scheme() != "https" {
            attempt.stop()
        } else {
            attempt.follow()
        }
    });
    let client = Client::builder()
        .timeout(Duration::from_secs(6))
        .redirect(policy)
        .user_agent("TenebraeMail/0.4")
        .build()
        .map_err(|e| MailError::Autoconfig(e.to_string()))?;
    Ok(AUTOCONFIG_CLIENT.get_or_init(|| client))
}

fn is_fastmail_public_domain(domain: &str) -> bool {
    matches!(
        domain,
        "fastmail.com"
            | "fastmail.fm"
            | "fastmail.net"
            | "fastmail.org"
            | "fastmail.us"
            | "fastmail.to"
            | "fastmail.co.uk"
            | "fastmail.cn"
            | "fastmail.de"
            | "fastmail.es"
            | "fastmail.fr"
            | "fastmail.im"
            | "fastmail.in"
            | "fastmail.jp"
            | "fastmail.mx"
            | "fastmail.nl"
            | "fastmail.se"
            | "fastmail.tw"
            | "messagingengine.com"
            | "sent.com"
            | "imap.cc"
            | "eml.cc"
            | "fmail.co.uk"
            | "fastinbox.com"
            | "fastmailbox.net"
            | "fastmessaging.com"
            | "ownmail.net"
    )
}

pub(crate) fn is_fastmail_host(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    h == "fastmail.com"
        || h.ends_with(".fastmail.com")
        || h == "fastmail.fm"
        || h.ends_with(".fastmail.fm")
        || h == "messagingengine.com"
        || h.ends_with(".messagingengine.com")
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

    if is_fastmail_public_domain(domain) {
        return Some(ProviderSettings {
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
        });
    }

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

// --- RFC 6186 / RFC 8314 / RFC 8620 DNS SRV + MX discovery ---

#[derive(Debug, Clone, PartialEq, Eq)]
struct SrvRecord {
    priority: u16,
    weight: u16,
    port: u16,
    target: String,
}

#[derive(Debug, Deserialize)]
struct DohResponse {
    #[serde(rename = "Status", default)]
    status: u32,
    #[serde(rename = "Answer", default)]
    answer: Vec<DohAnswer>,
}

#[derive(Debug, Deserialize)]
struct DohAnswer {
    #[serde(rename = "type", default)]
    rr_type: u16,
    #[serde(default)]
    data: String,
}

/// Queries DNS records via DNS-over-HTTPS (Cloudflare with Google fallback) so DNS SRV & MX
/// discovery works consistently over TLS on both Linux and Windows with zero OS resolver quirks.
async fn query_doh_answers(client: &Client, name: &str, rr_type: &str) -> Vec<DohAnswer> {
    let cf_url = format!(
        "https://cloudflare-dns.com/dns-query?name={}&type={}",
        urlencoding_dns(name),
        rr_type
    );
    if let Ok(resp) = client
        .get(&cf_url)
        .header("Accept", "application/dns-json")
        .send()
        .await
    {
        if resp.status().is_success() {
            if let Ok(parsed) = resp.json::<DohResponse>().await {
                if parsed.status == 0 {
                    return parsed.answer;
                }
            }
        }
    }

    let google_url = format!(
        "https://dns.google/resolve?name={}&type={}",
        urlencoding_dns(name),
        rr_type
    );
    if let Ok(resp) = client.get(&google_url).send().await {
        if resp.status().is_success() {
            if let Ok(parsed) = resp.json::<DohResponse>().await {
                if parsed.status == 0 {
                    return parsed.answer;
                }
            }
        }
    }

    Vec::new()
}

fn urlencoding_dns(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect()
}

async fn query_srv_records(client: &Client, name: &str) -> Vec<SrvRecord> {
    let answers = query_doh_answers(client, name, "SRV").await;
    parse_srv_records(&answers)
}

async fn query_mx_records(client: &Client, domain: &str) -> Vec<String> {
    let answers = query_doh_answers(client, domain, "MX").await;
    parse_mx_records(&answers)
}

fn parse_srv_records(answers: &[DohAnswer]) -> Vec<SrvRecord> {
    let mut records = Vec::new();
    for ans in answers {
        // SRV RR type = 33
        if ans.rr_type != 0 && ans.rr_type != 33 {
            continue;
        }
        let parts: Vec<&str> = ans.data.split_whitespace().collect();
        if parts.len() < 4 {
            continue;
        }
        let (Ok(priority), Ok(weight), Ok(port)) = (
            parts[0].parse::<u16>(),
            parts[1].parse::<u16>(),
            parts[2].parse::<u16>(),
        ) else {
            continue;
        };
        let target = parts[3].trim_end_matches('.').to_ascii_lowercase();
        // RFC 6186: target "." or port 0 means the service is explicitly not offered.
        if target.is_empty() || port == 0 {
            continue;
        }
        records.push(SrvRecord {
            priority,
            weight,
            port,
            target,
        });
    }
    records.sort_by_key(|r| (r.priority, Reverse(r.weight)));
    records
}

fn parse_mx_records(answers: &[DohAnswer]) -> Vec<String> {
    let mut mx: Vec<(u16, String)> = Vec::new();
    for ans in answers {
        // MX RR type = 15
        if ans.rr_type != 0 && ans.rr_type != 15 {
            continue;
        }
        let parts: Vec<&str> = ans.data.split_whitespace().collect();
        if parts.len() < 2 {
            continue;
        }
        let pref = parts[0].parse::<u16>().unwrap_or(100);
        let host = parts[1].trim_end_matches('.').to_ascii_lowercase();
        if !host.is_empty() {
            mx.push((pref, host));
        }
    }
    mx.sort_by_key(|(pref, _)| *pref);
    mx.into_iter().map(|(_, h)| h).collect()
}

fn jmap_session_url_from_srv(srv: &SrvRecord) -> String {
    if srv.target == "api.fastmail.com" && srv.port == 443 {
        return "https://api.fastmail.com/jmap/session".to_string();
    }
    if srv.port == 443 {
        format!("https://{}/.well-known/jmap", srv.target)
    } else {
        format!("https://{}:{}/.well-known/jmap", srv.target, srv.port)
    }
}

async fn discover_via_dns(
    client: &Client,
    domain: &str,
    email: &str,
) -> Option<ProviderSettings> {
    let imaps_name = format!("_imaps._tcp.{domain}");
    let imap_name = format!("_imap._tcp.{domain}");
    let submissions_name = format!("_submissions._tcp.{domain}");
    let submission_name = format!("_submission._tcp.{domain}");
    let jmap_name = format!("_jmap._tcp.{domain}");
    let (imaps_srv, imap_srv, submissions_srv, submission_srv, jmap_srv, mx_hosts) = tokio::join!(
        query_srv_records(client, &imaps_name),
        query_srv_records(client, &imap_name),
        query_srv_records(client, &submissions_name),
        query_srv_records(client, &submission_name),
        query_srv_records(client, &jmap_name),
        query_mx_records(client, domain),
    );

    assemble_dns_provider_settings(
        domain,
        email,
        &imaps_srv,
        &imap_srv,
        &submissions_srv,
        &submission_srv,
        &jmap_srv,
        &mx_hosts,
    )
}

#[allow(clippy::too_many_arguments)]
fn assemble_dns_provider_settings(
    domain: &str,
    email: &str,
    imaps_srv: &[SrvRecord],
    imap_srv: &[SrvRecord],
    submissions_srv: &[SrvRecord],
    submission_srv: &[SrvRecord],
    jmap_srv: &[SrvRecord],
    mx_hosts: &[String],
) -> Option<ProviderSettings> {
    let mx_provider = detect_provider_from_mx(mx_hosts, email);

    let incoming_srv = imaps_srv
        .first()
        .map(|s| (s.target.clone(), s.port, TlsMode::ImplicitTls))
        .or_else(|| {
            imap_srv
                .first()
                .map(|s| (s.target.clone(), s.port, TlsMode::StartTls))
        });

    let outgoing_srv = submissions_srv
        .first()
        .map(|s| (s.target.clone(), s.port, TlsMode::ImplicitTls))
        .or_else(|| {
            submission_srv
                .first()
                .map(|s| (s.target.clone(), s.port, TlsMode::StartTls))
        });

    let mut jmap_url = jmap_srv.first().map(jmap_session_url_from_srv);

    // Check whether SRV or MX points to Fastmail.
    let srv_is_fastmail = incoming_srv
        .as_ref()
        .map(|(h, _, _)| is_fastmail_host(h))
        .unwrap_or(false)
        || outgoing_srv
            .as_ref()
            .map(|(h, _, _)| is_fastmail_host(h))
            .unwrap_or(false)
        || jmap_srv.first().map(|s| is_fastmail_host(&s.target)).unwrap_or(false);
    let mx_is_fastmail = mx_hosts.iter().any(|h| is_fastmail_host(h));

    if srv_is_fastmail || mx_is_fastmail {
        let (in_host, in_port, in_tls) = incoming_srv
            .unwrap_or_else(|| ("imap.fastmail.com".to_string(), 993, TlsMode::ImplicitTls));
        let (smtp_host, smtp_port, smtp_tls) = outgoing_srv
            .unwrap_or_else(|| ("smtp.fastmail.com".to_string(), 465, TlsMode::ImplicitTls));
        if jmap_url.is_none() {
            jmap_url = Some("https://api.fastmail.com/jmap/session".to_string());
        }
        return Some(ProviderSettings {
            provider_name: format!("Fastmail ({domain})"),
            // Keep IMAP selected so IMAP/SMTP servers are immediately visible and work
            // out-of-the-box with a Fastmail App Password, while still populating jmap_url
            // for automatic Fastmail alias discovery or optional JMAP switching.
            incoming_protocol: IncomingProtocol::Imap,
            incoming_host: in_host,
            incoming_port: in_port,
            incoming_tls: in_tls,
            smtp_host,
            smtp_port,
            smtp_tls,
            jmap_url,
            username_hint: email.to_string(),
            recommended_auth: AuthMethod::Password,
            oauth_provider_id: None,
        });
    }

    // If MX matched a known hosted provider (Google Workspace, Microsoft 365, Zoho, iCloud, etc.),
    // return it (enriching with any explicit SRV JMAP URL if present).
    if let Some(mut settings) = mx_provider {
        if let Some((h, p, t)) = incoming_srv {
            settings.incoming_host = h;
            settings.incoming_port = p;
            settings.incoming_tls = t;
        }
        if let Some((h, p, t)) = outgoing_srv {
            settings.smtp_host = h;
            settings.smtp_port = p;
            settings.smtp_tls = t;
        }
        if jmap_url.is_some() {
            settings.jmap_url = jmap_url;
        }
        return Some(settings);
    }

    // Generic RFC 6186 / 8314 / 8620 SRV discovery for any custom mail server.
    if incoming_srv.is_some() || outgoing_srv.is_some() || jmap_url.is_some() {
        let (in_host, in_port, in_tls) = incoming_srv
            .unwrap_or_else(|| (format!("imap.{domain}"), 993, TlsMode::ImplicitTls));
        let (smtp_host, smtp_port, smtp_tls) = outgoing_srv
            .unwrap_or_else(|| (format!("smtp.{domain}"), 465, TlsMode::ImplicitTls));
        let protocol = if jmap_url.is_some() && imaps_srv.is_empty() && imap_srv.is_empty() {
            IncomingProtocol::Jmap
        } else {
            IncomingProtocol::Imap
        };
        return Some(ProviderSettings {
            provider_name: format!("DNS SRV ({domain})"),
            incoming_protocol: protocol,
            incoming_host: in_host,
            incoming_port: in_port,
            incoming_tls: in_tls,
            smtp_host,
            smtp_port,
            smtp_tls,
            jmap_url,
            username_hint: email.to_string(),
            recommended_auth: AuthMethod::Password,
            oauth_provider_id: None,
        });
    }

    None
}

fn detect_provider_from_mx(mx_hosts: &[String], email: &str) -> Option<ProviderSettings> {
    for raw in mx_hosts {
        let mx = raw.trim().trim_end_matches('.').to_ascii_lowercase();
        if mx.ends_with(".google.com")
            || mx.ends_with(".googlemail.com")
            || mx == "smtp.google.com"
        {
            return Some(ProviderSettings {
                provider_name: "Google Workspace".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "imap.gmail.com".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtp.gmail.com".to_string(),
                smtp_port: 465,
                smtp_tls: TlsMode::ImplicitTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::OAuth2,
                oauth_provider_id: Some("google".to_string()),
            });
        }
        if mx.ends_with(".protection.outlook.com") || mx.ends_with(".eo.outlook.com") {
            return Some(ProviderSettings {
                provider_name: "Microsoft 365".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "outlook.office365.com".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtp.office365.com".to_string(),
                smtp_port: 587,
                smtp_tls: TlsMode::StartTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::OAuth2,
                oauth_provider_id: Some("microsoft".to_string()),
            });
        }
        if mx.ends_with(".zoho.com") || mx.ends_with(".zohomail.com") {
            return Some(ProviderSettings {
                provider_name: "Zoho Mail".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "imappro.zoho.com".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtppro.zoho.com".to_string(),
                smtp_port: 465,
                smtp_tls: TlsMode::ImplicitTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::Password,
                oauth_provider_id: None,
            });
        }
        if mx.ends_with(".zoho.eu") {
            return Some(ProviderSettings {
                provider_name: "Zoho Mail (EU)".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "imappro.zoho.eu".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtppro.zoho.eu".to_string(),
                smtp_port: 465,
                smtp_tls: TlsMode::ImplicitTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::Password,
                oauth_provider_id: None,
            });
        }
        if mx.ends_with(".mail.icloud.com") {
            return Some(ProviderSettings {
                provider_name: "iCloud+ Custom Domain".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "imap.mail.me.com".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtp.mail.me.com".to_string(),
                smtp_port: 587,
                smtp_tls: TlsMode::StartTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::Password,
                oauth_provider_id: None,
            });
        }
        if mx.ends_with(".migadu.com") {
            return Some(ProviderSettings {
                provider_name: "Migadu".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "imap.migadu.com".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtp.migadu.com".to_string(),
                smtp_port: 465,
                smtp_tls: TlsMode::ImplicitTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::Password,
                oauth_provider_id: None,
            });
        }
        if mx.ends_with(".purelymail.com") {
            return Some(ProviderSettings {
                provider_name: "Purelymail".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: "imap.purelymail.com".to_string(),
                incoming_port: 993,
                incoming_tls: TlsMode::ImplicitTls,
                smtp_host: "smtp.purelymail.com".to_string(),
                smtp_port: 465,
                smtp_tls: TlsMode::ImplicitTls,
                jmap_url: None,
                username_hint: email.to_string(),
                recommended_auth: AuthMethod::Password,
                oauth_provider_id: None,
            });
        }
    }
    None
}

// --- Domain-hosted Autoconfig XML & Mozilla ISPDB ---

async fn discover_via_autoconfig_xml(
    client: &Client,
    domain: &str,
    email: &str,
) -> Result<Option<ProviderSettings>> {
    let urls = [
        format!("https://autoconfig.{domain}/mail/config-v1.1.xml"),
        format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        format!("https://autoconfig.thunderbird.net/v1.1/{domain}"),
    ];
    for url in &urls {
        if let Ok(Some(settings)) = fetch_autoconfig_xml(client, url, domain, email).await {
            return Ok(Some(settings));
        }
    }
    Ok(None)
}

async fn fetch_autoconfig_xml(
    client: &Client,
    url: &str,
    domain: &str,
    email: &str,
) -> Result<Option<ProviderSettings>> {
    let mut resp = match client.get(url).send().await {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(None),
    };
    if let Some(len) = resp.content_length() {
        if len as usize > MAX_AUTOCONFIG_XML_BYTES {
            return Ok(None);
        }
    }
    let mut bytes = Vec::with_capacity(8192);
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| MailError::Autoconfig(e.to_string()))?
    {
        if bytes.len().saturating_add(chunk.len()) > MAX_AUTOCONFIG_XML_BYTES {
            return Ok(None);
        }
        bytes.extend_from_slice(&chunk);
    }
    let xml = String::from_utf8_lossy(&bytes);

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

    if incoming_host.is_empty()
        || smtp_host.is_empty()
        || incoming_host.chars().any(|c| c.is_control() || c.is_whitespace())
        || smtp_host.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Ok(None);
    }

    let jmap_url = if is_fastmail_host(&incoming_host) || is_fastmail_host(&smtp_host) {
        Some("https://api.fastmail.com/jmap/session".to_string())
    } else {
        None
    };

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
        jmap_url,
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

    #[test]
    fn extract_domain_rejects_malicious_inputs() {
        assert_eq!(extract_domain("alice@Example.COM.").as_deref(), Some("example.com"));
        assert!(extract_domain("alice@evil.com/path?x=1").is_none());
        assert!(extract_domain("alice@127.0.0.1").is_none());
        assert!(extract_domain("alice@host:8080").is_none());
        assert!(extract_domain("alice@bad..domain.com").is_none());
        assert!(extract_domain("alice@-bad.com").is_none());
        assert!(extract_domain("alice@bad-.com").is_none());
        assert!(extract_domain("alice@localhost").is_none());
        assert!(extract_domain("@example.com").is_none());
    }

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

    #[test]
    fn fastmail_custom_domain_srv_and_mx_resolve_correctly() {
        let imaps = parse_srv_records(&[DohAnswer {
            rr_type: 33,
            data: "0 1 993 imap.fastmail.com.".into(),
        }]);
        let submissions = parse_srv_records(&[DohAnswer {
            rr_type: 33,
            data: "0 1 465 smtp.fastmail.com.".into(),
        }]);
        // Fastmail publishes RFC 6186 null target "." for plaintext/STARTTLS _submission._tcp
        let submission = parse_srv_records(&[DohAnswer {
            rr_type: 33,
            data: "0 0 0 .".into(),
        }]);
        assert!(submission.is_empty());

        let jmap = parse_srv_records(&[DohAnswer {
            rr_type: 33,
            data: "0 1 443 api.fastmail.com.".into(),
        }]);
        let mx = parse_mx_records(&[
            DohAnswer {
                rr_type: 15,
                data: "20 us2-smtp.messagingengine.com.".into(),
            },
            DohAnswer {
                rr_type: 15,
                data: "10 us1-smtp.messagingengine.com.".into(),
            },
        ]);
        assert_eq!(mx[0], "us1-smtp.messagingengine.com");

        let settings = assemble_dns_provider_settings(
            "chucrutes.com",
            "user@chucrutes.com",
            &imaps,
            &[],
            &submissions,
            &submission,
            &jmap,
            &mx,
        )
        .unwrap();

        assert_eq!(settings.incoming_protocol, IncomingProtocol::Imap);
        assert_eq!(settings.incoming_host, "imap.fastmail.com");
        assert_eq!(settings.incoming_port, 993);
        assert_eq!(settings.incoming_tls, TlsMode::ImplicitTls);
        assert_eq!(settings.smtp_host, "smtp.fastmail.com");
        assert_eq!(settings.smtp_port, 465);
        assert_eq!(settings.smtp_tls, TlsMode::ImplicitTls);
        assert_eq!(
            settings.jmap_url.as_deref(),
            Some("https://api.fastmail.com/jmap/session")
        );

        // Even with MX records alone (no SRV records), Fastmail custom domains resolve cleanly.
        let mx_only = assemble_dns_provider_settings(
            "tenebraemiles.com",
            "user@tenebraemiles.com",
            &[],
            &[],
            &[],
            &[],
            &[],
            &mx,
        )
        .unwrap();
        assert_eq!(mx_only.incoming_host, "imap.fastmail.com");
        assert_eq!(mx_only.smtp_host, "smtp.fastmail.com");
        assert_eq!(
            mx_only.jmap_url.as_deref(),
            Some("https://api.fastmail.com/jmap/session")
        );
    }

    #[test]
    fn google_and_microsoft_custom_domain_mx_resolve_correctly() {
        let g_mx = parse_mx_records(&[DohAnswer {
            rr_type: 15,
            data: "1 smtp.google.com.".into(),
        }]);
        let g = detect_provider_from_mx(&g_mx, "ceo@acme.org").unwrap();
        assert_eq!(g.incoming_host, "imap.gmail.com");
        assert_eq!(g.oauth_provider_id.as_deref(), Some("google"));

        let ms_mx = parse_mx_records(&[DohAnswer {
            rr_type: 15,
            data: "0 acme-org.mail.protection.outlook.com.".into(),
        }]);
        let ms = detect_provider_from_mx(&ms_mx, "ceo@acme.org").unwrap();
        assert_eq!(ms.incoming_host, "outlook.office365.com");
        assert_eq!(ms.smtp_port, 587);
        assert_eq!(ms.oauth_provider_id.as_deref(), Some("microsoft"));
    }

    #[tokio::test]
    #[ignore = "requires live DNS-over-HTTPS network access"]
    async fn live_fastmail_custom_domains_autodiscover() {
        for domain in ["chucrutes.com", "mailtheforce.net", "tenebraemiles.com"] {
            let email = format!("test@{domain}");
            let settings = autodiscover(&email).await.unwrap();
            assert_eq!(settings.incoming_host, "imap.fastmail.com", "{domain}");
            assert_eq!(settings.incoming_port, 993, "{domain}");
            assert_eq!(settings.smtp_host, "smtp.fastmail.com", "{domain}");
            assert_eq!(settings.smtp_port, 465, "{domain}");
            assert_eq!(
                settings.jmap_url.as_deref(),
                Some("https://api.fastmail.com/jmap/session"),
                "{domain}"
            );
            assert_eq!(
                discover_jmap_session_url(&email).await.as_deref(),
                Some("https://api.fastmail.com/jmap/session"),
                "{domain}"
            );
        }
    }
}
