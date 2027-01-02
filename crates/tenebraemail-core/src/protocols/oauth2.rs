use crate::error::{MailError, Result};
use crate::models::{OAuthProviderDescriptor, OAuthTokenBundle, TlsMode};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use rand::rngs::OsRng;
use rand::RngCore;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::time::timeout;
use url::Url;

static OAUTH_CLIENT_STRICT: OnceLock<Client> = OnceLock::new();
static OAUTH_CLIENT_INSECURE: OnceLock<Client> = OnceLock::new();

fn oauth_http_client(strict_tls: bool) -> Result<&'static Client> {
    let slot = if strict_tls {
        &OAUTH_CLIENT_STRICT
    } else {
        &OAUTH_CLIENT_INSECURE
    };
    if let Some(c) = slot.get() {
        return Ok(c);
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(25))
        .danger_accept_invalid_certs(!strict_tls)
        .user_agent("TenebraeMail/0.4")
        .build()
        .map_err(|e| MailError::OAuth2(format!("HTTP client error: {e}")))?;
    Ok(slot.get_or_init(|| client))
}

/// Built-in public Desktop OAuth 2.0 Client ID for Google / Gmail.
/// Can be overridden at build time (`TENEBRAE_GOOGLE_CLIENT_ID`), runtime env var, or in UI.
pub const DEFAULT_GOOGLE_CLIENT_ID: &str =
    "439674537537-9gq3f4udiqoh4en8gepbvc9020sqi6ec.apps.googleusercontent.com";

/// Built-in public Desktop OAuth 2.0 Client ID for Microsoft / Outlook / Office 365.
/// Can be overridden at build time (`TENEBRAE_MICROSOFT_CLIENT_ID`), runtime env var, or in UI.
pub const DEFAULT_MICROSOFT_CLIENT_ID: &str = "9793eb8f-590f-4ce3-912b-7cdcc3fce8bb";

/// Built-in public Desktop OAuth 2.0 Client ID for Yahoo Mail.
/// Can be overridden at build time (`TENEBRAE_YAHOO_CLIENT_ID`), runtime env var, or in UI.
pub const DEFAULT_YAHOO_CLIENT_ID: &str =
    "dj0yJmk9bFlsUmVjYkNoTTlOJmQ9WVdrOWQzSlBhVmxTTUVFbWNHbzlNQT09JnM9Y29uc3VtZXJzZWNyZXQmc3Y9MCZ4PTUz";

