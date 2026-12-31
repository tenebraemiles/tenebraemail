use crate::error::{MailError, Result};
use crate::models::{
    AuthMethod, IncomingProtocol, LayoutMode, MessageDensity, ReaderBackground, TlsMode,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const APP_NAME: &str = "tenebraemail";
pub const DEFAULT_CACHE_MAX_MB: u64 = 512;
pub const MIN_CACHE_MAX_MB: u64 = 16;
pub const MAX_CACHE_MAX_MB: u64 = 102_400; // 100 GiB

/// Platform-aware paths for TenebraeMail configuration and local cache.
///
/// - Linux: `$XDG_CONFIG_HOME/tenebraemail/` (defaults to `$HOME/.config/tenebraemail/`)
/// - Windows: `%APPDATA%\tenebraemail\`
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub config_file: PathBuf,
    pub default_cache_dir: PathBuf,
    pub themes_dir: PathBuf,
    pub vault_file: PathBuf,
}

impl AppPaths {
    /// Resolve standard OS configuration directories.
    pub fn resolve() -> Result<Self> {
        let config_dir = resolve_platform_config_dir(APP_NAME)?;
        Ok(Self::from_config_dir(config_dir))
    }

    /// Build paths rooted at a custom directory (useful for tests or portable installs).
    pub fn from_config_dir(config_dir: PathBuf) -> Self {
        let config_file = config_dir.join("config.toml");
        let default_cache_dir = config_dir.join("cache");
        let themes_dir = config_dir.join("themes");
        let vault_file = config_dir.join("vault.bin");
        Self {
            config_dir,
            config_file,
            default_cache_dir,
            themes_dir,
            vault_file,
        }
    }

    /// Ensure configuration, themes, and cache directories exist with restrictive permissions.
    pub fn ensure_dirs(&self, cache_dir_override: Option<&Path>) -> Result<PathBuf> {
        create_private_dir(&self.config_dir)?;
        create_private_dir(&self.themes_dir)?;
        let cache_dir = cache_dir_override
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.default_cache_dir.clone());
        create_private_dir(&cache_dir)?;
        Ok(cache_dir)
    }
}

/// Resolves the platform configuration directory strictly matching user expectations:
/// - Linux/Unix: `$XDG_CONFIG_HOME/<appname>` or `$HOME/.config/<appname>`
/// - Windows: `%APPDATA%\<appname>`
pub fn resolve_platform_config_dir(app_name: &str) -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            if !appdata.is_empty() {
                return Ok(PathBuf::from(appdata).join(app_name));
            }
        }
        if let Some(userprofile) = std::env::var_os("USERPROFILE") {
            if !userprofile.is_empty() {
                return Ok(PathBuf::from(userprofile)
                    .join("AppData")
                    .join("Roaming")
                    .join(app_name));
            }
        }
        Err(MailError::Config(
            "Unable to resolve Windows APPDATA directory".to_string(),
        ))
    }

    #[cfg(not(target_os = "windows"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                let p = PathBuf::from(xdg);
                if p.is_absolute() {
                    return Ok(p.join(app_name));
                }
            }
        }
        if let Some(home) = std::env::var_os("HOME") {
            if !home.is_empty() {
                return Ok(PathBuf::from(home).join(".config").join(app_name));
            }
        }
        Err(MailError::Config(
            "Unable to resolve $HOME/.config directory".to_string(),
        ))
    }
}

/// Creates a directory with owner-only (`0700`) permissions on Unix.
pub fn create_private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o700);
        let _ = fs::set_permissions(path, perms);
    }
    Ok(())
}

/// Writes bytes atomically with owner-only (`0600`) permissions on Unix.
pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_private_dir(parent)?;
    }
    let tmp_path = path.with_extension("tmp");
    fs::write(&tmp_path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o600);
        let _ = fs::set_permissions(&tmp_path, perms);
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// An additional sending identity / alias belonging to a mail account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountAlias {
    pub email: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub reply_to: Option<String>,
    #[serde(default)]
    pub signature_plain: Option<String>,
    #[serde(default)]
    pub jmap_identity_id: Option<String>,
}

