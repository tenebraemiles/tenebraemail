use crate::error::{MailError, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
pub const IO_TIMEOUT: Duration = Duration::from_secs(30);

/// Builds a hardened rustls `ClientConfig` (TLS 1.2 & TLS 1.3 via `ring`).
/// Loads native OS root certificates first and supplements with Mozilla WebPKI roots.
/// When `strict_tls` is `true` (default), enforces full certificate chain & hostname verification.
#[allow(deprecated)]
pub fn build_tls_config(strict_tls: bool) -> Result<Arc<ClientConfig>> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let _ = rustls::crypto::ring::default_provider().install_default();

    let mut root_store = RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    for cert in native.certs {
        let _ = root_store.add(cert);
    }
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    if strict_tls {
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| MailError::Tls(format!("TLS protocol version error: {e}")))?
            .with_root_certificates(root_store)
            .with_no_client_auth();
        Ok(Arc::new(cfg))
    } else {
        let cfg = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| MailError::Tls(format!("TLS protocol version error: {e}")))?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(InsecureSelfSignedVerifier))
            .with_no_client_auth();
        Ok(Arc::new(cfg))
    }
}

/// Connects a TCP stream with timeout.
pub async fn connect_tcp(host: &str, port: u16) -> Result<TcpStream> {
    let addr = format!("{host}:{port}");
    timeout(CONNECT_TIMEOUT, TcpStream::connect(&addr))
        .await
        .map_err(|_| MailError::Tls(format!("Connection to {addr} timed out")))?
        .map_err(|e| MailError::Tls(format!("TCP connect to {addr} failed: {e}")))
}

/// Upgrades an established `TcpStream` to TLS using rustls with SNI hostname verification.
pub async fn upgrade_to_tls(
    stream: TcpStream,
    host: &str,
    strict_tls: bool,
) -> Result<TlsStream<TcpStream>> {
    let cfg = build_tls_config(strict_tls)?;
    let connector = TlsConnector::from(cfg);
    let server_name = ServerName::try_from(host.to_string())
        .map_err(|_| MailError::Tls(format!("Invalid TLS server hostname: {host}")))?;

    timeout(CONNECT_TIMEOUT, connector.connect(server_name, stream))
        .await
        .map_err(|_| MailError::Tls(format!("TLS handshake with {host} timed out")))?
        .map_err(|e| MailError::Tls(format!("TLS handshake with {host} failed: {e}")))
}

/// Connects directly over implicit TLS.
pub async fn connect_implicit_tls(
    host: &str,
    port: u16,
    strict_tls: bool,
) -> Result<TlsStream<TcpStream>> {
    let tcp = connect_tcp(host, port).await?;
    upgrade_to_tls(tcp, host, strict_tls).await
}

/// Explicit opt-in verifier ONLY used when the user disables `strict_tls` (e.g. local self-signed
/// Proton Mail Bridge / dev server). Never used by default.
#[derive(Debug)]
struct InsecureSelfSignedVerifier;

impl ServerCertVerifier for InsecureSelfSignedVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::RSA_PKCS1_SHA256,
            SignatureScheme::RSA_PKCS1_SHA384,
            SignatureScheme::RSA_PKCS1_SHA512,
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ECDSA_NISTP384_SHA384,
            SignatureScheme::ECDSA_NISTP521_SHA512,
            SignatureScheme::RSA_PSS_SHA256,
            SignatureScheme::RSA_PSS_SHA384,
            SignatureScheme::RSA_PSS_SHA512,
            SignatureScheme::ED25519,
        ]
    }
}