/// Built-in OAuth 2.0 + PKCE descriptors for the most common email services.
pub fn known_oauth_providers() -> Vec<OAuthProviderDescriptor> {
    vec![
        OAuthProviderDescriptor {
            id: "google".into(),
            name: "Google / Gmail".into(),
            domains: vec!["gmail.com".into(), "googlemail.com".into()],
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            scopes: vec!["https://mail.google.com/".into()],
            default_imap_host: "imap.gmail.com".into(),
            default_imap_port: 993,
            default_imap_tls: TlsMode::ImplicitTls,
            default_smtp_host: "smtp.gmail.com".into(),
            default_smtp_port: 465,
            default_smtp_tls: TlsMode::ImplicitTls,
            has_env_client_id: default_client_id("google").is_some(),
            setup_hint: "Built-in TenebraeMail Google Desktop Client ID is ready. Click 'Sign in with Browser' (if Google asks for a client secret on token exchange, enter it under Advanced OAuth2 Credentials or set TENEBRAE_GOOGLE_CLIENT_SECRET).".into(),
        },
        OAuthProviderDescriptor {
            id: "microsoft".into(),
            name: "Microsoft / Outlook / Office 365".into(),
            domains: vec![
                "outlook.com".into(),
                "hotmail.com".into(),
                "live.com".into(),
                "msn.com".into(),
                "office365.com".into(),
            ],
            auth_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize".into(),
            token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token".into(),
            scopes: vec![
                "offline_access".into(),
                "https://outlook.office.com/IMAP.AccessAsUser.All".into(),
                "https://outlook.office.com/POP.AccessAsUser.All".into(),
                "https://outlook.office.com/SMTP.Send".into(),
            ],
            default_imap_host: "outlook.office365.com".into(),
            default_imap_port: 993,
            default_imap_tls: TlsMode::ImplicitTls,
            default_smtp_host: "smtp.office365.com".into(),
            default_smtp_port: 587,
            default_smtp_tls: TlsMode::StartTls,
            has_env_client_id: default_client_id("microsoft").is_some(),
            setup_hint: "Built-in TenebraeMail Microsoft Public Client ID is ready. Click 'Sign in with Browser' to authorize Outlook, Hotmail, Live, or Office 365.".into(),
        },
        OAuthProviderDescriptor {
            id: "yahoo".into(),
            name: "Yahoo Mail".into(),
            domains: vec!["yahoo.com".into(), "ymail.com".into()],
            auth_url: "https://api.login.yahoo.com/oauth2/request_auth".into(),
            token_url: "https://api.login.yahoo.com/oauth2/get_token".into(),
            scopes: vec!["mail-w".into(), "openid".into(), "email".into()],
            default_imap_host: "imap.mail.yahoo.com".into(),
            default_imap_port: 993,
            default_imap_tls: TlsMode::ImplicitTls,
            default_smtp_host: "smtp.mail.yahoo.com".into(),
            default_smtp_port: 465,
            default_smtp_tls: TlsMode::ImplicitTls,
            has_env_client_id: default_client_id("yahoo").is_some(),
            setup_hint: "Built-in TenebraeMail Yahoo OAuth2 Client ID is ready. Click 'Sign in with Browser' (if Yahoo requires your app Client Secret on token exchange, enter it under Advanced OAuth2 Credentials or set TENEBRAE_YAHOO_CLIENT_SECRET).".into(),
        },
        OAuthProviderDescriptor {
            id: "zoho".into(),
            name: "Zoho Mail".into(),
            domains: vec!["zoho.com".into(), "zohomail.com".into()],
            auth_url: "https://accounts.zoho.com/oauth/v2/auth".into(),
            token_url: "https://accounts.zoho.com/oauth/v2/token".into(),
            scopes: vec![
                "ZohoMail.messages.ALL".into(),
                "ZohoMail.folders.ALL".into(),
                "ZohoMail.accounts.READ".into(),
            ],
            default_imap_host: "imappro.zoho.com".into(),
            default_imap_port: 993,
            default_imap_tls: TlsMode::ImplicitTls,
            default_smtp_host: "smtppro.zoho.com".into(),
            default_smtp_port: 465,
            default_smtp_tls: TlsMode::ImplicitTls,
            has_env_client_id: default_client_id("zoho").is_some(),
            setup_hint: "Register a Native App client in Zoho API Console (or set TENEBRAE_ZOHO_CLIENT_ID).".into(),
        },
        OAuthProviderDescriptor {
            id: "aol".into(),
            name: "AOL Mail".into(),
            domains: vec!["aol.com".into()],
            auth_url: "https://api.login.aol.com/oauth2/request_auth".into(),
            token_url: "https://api.login.aol.com/oauth2/get_token".into(),
            scopes: vec!["mail-w".into(), "openid".into(), "email".into()],
            default_imap_host: "imap.aol.com".into(),
            default_imap_port: 993,
            default_imap_tls: TlsMode::ImplicitTls,
            default_smtp_host: "smtp.aol.com".into(),
            default_smtp_port: 465,
            default_smtp_tls: TlsMode::ImplicitTls,
            has_env_client_id: default_client_id("aol").is_some(),
            setup_hint: "Use an AOL/Yahoo OAuth2 Client ID (or set TENEBRAE_AOL_CLIENT_ID).".into(),
        },
    ]
}

/// Finds a built-in OAuth2 provider by ID (`"google"`, `"microsoft"`, `"yahoo"`, `"zoho"`, `"aol"`).
pub fn find_provider(provider_id: &str) -> Option<OAuthProviderDescriptor> {
    known_oauth_providers()
        .into_iter()
        .find(|p| p.id.eq_ignore_ascii_case(provider_id.trim()))
}

/// Detects an OAuth2 provider for a given email domain.
pub fn detect_provider_for_email(email: &str) -> Option<OAuthProviderDescriptor> {
    let domain = email.split('@').nth(1)?.trim().to_ascii_lowercase();
    known_oauth_providers()
        .into_iter()
        .find(|p| p.domains.iter().any(|d| d == &domain))
}