/// Mail account configuration (NOTE: secrets/passwords are NEVER stored here).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountConfig {
    pub id: String,
    pub display_name: String,
    pub email: String,
    pub username: String,
    #[serde(default)]
    pub incoming_protocol: IncomingProtocol,
    pub incoming_host: String,
    pub incoming_port: u16,
    #[serde(default)]
    pub incoming_tls: TlsMode,
    /// Optional JMAP session URL (e.g. `https://api.fastmail.com/jmap/session`).
    #[serde(default)]
    pub jmap_url: Option<String>,
    pub smtp_host: String,
    pub smtp_port: u16,
    #[serde(default)]
    pub smtp_tls: TlsMode,
    #[serde(default)]
    pub auth_method: AuthMethod,
    /// OAuth2 provider identifier (`"google"`, `"microsoft"`, `"yahoo"`, `"zoho"`, `"aol"`, `"custom"`).
    #[serde(default)]
    pub oauth_provider: Option<String>,
    /// Public OAuth2 client ID (secrets/tokens are never stored in `config.toml`).
    #[serde(default)]
    pub oauth_client_id: Option<String>,
    /// Optional custom OAuth2 authorization endpoint URL.
    #[serde(default)]
    pub oauth_auth_url: Option<String>,
    /// Optional custom OAuth2 token endpoint URL.
    #[serde(default)]
    pub oauth_token_url: Option<String>,
    #[serde(default)]
    pub reply_to: Option<String>,
    #[serde(default)]
    pub signature_plain: String,
    #[serde(default)]
    pub signature_html: String,
    #[serde(default = "default_true")]
    pub signature_above_quote: bool,
    #[serde(default = "default_check_interval")]
    pub check_interval_secs: u64,
    #[serde(default = "default_true")]
    pub pop3_leave_on_server: bool,
    #[serde(default = "default_true")]
    pub sync_sent_folder: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Show desktop notifications when this account receives new mail.
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    /// Additional sender identities / aliases (auto-discovered via JMAP `Identity/get` or configured manually).
    #[serde(default)]
    pub aliases: Vec<AccountAlias>,
}

impl AccountConfig {
    pub fn validate(&self) -> Result<()> {
        if self.email.trim().is_empty() || !self.email.contains('@') {
            return Err(MailError::Validation(
                "Account email address is invalid".to_string(),
            ));
        }
        if self.incoming_protocol == IncomingProtocol::Jmap {
            if self
                .jmap_url
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
                && self.incoming_host.trim().is_empty()
            {
                return Err(MailError::Validation(
                    "JMAP requires a session URL or host".to_string(),
                ));
            }
        } else if self.incoming_host.trim().is_empty() || self.incoming_port == 0 {
            return Err(MailError::Validation(
                "Incoming server host and port are required".to_string(),
            ));
        }
        if self.incoming_protocol != IncomingProtocol::Jmap
            && (self.smtp_host.trim().is_empty() || self.smtp_port == 0)
        {
            return Err(MailError::Validation(
                "Outgoing SMTP host and port are required".to_string(),
            ));
        }
        Ok(())
    }
}

/// Local encrypted cache settings (including user-configurable size limit).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheConfig {
    /// Maximum encrypted cache size in MiB. User-configurable in UI and config.
    #[serde(default = "default_cache_max_mb")]
    pub max_size_mb: u64,
    /// Optional custom directory for the encrypted SQLite cache.
    #[serde(default)]
    pub custom_cache_dir: Option<PathBuf>,
    /// Whether to cache binary attachments locally (encrypted).
    #[serde(default = "default_true")]
    pub cache_attachments: bool,
    /// Maximum individual attachment size cached automatically (MiB).
    #[serde(default = "default_max_attachment_cache_mb")]
    pub max_single_attachment_mb: u64,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            max_size_mb: DEFAULT_CACHE_MAX_MB,
            custom_cache_dir: None,
            cache_attachments: true,
            max_single_attachment_mb: 25,
        }
    }
}

impl CacheConfig {
    pub fn clamp_max_size_mb(mb: u64) -> u64 {
        mb.clamp(MIN_CACHE_MAX_MB, MAX_CACHE_MAX_MB)
    }

    pub fn max_bytes(&self) -> u64 {
        Self::clamp_max_size_mb(self.max_size_mb) * 1024 * 1024
    }
}

