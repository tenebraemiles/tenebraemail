use crate::error::{MailError, Result};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, RootCertStore, SignatureScheme};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_rustls::TlsConnector;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
pub const IO_TIMEOUT: Duration = Duration::from_secs(30);

static STRICT_TLS_CONFIG: OnceLock<std::result::Result<Arc<ClientConfig>, String>> =
    OnceLock::new();
static INSECURE_TLS_CONFIG: OnceLock<std::result::Result<Arc<ClientConfig>, String>> =
    OnceLock::new();

/// Builds (and caches process-wide) a hardened rustls `ClientConfig` (TLS 1.2 & TLS 1.3 via `ring`).
/// Loads native OS root certificates once and supplements with Mozilla WebPKI roots.
/// When `strict_tls` is `true` (default), enforces full certificate chain & hostname verification.
#[allow(deprecated)]
pub fn build_tls_config(strict_tls: bool) -> Result<Arc<ClientConfig>> {
    let slot = if strict_tls {
        &STRICT_TLS_CONFIG
    } else {
        &INSECURE_TLS_CONFIG
    };

    let cached = slot.get_or_init(|| {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let _ = rustls::crypto::ring::default_provider().install_default();

        if strict_tls {
            let mut root_store = RootCertStore::empty();
            let native = rustls_native_certs::load_native_certs();
            for cert in native.certs {
                let _ = root_store.add(cert);
            }
            root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

            let cfg = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("TLS protocol version error: {e}"))?
                .with_root_certificates(root_store)
                .with_no_client_auth();
            Ok(Arc::new(cfg))
        } else {
            let algs = provider.signature_verification_algorithms;
            let cfg = ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("TLS protocol version error: {e}"))?
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(InsecureSelfSignedVerifier { algs }))
                .with_no_client_auth();
            Ok(Arc::new(cfg))
        }
    });

    cached.clone().map_err(MailError::Tls)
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
/// Proton Mail Bridge / dev server). Never used by default. Still cryptographically verifies
/// TLS 1.2 / 1.3 handshake signatures against the presented server certificate.
#[derive(Debug)]
struct InsecureSelfSignedVerifier {
    algs: rustls::crypto::WebPkiSupportedAlgorithms,
}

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
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algs.supported_schemes()
    }
}
