pub mod cache;
pub mod composer;
pub mod config;
pub mod crypto;
pub mod error;
pub mod mime;
pub mod models;
pub mod protocols;
pub mod sanitize;
pub mod service;
pub mod theme;

pub use composer::ComposeMode;
pub use config::{
    AccountAlias, AccountConfig, AppConfig, AppPaths, AppearanceConfig, CacheConfig,
    ComposerConfig, SecurityConfig, ShortcutsConfig, WindowStateConfig,
};
pub use error::{MailError, Result};
pub use models::*;
pub use service::MailService;