pub fn env_client_id(provider_id: &str) -> Option<String> {
    let key = format!("TENEBRAE_{}_CLIENT_ID", provider_id.to_ascii_uppercase());
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn env_client_secret(provider_id: &str) -> Option<String> {
    let key = format!(
        "TENEBRAE_{}_CLIENT_SECRET",
        provider_id.to_ascii_uppercase()
    );
    std::env::var(key)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Resolves the default Client ID for a provider (runtime env -> compile-time env -> built-in default).
pub fn default_client_id(provider_id: &str) -> Option<String> {
    if let Some(v) = env_client_id(provider_id) {
        return Some(v);
    }
    let compile_time = match provider_id.to_ascii_lowercase().as_str() {
        "google" => option_env!("TENEBRAE_GOOGLE_CLIENT_ID").or(Some(DEFAULT_GOOGLE_CLIENT_ID)),
        "microsoft" => {
            option_env!("TENEBRAE_MICROSOFT_CLIENT_ID").or(Some(DEFAULT_MICROSOFT_CLIENT_ID))
        }
        "yahoo" => option_env!("TENEBRAE_YAHOO_CLIENT_ID").or(Some(DEFAULT_YAHOO_CLIENT_ID)),
        "zoho" => option_env!("TENEBRAE_ZOHO_CLIENT_ID"),
        "aol" => option_env!("TENEBRAE_AOL_CLIENT_ID"),
        _ => None,
    };
    compile_time
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Resolves the default Client Secret for a provider
/// (runtime env -> OS Keyring -> compile-time env).
pub fn default_client_secret(provider_id: &str) -> Option<String> {
    if let Some(v) = env_client_secret(provider_id) {
        return Some(v);
    }
    if let Some(v) = keyring_client_secret(provider_id) {
        return Some(v);
    }
    let compile_time = match provider_id.to_ascii_lowercase().as_str() {
        "google" => option_env!("TENEBRAE_GOOGLE_CLIENT_SECRET"),
        "microsoft" => option_env!("TENEBRAE_MICROSOFT_CLIENT_SECRET"),
        "yahoo" => option_env!("TENEBRAE_YAHOO_CLIENT_SECRET"),
        "zoho" => option_env!("TENEBRAE_ZOHO_CLIENT_SECRET"),
        "aol" => option_env!("TENEBRAE_AOL_CLIENT_SECRET"),
        _ => None,
    };
    compile_time
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn keyring_client_secret(provider_id: &str) -> Option<String> {
    let key = format!("oauth-client-secret:{}", provider_id.to_ascii_lowercase());
    let entry = keyring::Entry::new(crate::config::APP_NAME, &key).ok()?;
    entry
        .get_password()
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn save_keyring_client_secret(provider_id: &str, secret: &str) -> Result<()> {
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let key = format!("oauth-client-secret:{}", provider_id.to_ascii_lowercase());
    let entry = keyring::Entry::new(crate::config::APP_NAME, &key)
        .map_err(|e| MailError::Keyring(e.to_string()))?;
    entry
        .set_password(trimmed)
        .map_err(|e| MailError::Keyring(e.to_string()))
}

/// Parameters required to initiate an RFC 8252 + PKCE browser OAuth2 authorization flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAuthRequest {
    pub provider_id: String,
    pub email_hint: Option<String>,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub custom_auth_url: Option<String>,
    pub custom_token_url: Option<String>,
    pub custom_scopes: Option<String>,
}

/// Active loopback authorization session awaiting browser callback on `127.0.0.1:<port>`.
pub struct PendingWebAuth {
    pub authorize_url: String,
    pub redirect_uri: String,
    listener: TcpListener,
    ipv6_listener: Option<TcpListener>,
    state: String,
    code_verifier: String,
    provider_id: String,
    token_url: String,
    client_id: String,
    client_secret: Option<String>,
    email_hint: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TokenEndpointResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
}

/// Generates PKCE `code_verifier` (RFC 7636) and `S256` `code_challenge`.
pub fn generate_pkce_pair() -> (String, String) {
    let mut verifier_bytes = [0u8; 48];
    OsRng.fill_bytes(&mut verifier_bytes);
    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);

    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

fn generate_state_nonce() -> String {
    let mut bytes = [0u8; 24];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Starts a local loopback HTTP listener (`127.0.0.1:0`) and constructs the provider's
/// RFC 8252 OAuth 2.0 + PKCE (`S256`) authorization URL.
pub async fn start_web_authorization(req: WebAuthRequest) -> Result<PendingWebAuth> {
    let provider_id = req.provider_id.trim().to_ascii_lowercase();
    let known = find_provider(&provider_id);

    let explicit_client_id = {
        let trimmed = req.client_id.trim();
        if trimmed.is_empty() {
            None
        } else if provider_id == "google"
            && (trimmed.contains('@') || !trimmed.ends_with(".apps.googleusercontent.com"))
        {
            tracing::warn!(
                "Ignoring invalid Google OAuth2 Client ID override ('{trimmed}'); falling back to default Client ID"
            );
            None
        } else {
            Some(trimmed.to_string())
        }
    };

    let client_id = if let Some(id) = explicit_client_id {
        id
    } else if let Some(def_id) = default_client_id(&provider_id) {
        def_id
    } else {
        return Err(MailError::OAuth2(format!(
            "OAuth2 Client ID is required for '{}'. Enter your app Client ID or set TENEBRAE_{}_CLIENT_ID.",
            provider_id,
            provider_id.to_ascii_uppercase()
        )));
    };

    let explicit_secret = req
        .client_secret
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref sec) = explicit_secret {
        let _ = save_keyring_client_secret(&provider_id, sec);
    }
    let client_secret = explicit_secret.or_else(|| default_client_secret(&provider_id));

    let auth_url_str = req
        .custom_auth_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| known.as_ref().map(|k| k.auth_url.clone()))
        .ok_or_else(|| MailError::OAuth2("Authorization URL is required".into()))?;

    let token_url = req
        .custom_token_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| known.as_ref().map(|k| k.token_url.clone()))
        .ok_or_else(|| MailError::OAuth2("Token endpoint URL is required".into()))?;

    let scope_str = req
        .custom_scopes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| known.as_ref().map(|k| k.scopes.join(" ")))
        .unwrap_or_else(|| "openid email".to_string());

    // Enforce HTTPS for authorization & token endpoints (except localhost in unit tests).
    validate_oauth_endpoint(&auth_url_str)?;
    validate_oauth_endpoint(&token_url)?;

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| MailError::OAuth2(format!("Failed to bind local OAuth callback port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| MailError::OAuth2(e.to_string()))?
        .port();
    // For `http://localhost:{port}` (Microsoft), also bind `[::1]:{port}` when available so
    // browsers that prefer IPv6 loopback connect immediately without waiting for fallback.
    let ipv6_listener = if provider_id == "microsoft" {
        TcpListener::bind((std::net::Ipv6Addr::LOCALHOST, port))
            .await
            .ok()
    } else {
        None
    };
    // Microsoft Entra ID public-client apps register `http://localhost` (dynamic port, root path).
    let redirect_uri = if provider_id == "microsoft" {
        format!("http://localhost:{port}")
    } else {
        format!("http://127.0.0.1:{port}/callback")
    };

    let (code_verifier, code_challenge) = generate_pkce_pair();
    let state = generate_state_nonce();

    let mut url = Url::parse(&auth_url_str)
        .map_err(|e| MailError::OAuth2(format!("Invalid authorization URL: {e}")))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("client_id", &client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("response_type", "code");
        qp.append_pair("scope", &scope_str);
        qp.append_pair("state", &state);
        qp.append_pair("code_challenge", &code_challenge);
        qp.append_pair("code_challenge_method", "S256");

        // Provider-specific offline refresh token parameters.
        if provider_id == "google" || provider_id == "zoho" {
            qp.append_pair("access_type", "offline");
            qp.append_pair("prompt", "consent");
        } else if provider_id == "microsoft" {
            qp.append_pair("response_mode", "query");
        }

        if let Some(ref email) = req.email_hint {
            let trimmed = email.trim();
            if !trimmed.is_empty() {
                qp.append_pair("login_hint", trimmed);
            }
        }
    }

    Ok(PendingWebAuth {
        authorize_url: url.to_string(),
        redirect_uri,
        listener,
        ipv6_listener,
        state,
        code_verifier,
        provider_id,
        token_url,
        client_id,
        client_secret,
        email_hint: req.email_hint,
    })
}

impl PendingWebAuth {
    /// Waits for the browser redirect on `127.0.0.1:<port>/callback`, validates CSRF `state`,
    /// responds to the browser with a friendly confirmation page, and exchanges the code
    /// for an `OAuthTokenBundle` over HTTPS.
    pub async fn wait_and_exchange(
        self,
        strict_tls: bool,
        wait_timeout: Duration,
    ) -> Result<OAuthTokenBundle> {
        let code = self.wait_for_callback_code(wait_timeout).await?;

        let client = oauth_http_client(strict_tls)?;

        let mut form: Vec<(&str, String)> = vec![
            ("grant_type", "authorization_code".to_string()),
            ("code", code),
            ("redirect_uri", self.redirect_uri),
            ("client_id", self.client_id.clone()),
            ("code_verifier", self.code_verifier),
        ];
        if let Some(ref secret) = self.client_secret {
            form.push(("client_secret", secret.clone()));
        }

        let resp = client
            .post(&self.token_url)
            .form(&form)
            .send()
            .await
            .map_err(|e| MailError::OAuth2(format!("Token exchange request failed: {e}")))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            return Err(MailError::OAuth2(format!(
                "Token endpoint returned HTTP {status}: {err_body}"
            )));
        }

        let token_resp: TokenEndpointResponse = resp
            .json()
            .await
            .map_err(|e| MailError::OAuth2(format!("Invalid token response JSON: {e}")))?;

        // Verify Google actually granted Gmail IMAP/SMTP scope (Google's granular consent
        // screen allows users to leave the Gmail checkbox unticked, which causes IMAP auth to fail).
        if self.provider_id == "google" {
            let granted = token_resp.scope.as_deref().unwrap_or("");
            if !granted.contains("https://mail.google.com/") {
                return Err(MailError::OAuth2(
                    "Google did not grant Gmail mail access ('https://mail.google.com/'). \
                     Ensure the Gmail API is enabled in Google Cloud Console and tick the \
                     Gmail access checkbox on Google's consent screen, then sign in again."
                        .to_string(),
                ));
            }
        }

        let expires_at_ts = token_resp
            .expires_in
            .map(|secs| Utc::now().timestamp() + secs);

        Ok(OAuthTokenBundle {
            provider_id: self.provider_id,
            access_token: token_resp.access_token,
            refresh_token: token_resp.refresh_token,
            expires_at_ts,
            token_url: self.token_url,
            client_id: self.client_id,
            client_secret: self.client_secret,
            scope: token_resp.scope,
            email_hint: self.email_hint,
        })
    }

    async fn wait_for_callback_code(&self, wait_timeout: Duration) -> Result<String> {
        const MAX_HTTP_HEADER_BYTES: usize = 16 * 1024;
        const MAX_HTTP_HEADER_LINES: usize = 64;
        let deadline = Instant::now() + wait_timeout;
        let expected_path = if self.provider_id == "microsoft" {
            "/"
        } else {
            "/callback"
        };

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(MailError::OAuth2(
                    "Timed out waiting for web sign-in callback from browser".to_string(),
                ));
            }

            let mut socket = timeout(remaining, async {
                if let Some(ref v6) = self.ipv6_listener {
                    tokio::select! {
                        r = self.listener.accept() => r.map(|(s, _)| s),
                        r = v6.accept() => r.map(|(s, _)| s),
                    }
                } else {
                    self.listener.accept().await.map(|(s, _)| s)
                }
            })
            .await
            .map_err(|_| {
                MailError::OAuth2(
                    "Timed out waiting for web sign-in callback from browser".to_string(),
                )
            })??;

            let io_budget = Duration::from_secs(5).min(remaining);
            let mut reader = BufReader::new(&mut socket);
            let mut request_line = String::new();
            let read_res = timeout(io_budget, reader.read_line(&mut request_line)).await;
            let Ok(Ok(n)) = read_res else {
                continue;
            };
            if n == 0 || request_line.len() > MAX_HTTP_HEADER_BYTES {
                continue;
            }

            // Drain HTTP headers until blank line with strict byte and line bounds.
            let mut header_bytes = request_line.len();
            let mut header_line = String::new();
            let mut header_ok = true;
            for _ in 0..MAX_HTTP_HEADER_LINES {
                header_line.clear();
                match timeout(io_budget, reader.read_line(&mut header_line)).await {
                    Ok(Ok(0)) => break,
                    Ok(Ok(len)) => {
                        header_bytes = header_bytes.saturating_add(len);
                        if header_bytes > MAX_HTTP_HEADER_BYTES {
                            header_ok = false;
                            break;
                        }
                        if header_line == "\r\n" || header_line == "\n" {
                            break;
                        }
                    }
                    _ => {
                        header_ok = false;
                        break;
                    }
                }
            }
            if !header_ok {
                continue;
            }

            let Some(target) = request_line.split_whitespace().nth(1) else {
                continue;
            };
            let Ok(full_url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
                continue;
            };

            // Ignore incidental browser requests such as `/favicon.ico` and keep waiting.
            if full_url.path() != expected_path {
                let not_found =
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = socket.write_all(not_found.as_bytes()).await;
                let _ = socket.flush().await;
                continue;
            }

            let params: HashMap<String, String> = full_url
                .query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();

            if let Some(err) = params.get("error") {
                let desc = params
                    .get("error_description")
                    .cloned()
                    .unwrap_or_else(|| err.clone());
                let _ = write_callback_html(
                    &mut socket,
                    false,
                    &format!("Authorization denied: {desc}"),
                )
                .await;
                return Err(MailError::OAuth2(format!(
                    "Provider returned OAuth error '{err}': {desc}"
                )));
            }

            let returned_state = params.get("state").map(String::as_str).unwrap_or("");
            if returned_state != self.state {
                let _ = write_callback_html(
                    &mut socket,
                    false,
                    "Security check failed: OAuth state mismatch.",
                )
                .await;
                return Err(MailError::OAuth2(
                    "OAuth2 CSRF state parameter mismatch".to_string(),
                ));
            }

            let Some(code) = params.get("code").filter(|c| !c.is_empty()).cloned() else {
                let _ = write_callback_html(
                    &mut socket,
                    false,
                    "Missing authorization code in callback.",
                )
                .await;
                return Err(MailError::OAuth2(
                    "Missing authorization code in callback".to_string(),
                ));
            };

            let _ = write_callback_html(
                &mut socket,
                true,
                "Sign-in complete! You can safely close this tab and return to TenebraeMail.",
            )
            .await;
            return Ok(code);
        }
    }
}

