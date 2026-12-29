use thiserror::Error;

#[derive(Debug, Error)]
pub enum MailError {
    #[error("Configuration error: {0}")]
    Config(String),

    #[error("Cryptography error: {0}")]
    Crypto(String),

    #[error("Keyring / secret storage error: {0}")]
    Keyring(String),

    #[error("Vault is locked; master password is required")]
    VaultLocked,

    #[error("Invalid master password")]
    InvalidMasterPassword,

    #[error("Local encrypted cache error: {0}")]
    Cache(String),

    #[error("TLS / security error: {0}")]
    Tls(String),

    #[error("IMAP error: {0}")]
    Imap(String),

    #[error("POP3 error: {0}")]
    Pop3(String),

    #[error("SMTP error: {0}")]
    Smtp(String),

    #[error("JMAP error: {0}")]
    Jmap(String),

    #[error("Autodiscovery error: {0}")]
    Autoconfig(String),

    #[error("OAuth2 web authorization error: {0}")]
    OAuth2(String),

    #[error("MIME / message parsing error: {0}")]
    Mime(String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, MailError>;