/// Security and privacy settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityConfig {
    /// Block remote images/tracking pixels by default in HTML emails.
    #[serde(default = "default_true")]
    pub block_remote_images: bool,
    /// Enforce strict TLS certificate & hostname verification.
    #[serde(default = "default_true")]
    pub strict_tls: bool,
    /// Strip common tracking query parameters (utm_*, fbclid, gclid) from links.
    #[serde(default = "default_true")]
    pub strip_tracking_params: bool,
    /// Require an Argon2id master password to unlock the local encryption key.
    #[serde(default)]
    pub master_password_enabled: bool,
    /// Warn if composing an email mentioning attachments with none attached.
    #[serde(default = "default_true")]
    pub attachment_reminder: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            block_remote_images: true,
            strict_tls: true,
            strip_tracking_params: true,
            master_password_enabled: false,
            attachment_reminder: true,
        }
    }
}

/// Mail composer default preferences.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposerConfig {
    #[serde(default = "default_true")]
    pub default_html: bool,
    #[serde(default = "default_font_family")]
    pub default_font_family: String,
    #[serde(default = "default_font_size")]
    pub default_font_size: u16,
    #[serde(default = "default_autosave_secs")]
    pub auto_save_interval_secs: u64,
    #[serde(default = "default_true")]
    pub spellcheck_enabled: bool,
    #[serde(default)]
    pub request_read_receipt_default: bool,
}

impl Default for ComposerConfig {
    fn default() -> Self {
        Self {
            default_html: true,
            default_font_family: default_font_family(),
            default_font_size: default_font_size(),
            auto_save_interval_secs: default_autosave_secs(),
            spellcheck_enabled: true,
            request_read_receipt_default: false,
        }
    }
}

/// Appearance, theme, and workspace layout configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppearanceConfig {
    /// Active theme ID (`"system"`, `"breeze_light"`, `"breeze_dark"`, `"tenebrae_obsidian"`,
    /// `"nord"`, `"catppuccin_mocha"`, `"solarized_light"`, `"high_contrast"`, `"kde:..."`, `"custom:..."`).
    #[serde(default = "default_theme_id")]
    pub theme_id: String,
    /// Optional custom hex accent color override (e.g. `#7c5cff`).
    #[serde(default)]
    pub custom_accent_color: Option<String>,
    /// Main workspace pane layout (`classic_three_column`, `horizontal_split`, `compact_two_pane`).
    #[serde(default)]
    pub layout_mode: LayoutMode,
    /// Message list row density (`compact`, `comfortable`, `relaxed`).
    #[serde(default)]
    pub message_density: MessageDensity,
    /// Whether to display sender initials avatar circles in the message list.
    #[serde(default = "default_true")]
    pub show_avatars: bool,
    /// Whether to display body preview snippets in the message list.
    #[serde(default = "default_true")]
    pub show_snippets: bool,
    /// Whether the folder sidebar is expanded on startup.
    #[serde(default = "default_true")]
    pub sidebar_visible: bool,
    /// Reading pane body background override (`theme`, `light`, `dark`).
    #[serde(default)]
    pub reader_background: ReaderBackground,
    /// Keep TenebraeMail running in the background with a system tray icon when closed.
    #[serde(default)]
    pub run_in_background: bool,
    /// Background periodic mail check interval in minutes (when `run_in_background` is true).
    #[serde(default = "default_bg_sync_mins")]
    pub background_sync_interval_mins: u64,
    /// Global master toggle for desktop new-mail notifications across all accounts.
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    /// Grace period (in seconds, 0–30) before committing undoable actions (delete, move, spam,
    /// empty trash, send mail) to the remote server. 0 disables the undo banner.
    #[serde(default = "default_undo_delay_secs")]
    pub undo_delay_secs: u64,
}

pub const DEFAULT_UNDO_DELAY_SECS: u64 = 5;
pub const MAX_UNDO_DELAY_SECS: u64 = 30;

impl AppearanceConfig {
    pub fn clamp_undo_delay_secs(secs: u64) -> u64 {
        secs.min(MAX_UNDO_DELAY_SECS)
    }
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme_id: default_theme_id(),
            custom_accent_color: None,
            layout_mode: LayoutMode::ClassicThreeColumn,
            message_density: MessageDensity::Comfortable,
            show_avatars: true,
            show_snippets: true,
            sidebar_visible: true,
            reader_background: ReaderBackground::Theme,
            run_in_background: false,
            background_sync_interval_mins: default_bg_sync_mins(),
            notifications_enabled: true,
            undo_delay_secs: DEFAULT_UNDO_DELAY_SECS,
        }
    }
}