/// Refreshes an expired `OAuthTokenBundle` using its stored `refresh_token`.
pub async fn refresh_access_token(
    bundle: &OAuthTokenBundle,
    strict_tls: bool,
) -> Result<OAuthTokenBundle> {
    let refresh_token = bundle.refresh_token.as_deref().ok_or_else(|| {
        MailError::OAuth2(
            "Access token expired and no refresh token is available; please sign in again via Web Auth."
                .to_string(),
        )
    })?;

    validate_oauth_endpoint(&bundle.token_url)?;

    let client = oauth_http_client(strict_tls)?;

    let mut form: Vec<(&str, String)> = vec![
        ("grant_type", "refresh_token".to_string()),
        ("refresh_token", refresh_token.to_string()),
        ("client_id", bundle.client_id.clone()),
    ];
    if let Some(ref secret) = bundle.client_secret {
        form.push(("client_secret", secret.clone()));
    }

    let resp = client
        .post(&bundle.token_url)
        .form(&form)
        .send()
        .await
        .map_err(|e| MailError::OAuth2(format!("OAuth2 token refresh failed: {e}")))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(MailError::OAuth2(format!(
            "OAuth2 refresh returned HTTP {status}: {body}"
        )));
    }

    let refreshed: TokenEndpointResponse = resp
        .json()
        .await
        .map_err(|e| MailError::OAuth2(format!("Invalid refresh JSON: {e}")))?;

    let mut updated = bundle.clone();
    updated.access_token = refreshed.access_token;
    if let Some(rt) = refreshed.refresh_token {
        updated.refresh_token = Some(rt);
    }
    updated.expires_at_ts = refreshed
        .expires_in
        .map(|secs| Utc::now().timestamp() + secs);
    if let Some(sc) = refreshed.scope {
        updated.scope = Some(sc);
    }
    Ok(updated)
}

