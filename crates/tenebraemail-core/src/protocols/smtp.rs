use crate::composer::BuiltOutgoingEmail;
use crate::config::AccountConfig;
use crate::error::{MailError, Result};
use crate::models::{AuthMethod, TlsMode};
use lettre::address::Envelope;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use std::time::Duration;

fn build_smtp_transport(
    account: &AccountConfig,
    secret: &str,
    strict_tls: bool,
) -> Result<AsyncSmtpTransport<Tokio1Executor>> {
    let mut tls_builder = TlsParameters::builder(account.smtp_host.clone());
    if !strict_tls {
        tls_builder = tls_builder.dangerous_accept_invalid_certs(true);
    }
    let tls_params = tls_builder
        .build_rustls()
        .map_err(|e| MailError::Tls(format!("SMTP TLS config error: {e}")))?;

    let tls = match account.smtp_tls {
        TlsMode::ImplicitTls => Tls::Wrapper(tls_params),
        TlsMode::StartTls => Tls::Required(tls_params),
    };

    let creds = Credentials::new(account.username.clone(), secret.to_string());
    let mechanisms = match account.auth_method {
        AuthMethod::Password => vec![Mechanism::Plain, Mechanism::Login],
        AuthMethod::OAuth2 => vec![Mechanism::Xoauth2],
    };

    let transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&account.smtp_host)
        .port(account.smtp_port)
        .tls(tls)
        .credentials(creds)
        .authentication(mechanisms)
        .timeout(Some(Duration::from_secs(30)))
        .build();

    Ok(transport)
}

/// Tests SMTP server connectivity and TLS authentication.
pub async fn test_connection(
    account: &AccountConfig,
    secret: &str,
    strict_tls: bool,
) -> Result<String> {
    let transport = build_smtp_transport(account, secret, strict_tls)?;
    let ok = transport
        .test_connection()
        .await
        .map_err(|e| MailError::Smtp(format!("SMTP connection test failed: {e}")))?;
    if ok {
        Ok(format!(
            "SMTP connected to {}:{} over TLS",
            account.smtp_host, account.smtp_port
        ))
    } else {
        Err(MailError::Smtp("SMTP server returned negative test response".into()))
    }
}

/// Sends a fully built RFC 5322 email via SMTP over TLS (implicit or STARTTLS).
pub async fn send_email(
    account: &AccountConfig,
    secret: &str,
    built: &BuiltOutgoingEmail,
    strict_tls: bool,
) -> Result<()> {
    let from_addr: Address = built
        .from
        .address
        .parse()
        .map_err(|e| MailError::Validation(format!("Invalid sender address: {e}")))?;
    let to_addrs: Vec<Address> = built
        .recipients
        .iter()
        .map(|r| {
            r.address
                .parse::<Address>()
                .map_err(|e| MailError::Validation(format!("Invalid recipient '{}': {e}", r.address)))
        })
        .collect::<Result<Vec<_>>>()?;

    let envelope = Envelope::new(Some(from_addr), to_addrs)
        .map_err(|e| MailError::Smtp(format!("Failed to build SMTP envelope: {e}")))?;

    let transport = build_smtp_transport(account, secret, strict_tls)?;
    transport
        .send_raw(&envelope, &built.raw_rfc5322)
        .await
        .map_err(|e| MailError::Smtp(format!("SMTP send failed: {e}")))?;
    Ok(())
}