/// Persisted window geometry, maximized state, splitter sizes, and last navigation state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowStateConfig {
    #[serde(default = "default_win_width")]
    pub width: i32,
    #[serde(default = "default_win_height")]
    pub height: i32,
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default = "default_true")]
    pub sidebar_open: bool,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: i32,
    #[serde(default = "default_msg_list_width")]
    pub message_list_width: i32,
    #[serde(default = "default_msg_list_height")]
    pub message_list_height: i32,
    #[serde(default)]
    pub last_account_id: Option<String>,
    #[serde(default)]
    pub last_folder_id: Option<String>,
    #[serde(default)]
    pub collapsed_folders: Vec<String>,
    #[serde(default = "default_composer_width")]
    pub composer_width: i32,
    #[serde(default = "default_composer_height")]
    pub composer_height: i32,
    #[serde(default = "default_table_corresp_width")]
    pub table_correspondents_width: i32,
    #[serde(default = "default_table_date_width")]
    pub table_date_width: i32,
    #[serde(default = "default_table_size_width")]
    pub table_size_width: i32,
}

impl Default for WindowStateConfig {
    fn default() -> Self {
        Self {
            width: default_win_width(),
            height: default_win_height(),
            x: None,
            y: None,
            maximized: false,
            sidebar_open: true,
            sidebar_width: default_sidebar_width(),
            message_list_width: default_msg_list_width(),
            message_list_height: default_msg_list_height(),
            last_account_id: None,
            last_folder_id: None,
            collapsed_folders: Vec::new(),
            composer_width: default_composer_width(),
            composer_height: default_composer_height(),
            table_correspondents_width: default_table_corresp_width(),
            table_date_width: default_table_date_width(),
            table_size_width: default_table_size_width(),
        }
    }
}

impl WindowStateConfig {
    pub fn clamped(mut self) -> Self {
        self.width = self.width.clamp(820, 7680);
        self.height = self.height.clamp(560, 4320);
        self.sidebar_width = self.sidebar_width.clamp(180, 520);
        self.message_list_width = self.message_list_width.clamp(220, 960);
        self.message_list_height = self.message_list_height.clamp(140, 960);
        self.composer_width = self.composer_width.clamp(680, 3840);
        self.composer_height = self.composer_height.clamp(480, 2160);
        self.table_correspondents_width = self.table_correspondents_width.clamp(120, 720);
        self.table_date_width = self.table_date_width.clamp(80, 280);
        self.table_size_width = self.table_size_width.clamp(52, 180);
        self
    }
}

/// Customizable keyboard shortcuts persisted in `config.toml` under `[shortcuts]`.
/// An empty string disables a shortcut.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortcutsConfig {
    #[serde(default = "default_sc_new_message")]
    pub new_message: String,
    #[serde(default = "default_sc_get_messages")]
    pub get_messages: String,
    #[serde(default = "default_sc_reply")]
    pub reply: String,
    #[serde(default = "default_sc_reply_all")]
    pub reply_all: String,
    #[serde(default = "default_sc_forward")]
    pub forward: String,
    #[serde(default = "default_sc_delete_message")]
    pub delete_message: String,
    #[serde(default = "default_sc_toggle_read")]
    pub toggle_read: String,
    #[serde(default = "default_sc_toggle_star")]
    pub toggle_star: String,
    #[serde(default = "default_sc_toggle_pin")]
    pub toggle_pin: String,
    #[serde(default = "default_sc_focus_search")]
    pub focus_search: String,
    #[serde(default = "default_sc_next_message")]
    pub next_message: String,
    #[serde(default = "default_sc_prev_message")]
    pub prev_message: String,
    #[serde(default = "default_sc_toggle_sidebar")]
    pub toggle_sidebar: String,
    #[serde(default = "default_sc_open_settings")]
    pub open_settings: String,
    #[serde(default = "default_sc_quit")]
    pub quit: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            new_message: default_sc_new_message(),
            get_messages: default_sc_get_messages(),
            reply: default_sc_reply(),
            reply_all: default_sc_reply_all(),
            forward: default_sc_forward(),
            delete_message: default_sc_delete_message(),
            toggle_read: default_sc_toggle_read(),
            toggle_star: default_sc_toggle_star(),
            toggle_pin: default_sc_toggle_pin(),
            focus_search: default_sc_focus_search(),
            next_message: default_sc_next_message(),
            prev_message: default_sc_prev_message(),
            toggle_sidebar: default_sc_toggle_sidebar(),
            open_settings: default_sc_open_settings(),
            quit: default_sc_quit(),
        }
    }
}