/// Attempts to open a validated external URL (`https://`, `http://`, or `mailto:`) in the
/// user's default system handler (Linux, macOS & Windows).
pub fn open_in_system_browser(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.len() > 8192
        || trimmed.chars().any(|c| c.is_control() || matches!(c, '\r' | '\n' | '\0'))
    {
        return Err(MailError::Validation("Invalid external URL".into()));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|e| MailError::Validation(format!("Invalid external URL: {e}")))?;
    match parsed.scheme() {
        "https" | "http" | "mailto" => {}
        other => {
            return Err(MailError::Validation(format!(
                "Blocked external URL with disallowed scheme '{other}'"
            )));
        }
    }
    let safe_url = parsed.as_str();
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", safe_url])
            .spawn()
            .map_err(|e| MailError::OAuth2(format!("Failed to launch Windows browser: {e}")))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(safe_url)
            .spawn()
            .map_err(|e| MailError::OAuth2(format!("Failed to launch browser: {e}")))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(safe_url)
            .spawn()
            .map_err(|e| MailError::OAuth2(format!("Failed to launch xdg-open: {e}")))?;
        return Ok(());
    }
}

fn validate_oauth_endpoint(raw: &str) -> Result<()> {
    let url = Url::parse(raw)
        .map_err(|e| MailError::OAuth2(format!("Invalid OAuth2 endpoint URL '{raw}': {e}")))?;
    let is_loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost"));
    if url.scheme() != "https" && !is_loopback {
        return Err(MailError::OAuth2(format!(
            "OAuth2 endpoint must use HTTPS: {raw}"
        )));
    }
    Ok(())
}