impl ShortcutsConfig {
    pub fn normalized(mut self) -> Self {
        self.new_message = self.new_message.trim().to_string();
        self.get_messages = self.get_messages.trim().to_string();
        self.reply = self.reply.trim().to_string();
        self.reply_all = self.reply_all.trim().to_string();
        self.forward = self.forward.trim().to_string();
        self.delete_message = self.delete_message.trim().to_string();
        self.toggle_read = self.toggle_read.trim().to_string();
        self.toggle_star = self.toggle_star.trim().to_string();
        self.toggle_pin = self.toggle_pin.trim().to_string();
        self.focus_search = self.focus_search.trim().to_string();
        self.next_message = self.next_message.trim().to_string();
        self.prev_message = self.prev_message.trim().to_string();
        self.toggle_sidebar = self.toggle_sidebar.trim().to_string();
        self.open_settings = self.open_settings.trim().to_string();
        self.quit = self.quit.trim().to_string();
        self
    }
}

/// Root configuration serialized to `$HOME/.config/tenebraemail/config.toml`
/// or `%APPDATA%\tenebraemail\config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default = "default_config_version")]
    pub version: u32,
    #[serde(default)]
    pub accounts: Vec<AccountConfig>,
    #[serde(default)]
    pub cache: CacheConfig,
    #[serde(default)]
    pub security: SecurityConfig,
    #[serde(default)]
    pub composer: ComposerConfig,
    #[serde(default)]
    pub appearance: AppearanceConfig,
    #[serde(default)]
    pub window_state: WindowStateConfig,
    #[serde(default)]
    pub shortcuts: ShortcutsConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: default_config_version(),
            accounts: Vec::new(),
            cache: CacheConfig::default(),
            security: SecurityConfig::default(),
            composer: ComposerConfig::default(),
            appearance: AppearanceConfig::default(),
            window_state: WindowStateConfig::default(),
            shortcuts: ShortcutsConfig::default(),
        }
    }
}

impl AppConfig {
    pub fn load_or_create(paths: &AppPaths) -> Result<Self> {
        paths.ensure_dirs(None)?;
        if paths.config_file.exists() {
            let content = fs::read_to_string(&paths.config_file)?;
            let mut cfg: AppConfig = toml::from_str(&content)
                .map_err(|e| MailError::Config(format!("Failed to parse config.toml: {e}")))?;
            cfg.cache.max_size_mb = CacheConfig::clamp_max_size_mb(cfg.cache.max_size_mb);
            Ok(cfg)
        } else {
            let cfg = AppConfig::default();
            cfg.save(paths)?;
            Ok(cfg)
        }
    }

    pub fn save(&self, paths: &AppPaths) -> Result<()> {
        let serialized = toml::to_string_pretty(self)
            .map_err(|e| MailError::Config(format!("Failed to serialize config.toml: {e}")))?;
        write_private_file(&paths.config_file, serialized.as_bytes())
    }

    pub fn find_account(&self, account_id: &str) -> Option<&AccountConfig> {
        self.accounts.iter().find(|a| a.id == account_id)
    }

    pub fn find_account_mut(&mut self, account_id: &str) -> Option<&mut AccountConfig> {
        self.accounts.iter_mut().find(|a| a.id == account_id)
    }
}

fn default_true() -> bool {
    true
}
fn default_config_version() -> u32 {
    1
}
fn default_cache_max_mb() -> u64 {
    DEFAULT_CACHE_MAX_MB
}
fn default_max_attachment_cache_mb() -> u64 {
    25
}
fn default_check_interval() -> u64 {
    300
}
fn default_font_family() -> String {
    "Sans Serif".to_string()
}
fn default_font_size() -> u16 {
    11
}
fn default_autosave_secs() -> u64 {
    30
}
fn default_theme_id() -> String {
    "system".to_string()
}
fn default_win_width() -> i32 {
    1280
}
fn default_win_height() -> i32 {
    820
}
fn default_sidebar_width() -> i32 {
    252
}
fn default_msg_list_width() -> i32 {
    360
}
fn default_msg_list_height() -> i32 {
    280
}
fn default_composer_width() -> i32 {
    920
}
fn default_composer_height() -> i32 {
    700
}
fn default_table_corresp_width() -> i32 {
    280
}
fn default_table_date_width() -> i32 {
    132
}
fn default_table_size_width() -> i32 {
    72
}
fn default_bg_sync_mins() -> u64 {
    5
}
fn default_undo_delay_secs() -> u64 {
    DEFAULT_UNDO_DELAY_SECS
}
fn default_sc_new_message() -> String {
    "Ctrl+N".to_string()
}
fn default_sc_get_messages() -> String {
    "F5".to_string()
}
fn default_sc_reply() -> String {
    "Ctrl+R".to_string()
}
fn default_sc_reply_all() -> String {
    "Ctrl+Shift+R".to_string()
}
fn default_sc_forward() -> String {
    "Ctrl+L".to_string()
}
fn default_sc_delete_message() -> String {
    "Delete".to_string()
}
fn default_sc_toggle_read() -> String {
    "Ctrl+M".to_string()
}
fn default_sc_toggle_star() -> String {
    "Ctrl+Shift+S".to_string()
}
fn default_sc_toggle_pin() -> String {
    "Ctrl+Shift+P".to_string()
}
fn default_sc_focus_search() -> String {
    "Ctrl+F".to_string()
}
fn default_sc_next_message() -> String {
    "Alt+Down".to_string()
}
fn default_sc_prev_message() -> String {
    "Alt+Up".to_string()
}
fn default_sc_toggle_sidebar() -> String {
    "Ctrl+\\".to_string()
}
fn default_sc_open_settings() -> String {
    "Ctrl+,".to_string()
}
fn default_sc_quit() -> String {
    "Ctrl+Q".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_and_clamping() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_config_dir(tmp.path().join("tenebraemail"));
        let mut cfg = AppConfig::load_or_create(&paths).unwrap();
        assert_eq!(cfg.cache.max_size_mb, DEFAULT_CACHE_MAX_MB);
        cfg.cache.max_size_mb = 2048;
        cfg.security.block_remote_images = true;
        cfg.save(&paths).unwrap();

        let loaded = AppConfig::load_or_create(&paths).unwrap();
        assert_eq!(loaded.cache.max_size_mb, 2048);
        assert!(loaded.security.block_remote_images);
        assert!(paths.config_file.exists());

        // Verify window & splitter state persistence and clamping.
        let mut cfg2 = loaded;
        cfg2.window_state.maximized = true;
        cfg2.window_state.width = 1600;
        cfg2.window_state.height = 960;
        cfg2.window_state.sidebar_width = 290;
        cfg2.window_state.message_list_width = 440;
        cfg2.window_state.collapsed_folders = vec!["Work".into()];
        cfg2.window_state = cfg2.window_state.clamped();
        cfg2.save(&paths).unwrap();

        let reloaded = AppConfig::load_or_create(&paths).unwrap();
        assert!(reloaded.window_state.maximized);
        assert_eq!(reloaded.window_state.sidebar_width, 290);
        assert_eq!(reloaded.window_state.message_list_width, 440);
        assert_eq!(reloaded.window_state.collapsed_folders, vec!["Work"]);
        assert_eq!(reloaded.appearance.undo_delay_secs, DEFAULT_UNDO_DELAY_SECS);
        assert_eq!(AppearanceConfig::clamp_undo_delay_secs(99), MAX_UNDO_DELAY_SECS);
        assert_eq!(AppearanceConfig::clamp_undo_delay_secs(0), 0);
    }

    #[test]
    fn platform_config_dir_ends_with_appname() {
        let dir = resolve_platform_config_dir(APP_NAME).unwrap();
        assert_eq!(dir.file_name().and_then(|s| s.to_str()), Some(APP_NAME));
    }
}