async fn write_callback_html(
    socket: &mut tokio::net::TcpStream,
    success: bool,
    message: &str,
) -> std::io::Result<()> {
    let title = if success {
        "TenebraeMail — Signed In"
    } else {
        "TenebraeMail — Sign-In Error"
    };
    let color = if success { "#27ae60" } else { "#da4453" };
    let safe_msg = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
         <style>body{{font-family:system-ui,-apple-system,sans-serif;background:#14131a;color:#eceaf6;\
         display:flex;align-items:center;justify-content:center;height:100vh;margin:0;}}\
         .card{{background:#1b1924;border:1px solid #2d2a3d;border-radius:12px;padding:32px 40px;\
         max-width:460px;text-align:center;box-shadow:0 12px 32px rgba(0,0,0,.45);}}\
         h1{{color:{color};font-size:20px;margin:0 0 12px 0;}}p{{line-height:1.5;opacity:.9;}}</style>\
         </head><body><div class=\"card\"><h1>{title}</h1><p>{safe_msg}</p></div></body></html>"
    );
    let status = if success { "200 OK" } else { "400 Bad Request" };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(response.as_bytes()).await?;
    socket.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_is_s256_base64url() {
        let (verifier, challenge) = generate_pkce_pair();
        assert!(verifier.len() >= 43);
        let expected = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        assert_eq!(challenge, expected);
    }

    #[test]
    fn detects_common_webmail_providers() {
        assert_eq!(detect_provider_for_email("alice@gmail.com").unwrap().id, "google");
        assert_eq!(detect_provider_for_email("bob@outlook.com").unwrap().id, "microsoft");
        assert_eq!(detect_provider_for_email("carol@yahoo.com").unwrap().id, "yahoo");
        assert_eq!(detect_provider_for_email("dave@zoho.com").unwrap().id, "zoho");
        assert_eq!(detect_provider_for_email("eve@aol.com").unwrap().id, "aol");
    }

    #[tokio::test]
    async fn loopback_pkce_callback_roundtrip_and_state_validation() {
        let req = WebAuthRequest {
            provider_id: "google".into(),
            email_hint: Some("alice@gmail.com".into()),
            client_id: "test-client-id".into(),
            client_secret: None,
            custom_auth_url: None,
            custom_token_url: None,
            custom_scopes: None,
        };
        let pending = start_web_authorization(req).await.unwrap();
        assert!(pending.authorize_url.contains("code_challenge_method=S256"));
        assert!(pending.authorize_url.contains("login_hint=alice%40gmail.com"));

        // Extract state and simulate browser redirect to loopback callback.
        let parsed = Url::parse(&pending.authorize_url).unwrap();
        let state = parsed
            .query_pairs()
            .find(|(k, _)| k == "state")
            .unwrap()
            .1
            .into_owned();
        let cb_url = format!("{}?code=AUTH_CODE_XYZ&state={state}", pending.redirect_uri);

        let browser_sim = tokio::spawn(async move {
            let client = reqwest::Client::new();
            let resp = client.get(&cb_url).send().await.unwrap();
            assert!(resp.status().is_success());
        });

        let code = pending
            .wait_for_callback_code(Duration::from_secs(5))
            .await
            .unwrap();
        browser_sim.await.unwrap();
        assert_eq!(code, "AUTH_CODE_XYZ");
    }
}
