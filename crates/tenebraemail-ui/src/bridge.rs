use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::ffi::CString;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tenebraemail_core::composer::ComposeMode;
use tenebraemail_core::config::{
    AccountConfig, AppearanceConfig, ComposerConfig, SecurityConfig, WindowStateConfig,
};
use tenebraemail_core::models::{
    AuthMethod, DraftMessage, FolderRole, IncomingProtocol, LayoutMode, MessageFlags,
    MessagePriority, ReaderBackground, ThemeDefinition, TlsMode,
};
use tenebraemail_core::protocols::oauth2::{self, WebAuthRequest};
use tenebraemail_core::sanitize::html_to_plain_text;
use tenebraemail_core::service::LOCAL_WELCOME_ACCOUNT_ID;
use tenebraemail_core::MailService;

unsafe extern "C" {
    fn tenebrae_send_kde_notification(title: *const std::ffi::c_char, body: *const std::ffi::c_char);
    fn tenebrae_apply_palette(
        follow_system: bool,
        window_bg: *const std::ffi::c_char,
        view_bg: *const std::ffi::c_char,
        alternate_bg: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
        muted_text: *const std::ffi::c_char,
        accent: *const std::ffi::c_char,
        accent_text: *const std::ffi::c_char,
    );
}

fn apply_native_palette(theme: &ThemeDefinition) {
    let to_c = |s: &str| CString::new(s).unwrap_or_else(|_| CString::new("#000000").unwrap());
    let w = to_c(&theme.window_bg);
    let v = to_c(&theme.view_bg);
    let a = to_c(&theme.alternate_bg);
    let t = to_c(&theme.text);
    let m = to_c(&theme.muted_text);
    let ac = to_c(&theme.accent);
    let at = to_c(&theme.accent_text);
    unsafe {
        tenebrae_apply_palette(
            theme.follow_system,
            w.as_ptr(),
            v.as_ptr(),
            a.as_ptr(),
            t.as_ptr(),
            m.as_ptr(),
            ac.as_ptr(),
            at.as_ptr(),
        );
    }
}

fn notify_kde(title: &str, body: &str) {
    if let (Ok(t), Ok(b)) = (CString::new(title), CString::new(body)) {
        unsafe {
            tenebrae_send_kde_notification(t.as_ptr(), b.as_ptr());
        }
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    #[auto_cxx_name]
    extern "RustQt" {
        #[qobject]
        #[qml_element]
        #[qproperty(QString, accounts_json)]
        #[qproperty(QString, folders_json)]
        #[qproperty(QString, messages_json)]
        #[qproperty(QString, current_message_json)]
        #[qproperty(QString, drafts_json)]
        #[qproperty(QString, selected_account_id)]
        #[qproperty(QString, selected_folder_id)]
        #[qproperty(QString, selected_message_id)]
        #[qproperty(QString, search_query)]
        #[qproperty(QString, status_message)]
        #[qproperty(QString, error_message)]
        #[qproperty(QString, config_path)]
        #[qproperty(QString, keyring_backend)]
        #[qproperty(QString, cipher_name)]
        #[qproperty(QString, security_json)]
        #[qproperty(QString, composer_config_json)]
        #[qproperty(QString, appearance_json)]
        #[qproperty(QString, window_state_json)]
        #[qproperty(QString, themes_json)]
        #[qproperty(QString, active_theme_json)]
        #[qproperty(QString, themes_dir)]
        #[qproperty(QString, oauth_providers_json)]
        #[qproperty(bool, web_auth_in_progress)]
        #[qproperty(QString, web_auth_url)]
        #[qproperty(i64, cache_used_bytes)]
        #[qproperty(i64, cache_max_mb)]
        #[qproperty(i64, cache_message_count)]
        #[qproperty(i64, cache_body_count)]
        #[qproperty(i64, cache_attachment_count)]
        #[qproperty(bool, is_syncing)]
        #[qproperty(bool, vault_locked)]
        type MailController = super::MailControllerRust;

        #[qsignal]
        fn toast_message(self: Pin<&mut MailController>, message: QString, is_error: bool);

        #[qsignal]
        fn connection_test_result(self: Pin<&mut MailController>, success: bool, details: QString);

        #[qsignal]
        fn autodiscover_result(self: Pin<&mut MailController>, provider_json: QString);

        #[qsignal]
        fn compose_ready(self: Pin<&mut MailController>, draft_json: QString);

        #[qsignal]
        fn message_sent_ok(self: Pin<&mut MailController>, message_id: QString);

        #[qsignal]
        fn web_auth_started(self: Pin<&mut MailController>, authorize_url: QString);

        #[qsignal]
        fn web_auth_completed(
            self: Pin<&mut MailController>,
            success: bool,
            token_bundle_json: QString,
            message: QString,
        );

        #[qinvokable]
        fn initialize(self: Pin<&mut MailController>);

        #[qinvokable]
        fn unlock_vault(self: Pin<&mut MailController>, password: QString) -> bool;

        #[qinvokable]
        fn set_master_password(self: Pin<&mut MailController>, new_password: QString) -> bool;

        #[qinvokable]
        fn select_account(self: Pin<&mut MailController>, account_id: QString);

        #[qinvokable]
        fn select_folder(self: Pin<&mut MailController>, folder_id: QString);

        #[qinvokable]
        fn select_message(self: Pin<&mut MailController>, message_id: QString, allow_remote_images: bool);

        #[qinvokable]
        fn search_messages(self: Pin<&mut MailController>, query: QString);

        #[qinvokable]
        fn sync_current_account(self: Pin<&mut MailController>);

        #[qinvokable]
        fn sync_account_by_id(self: Pin<&mut MailController>, account_id: QString, silent: bool);

        #[qinvokable]
        fn set_account_check_interval(
            self: Pin<&mut MailController>,
            account_id: QString,
            interval_minutes: i64,
        );

        #[qinvokable]
        fn toggle_read(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn toggle_starred(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn toggle_pinned(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn delete_message(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn save_attachment_to_dir(
            self: Pin<&mut MailController>,
            attachment_id: QString,
            dir_url_or_path: QString,
        ) -> QString;

        // Account management
        #[qinvokable]
        fn autodiscover_provider(self: Pin<&mut MailController>, email: QString);

        #[qinvokable]
        fn save_account_json(
            self: Pin<&mut MailController>,
            account_json: QString,
            secret: QString,
        ) -> bool;

        #[qinvokable]
        fn delete_account(self: Pin<&mut MailController>, account_id: QString);

        #[qinvokable]
        fn test_account_json(
            self: Pin<&mut MailController>,
            account_json: QString,
            secret: QString,
        );

        // Composer
        #[qinvokable]
        fn prepare_compose(
            self: Pin<&mut MailController>,
            mode: QString,
            account_id: QString,
            original_message_id: QString,
        );

        #[qinvokable]
        fn inspect_attachment_file(
            self: &MailController,
            file_url_or_path: QString,
            is_inline: bool,
        ) -> QString;

        #[qinvokable]
        fn check_attachment_reminder(self: &MailController, draft_json: QString) -> bool;

        #[qinvokable]
        fn save_draft_json(self: Pin<&mut MailController>, draft_json: QString) -> QString;

        #[qinvokable]
        fn delete_draft(self: Pin<&mut MailController>, draft_id: QString);

        #[qinvokable]
        fn send_draft_json(self: Pin<&mut MailController>, draft_json: QString);

        #[qinvokable]
        fn autocomplete_contacts(self: &MailController, prefix: QString) -> QString;

        #[qinvokable]
        fn convert_html_to_plain(self: &MailController, html: QString) -> QString;

        // Encrypted cache & settings
        #[qinvokable]
        fn check_cache_disk_space_json(self: &MailController, requested_max_mb: i64) -> QString;

        #[qinvokable]
        fn apply_cache_max_mb(self: Pin<&mut MailController>, max_mb: i64);

        #[qinvokable]
        fn compact_cache(self: Pin<&mut MailController>);

        #[qinvokable]
        fn clear_cache(self: Pin<&mut MailController>);

        #[qinvokable]
        fn update_security_json(self: Pin<&mut MailController>, security_json: QString);

        #[qinvokable]
        fn update_composer_config_json(self: Pin<&mut MailController>, composer_json: QString);

        // Themes & workspace layout
        #[qinvokable]
        fn apply_theme(self: Pin<&mut MailController>, theme_id: QString);

        #[qinvokable]
        fn apply_layout_mode(self: Pin<&mut MailController>, layout_mode: QString);

        #[qinvokable]
        fn apply_reader_background(self: Pin<&mut MailController>, mode: QString);

        #[qinvokable]
        fn update_appearance_json(self: Pin<&mut MailController>, appearance_json: QString);

        #[qinvokable]
        fn reload_themes(self: Pin<&mut MailController>);

        #[qinvokable]
        fn save_window_state_json(self: Pin<&mut MailController>, state_json: QString);

        // Web OAuth2 authorization (Google, Microsoft, Yahoo, Zoho, AOL, Custom)
        #[qinvokable]
        fn start_web_auth(self: Pin<&mut MailController>, request_json: QString);

        #[qinvokable]
        fn cancel_web_auth(self: Pin<&mut MailController>);
    }

    impl cxx_qt::Threading for MailController {}
}

pub struct MailControllerRust {
    accounts_json: QString,
    folders_json: QString,
    messages_json: QString,
    current_message_json: QString,
    drafts_json: QString,
    selected_account_id: QString,
    selected_folder_id: QString,
    selected_message_id: QString,
    search_query: QString,
    status_message: QString,
    error_message: QString,
    config_path: QString,
    keyring_backend: QString,
    cipher_name: QString,
    security_json: QString,
    composer_config_json: QString,
    appearance_json: QString,
    window_state_json: QString,
    themes_json: QString,
    active_theme_json: QString,
    themes_dir: QString,
    oauth_providers_json: QString,
    web_auth_in_progress: bool,
    web_auth_url: QString,
    cache_used_bytes: i64,
    cache_max_mb: i64,
    cache_message_count: i64,
    cache_body_count: i64,
    cache_attachment_count: i64,
    is_syncing: bool,
    vault_locked: bool,

    service: Arc<MailService>,
    runtime: Arc<tokio::runtime::Runtime>,
    web_auth_abort: Arc<Mutex<Option<tokio::task::AbortHandle>>>,
}

impl Default for MailControllerRust {
    fn default() -> Self {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("Failed to start Tokio runtime"),
        );

        let service = Arc::new(
            MailService::open_default().expect("Failed to initialize TenebraeMail core service"),
        );

        let cfg = service.config_snapshot();
        let config_path = service.paths().config_dir.display().to_string();
        let themes_dir = service.paths().themes_dir.display().to_string();
        let keyring_backend = service.keyring_backend_name();
        let vault_locked = service.is_locked();
        let themes = service.list_themes();
        let active_theme = service.active_theme();
        let oauth_providers = service.oauth_providers();
        apply_native_palette(&active_theme);

        Self {
            accounts_json: QString::from("[]"),
            folders_json: QString::from("[]"),
            messages_json: QString::from("[]"),
            current_message_json: QString::from(""),
            drafts_json: QString::from("[]"),
            selected_account_id: QString::from(""),
            selected_folder_id: QString::from(""),
            selected_message_id: QString::from(""),
            search_query: QString::from(""),
            status_message: QString::from("Ready"),
            error_message: QString::from(""),
            config_path: QString::from(config_path.as_str()),
            keyring_backend: QString::from(keyring_backend.as_str()),
            cipher_name: QString::from(tenebraemail_core::crypto::CIPHER_NAME),
            security_json: QString::from(
                serde_json::to_string(&cfg.security).unwrap_or_else(|_| "{}".into()).as_str(),
            ),
            composer_config_json: QString::from(
                serde_json::to_string(&cfg.composer).unwrap_or_else(|_| "{}".into()).as_str(),
            ),
            appearance_json: QString::from(
                serde_json::to_string(&cfg.appearance).unwrap_or_else(|_| "{}".into()).as_str(),
            ),
            window_state_json: QString::from(
                serde_json::to_string(&cfg.window_state).unwrap_or_else(|_| "{}".into()).as_str(),
            ),
            themes_json: QString::from(
                serde_json::to_string(&themes).unwrap_or_else(|_| "[]".into()).as_str(),
            ),
            active_theme_json: QString::from(
                serde_json::to_string(&active_theme).unwrap_or_else(|_| "{}".into()).as_str(),
            ),
            themes_dir: QString::from(themes_dir.as_str()),
            oauth_providers_json: QString::from(
                serde_json::to_string(&oauth_providers).unwrap_or_else(|_| "[]".into()).as_str(),
            ),
            web_auth_in_progress: false,
            web_auth_url: QString::from(""),
            cache_used_bytes: 0,
            cache_max_mb: cfg.cache.max_size_mb as i64,
            cache_message_count: 0,
            cache_body_count: 0,
            cache_attachment_count: 0,
            is_syncing: false,
            vault_locked,
            service,
            runtime,
            web_auth_abort: Arc::new(Mutex::new(None)),
        }
    }
}

#[derive(serde::Deserialize)]
struct AccountFormInput {
    #[serde(default)]
    id: String,
    display_name: String,
    email: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    incoming_protocol: String,
    #[serde(default)]
    incoming_host: String,
    #[serde(default)]
    incoming_port: u16,
    #[serde(default)]
    incoming_tls: String,
    #[serde(default)]
    jmap_url: Option<String>,
    #[serde(default)]
    smtp_host: String,
    #[serde(default)]
    smtp_port: u16,
    #[serde(default)]
    smtp_tls: String,
    #[serde(default)]
    auth_method: String,
    #[serde(default)]
    oauth_provider: Option<String>,
    #[serde(default)]
    oauth_client_id: Option<String>,
    #[serde(default)]
    oauth_auth_url: Option<String>,
    #[serde(default)]
    oauth_token_url: Option<String>,
    #[serde(default)]
    reply_to: Option<String>,
    #[serde(default)]
    signature_plain: String,
    #[serde(default)]
    signature_html: String,
    #[serde(default = "default_true")]
    signature_above_quote: bool,
    #[serde(default = "default_check_interval_secs")]
    check_interval_secs: u64,
    #[serde(default = "default_true")]
    pop3_leave_on_server: bool,
    #[serde(default = "default_true")]
    sync_sent_folder: bool,
}

fn default_true() -> bool {
    true
}

fn default_check_interval_secs() -> u64 {
    300
}

impl AccountFormInput {
    fn into_config(self) -> AccountConfig {
        let incoming_protocol = match self.incoming_protocol.to_ascii_lowercase().as_str() {
            "pop3" | "pop" => IncomingProtocol::Pop3,
            "jmap" => IncomingProtocol::Jmap,
            _ => IncomingProtocol::Imap,
        };
        let incoming_tls = if self.incoming_tls.to_ascii_lowercase().contains("start") {
            TlsMode::StartTls
        } else {
            TlsMode::ImplicitTls
        };
        let smtp_tls = if self.smtp_tls.to_ascii_lowercase().contains("start") {
            TlsMode::StartTls
        } else {
            TlsMode::ImplicitTls
        };
        let auth_method = if self.auth_method.to_ascii_lowercase().contains("oauth") {
            AuthMethod::OAuth2
        } else {
            AuthMethod::Password
        };
        AccountConfig {
            id: self.id,
            display_name: self.display_name,
            email: self.email.clone(),
            username: if self.username.trim().is_empty() {
                self.email
            } else {
                self.username
            },
            incoming_protocol,
            incoming_host: self.incoming_host,
            incoming_port: if self.incoming_port == 0 { 993 } else { self.incoming_port },
            incoming_tls,
            jmap_url: self.jmap_url.filter(|s| !s.trim().is_empty()),
            smtp_host: self.smtp_host,
            smtp_port: if self.smtp_port == 0 { 465 } else { self.smtp_port },
            smtp_tls,
            auth_method,
            oauth_provider: self.oauth_provider.filter(|s| !s.trim().is_empty()),
            oauth_client_id: self.oauth_client_id.filter(|s| !s.trim().is_empty()),
            oauth_auth_url: self.oauth_auth_url.filter(|s| !s.trim().is_empty()),
            oauth_token_url: self.oauth_token_url.filter(|s| !s.trim().is_empty()),
            reply_to: self.reply_to.filter(|s| !s.trim().is_empty()),
            signature_plain: self.signature_plain,
            signature_html: self.signature_html,
            signature_above_quote: self.signature_above_quote,
            check_interval_secs: if self.check_interval_secs == 0 {
                0
            } else {
                self.check_interval_secs.clamp(60, 86_400)
            },
            pop3_leave_on_server: self.pop3_leave_on_server,
            sync_sent_folder: self.sync_sent_folder,
            enabled: true,
        }
    }
}

fn clean_local_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if let Some(stripped) = trimmed.strip_prefix("file:///") {
        #[cfg(target_os = "windows")]
        {
            return PathBuf::from(stripped.replace("%20", " "));
        }
        #[cfg(not(target_os = "windows"))]
        {
            return PathBuf::from(format!("/{stripped}").replace("%20", " "));
        }
    }
    PathBuf::from(trimmed)
}

impl qobject::MailController {
    pub fn initialize(mut self: Pin<&mut Self>) {
        self.as_mut().refresh_all();
        // Automatically sync the active remote account on startup.
        let acct = self.selected_account_id().to_string();
        if !*self.vault_locked() && !acct.is_empty() && acct != LOCAL_WELCOME_ACCOUNT_ID {
            self.as_mut().sync_current_account();
        }
    }

    fn refresh_all(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        let locked = svc.is_locked();
        self.as_mut().set_vault_locked(locked);
        self.as_mut()
            .set_keyring_backend(QString::from(svc.keyring_backend_name().as_str()));

        let cfg = svc.config_snapshot();
        if let Ok(j) = serde_json::to_string(&cfg.security) {
            self.as_mut().set_security_json(QString::from(j.as_str()));
        }
        if let Ok(j) = serde_json::to_string(&cfg.composer) {
            self.as_mut()
                .set_composer_config_json(QString::from(j.as_str()));
        }
        self.as_mut().refresh_appearance_state();
        self.as_mut().set_cache_max_mb(cfg.cache.max_size_mb as i64);

        if locked {
            self.as_mut()
                .set_status_message(QString::from("Vault locked — enter master password"));
            return;
        }

        self.as_mut().refresh_cache_stats();
        self.as_mut().refresh_accounts_and_selection();
        self.as_mut().refresh_drafts();
    }

    fn refresh_cache_stats(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        if let Ok(stats) = svc.cache_stats() {
            self.as_mut().set_cache_used_bytes(stats.used_bytes as i64);
            self.as_mut().set_cache_max_mb(stats.max_size_mb as i64);
            self.as_mut()
                .set_cache_message_count(stats.message_count as i64);
            self.as_mut()
                .set_cache_body_count(stats.cached_body_count as i64);
            self.as_mut()
                .set_cache_attachment_count(stats.attachment_count as i64);
            self.as_mut()
                .set_cipher_name(QString::from(stats.cipher_name.as_str()));
        }
    }

    fn refresh_accounts_and_selection(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        let accounts = svc.accounts();
        if let Ok(j) = serde_json::to_string(&accounts) {
            self.as_mut().set_accounts_json(QString::from(j.as_str()));
        }

        let current_acct = self.selected_account_id().to_string();
        let saved_acct = svc.config_snapshot().window_state.last_account_id;
        let active_acct = if !current_acct.is_empty()
            && (current_acct == LOCAL_WELCOME_ACCOUNT_ID
                || accounts.iter().any(|a| a.id == current_acct))
        {
            current_acct
        } else if let Some(ref last) = saved_acct {
            if accounts.iter().any(|a| &a.id == last) {
                last.clone()
            } else if let Some(first) = accounts.first() {
                first.id.clone()
            } else {
                LOCAL_WELCOME_ACCOUNT_ID.to_string()
            }
        } else if let Some(first) = accounts.first() {
            first.id.clone()
        } else {
            LOCAL_WELCOME_ACCOUNT_ID.to_string()
        };

        self.as_mut()
            .set_selected_account_id(QString::from(active_acct.as_str()));
        self.as_mut().reload_folders(&active_acct);
    }

    fn reload_folders(mut self: Pin<&mut Self>, account_id: &str) {
        let svc = self.rust().service.clone();
        match svc.list_folders(account_id) {
            Ok(folders) => {
                if let Ok(j) = serde_json::to_string(&folders) {
                    self.as_mut().set_folders_json(QString::from(j.as_str()));
                }
                let cur_folder = self.selected_folder_id().to_string();
                let saved_folder = svc.config_snapshot().window_state.last_folder_id;
                let next_folder = if folders.iter().any(|f| f.id == cur_folder && f.selectable) {
                    cur_folder
                } else if let Some(ref last_f) = saved_folder {
                    if folders.iter().any(|f| &f.id == last_f && f.selectable) {
                        last_f.clone()
                    } else {
                        folders
                            .iter()
                            .find(|f| f.role == FolderRole::Inbox && f.selectable)
                            .or_else(|| folders.iter().find(|f| f.selectable))
                            .map(|f| f.id.clone())
                            .unwrap_or_default()
                    }
                } else {
                    folders
                        .iter()
                        .find(|f| f.role == FolderRole::Inbox && f.selectable)
                        .or_else(|| folders.iter().find(|f| f.selectable))
                        .map(|f| f.id.clone())
                        .unwrap_or_default()
                };
                self.as_mut()
                    .set_selected_folder_id(QString::from(next_folder.as_str()));
                self.as_mut().reload_messages(account_id, &next_folder);
            }
            Err(e) => {
                self.as_mut()
                    .set_error_message(QString::from(e.to_string().as_str()));
            }
        }
    }

    fn reload_messages(mut self: Pin<&mut Self>, account_id: &str, folder_id: &str) {
        let svc = self.rust().service.clone();
        let query = self.search_query().to_string();
        let res = if !query.trim().is_empty() {
            svc.search_messages(Some(account_id), &query, 200)
        } else if folder_id.is_empty() {
            Ok(Vec::new())
        } else {
            svc.list_messages(account_id, folder_id, 250, 0)
        };

        match res {
            Ok(msgs) => {
                if let Ok(j) = serde_json::to_string(&msgs) {
                    self.as_mut().set_messages_json(QString::from(j.as_str()));
                }
                let cur_msg = self.selected_message_id().to_string();
                if cur_msg.is_empty() || !msgs.iter().any(|m| m.id == cur_msg) {
                    if let Some(first) = msgs.first() {
                        let fid = first.id.clone();
                        self.as_mut().load_message_detail(&fid, false);
                    } else {
                        self.as_mut().set_selected_message_id(QString::from(""));
                        self.as_mut().set_current_message_json(QString::from(""));
                    }
                }
            }
            Err(e) => {
                self.as_mut()
                    .set_error_message(QString::from(e.to_string().as_str()));
            }
        }
    }

    fn load_message_detail(
        mut self: Pin<&mut Self>,
        message_id: &str,
        allow_remote_images: bool,
    ) {
        let svc = self.rust().service.clone();
        self.as_mut()
            .set_selected_message_id(QString::from(message_id));
        match svc.get_message_detail(message_id, allow_remote_images) {
            Ok(Some(detail)) => {
                let was_unread = !detail.envelope.flags.seen;
                if let Ok(j) = serde_json::to_string(&detail) {
                    self.as_mut()
                        .set_current_message_json(QString::from(j.as_str()));
                }
                // Automatically mark message as read when opened.
                if was_unread {
                    let mut new_flags = detail.envelope.flags;
                    new_flags.seen = true;
                    let mid = message_id.to_string();
                    let rt = self.rust().runtime.clone();
                    let qt_thread = self.qt_thread();
                    rt.spawn(async move {
                        let _ = svc.set_message_flags(&mid, new_flags).await;
                        let _ = qt_thread.queue(move |mut qobj| {
                            let acct = qobj.selected_account_id().to_string();
                            let fld = qobj.selected_folder_id().to_string();
                            qobj.as_mut().reload_folders(&acct);
                            qobj.as_mut().reload_messages(&acct, &fld);
                        });
                    });
                }
            }
            Ok(None) => {
                self.as_mut().set_current_message_json(QString::from(""));
            }
            Err(e) => {
                self.as_mut()
                    .set_error_message(QString::from(e.to_string().as_str()));
            }
        }
    }

    fn refresh_drafts(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        if let Ok(drafts) = svc.list_drafts(None) {
            if let Ok(j) = serde_json::to_string(&drafts) {
                self.as_mut().set_drafts_json(QString::from(j.as_str()));
            }
        }
    }

    pub fn unlock_vault(mut self: Pin<&mut Self>, password: QString) -> bool {
        let svc = self.rust().service.clone();
        match svc.unlock_vault(&password.to_string()) {
            Ok(()) => {
                self.as_mut().refresh_all();
                self.as_mut()
                    .toast_message(QString::from("Encrypted vault unlocked"), false);
                true
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
                false
            }
        }
    }

    pub fn set_master_password(mut self: Pin<&mut Self>, new_password: QString) -> bool {
        let svc = self.rust().service.clone();
        match svc.enable_master_password(&new_password.to_string()) {
            Ok(()) => {
                self.as_mut().refresh_all();
                self.as_mut().toast_message(
                    QString::from("Argon2id master password protection enabled"),
                    false,
                );
                true
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
                false
            }
        }
    }

    pub fn select_account(mut self: Pin<&mut Self>, account_id: QString) {
        let acct = account_id.to_string();
        self.as_mut().set_selected_account_id(account_id);
        self.as_mut().set_search_query(QString::from(""));
        self.as_mut().set_selected_folder_id(QString::from(""));
        self.as_mut().set_selected_message_id(QString::from(""));
        self.as_mut().reload_folders(&acct);
    }

    pub fn select_folder(mut self: Pin<&mut Self>, folder_id: QString) {
        let acct = self.selected_account_id().to_string();
        let fld = folder_id.to_string();
        self.as_mut().set_selected_folder_id(folder_id);
        self.as_mut().set_search_query(QString::from(""));
        self.as_mut().reload_messages(&acct, &fld);

        // If this remote folder has no cached messages yet, fetch it on demand.
        if !*self.is_syncing()
            && !acct.is_empty()
            && acct != LOCAL_WELCOME_ACCOUNT_ID
            && self.messages_json().to_string() == "[]"
        {
            let svc = self.rust().service.clone();
            let rt = self.rust().runtime.clone();
            let qt_thread = self.qt_thread();
            self.as_mut().set_is_syncing(true);
            self.as_mut()
                .set_status_message(QString::from("Syncing folder…"));

            rt.spawn(async move {
                let res = svc.sync_folder(&acct, &fld, 50).await;
                let _ = qt_thread.queue(move |mut qobj| {
                    qobj.as_mut().set_is_syncing(false);
                    match res {
                        Ok(n) => {
                            qobj.as_mut().set_status_message(QString::from(
                                if n > 0 {
                                    format!("Loaded {n} message(s)")
                                } else {
                                    "Folder is empty".to_string()
                                }
                                .as_str(),
                            ));
                            qobj.as_mut().refresh_cache_stats();
                            let cur_a = qobj.selected_account_id().to_string();
                            let cur_f = qobj.selected_folder_id().to_string();
                            qobj.as_mut().reload_folders(&cur_a);
                            qobj.as_mut().reload_messages(&cur_a, &cur_f);
                        }
                        Err(e) => {
                            qobj.as_mut()
                                .set_status_message(QString::from("Folder sync failed"));
                            qobj.as_mut()
                                .toast_message(QString::from(e.to_string().as_str()), true);
                        }
                    }
                });
            });
        }
    }

    pub fn select_message(
        mut self: Pin<&mut Self>,
        message_id: QString,
        allow_remote_images: bool,
    ) {
        let mid = message_id.to_string();
        self.as_mut().load_message_detail(&mid, allow_remote_images);
    }

    pub fn search_messages(mut self: Pin<&mut Self>, query: QString) {
        self.as_mut().set_search_query(query);
        let acct = self.selected_account_id().to_string();
        let fld = self.selected_folder_id().to_string();
        self.as_mut().reload_messages(&acct, &fld);
    }

    pub fn sync_current_account(mut self: Pin<&mut Self>) {
        let acct = self.selected_account_id().to_string();
        self.as_mut()
            .sync_account_by_id(QString::from(acct.as_str()), false);
    }

    pub fn sync_account_by_id(mut self: Pin<&mut Self>, account_id: QString, silent: bool) {
        if *self.is_syncing() {
            return;
        }
        let acct = account_id.to_string();
        if acct.is_empty() || acct == LOCAL_WELCOME_ACCOUNT_ID {
            if !silent {
                self.as_mut().toast_message(
                    QString::from("Add an IMAP, POP3, or JMAP account to sync remote mail"),
                    false,
                );
            }
            return;
        }

        self.as_mut().set_is_syncing(true);
        if !silent {
            self.as_mut()
                .set_status_message(QString::from("Checking for new messages…"));
        }

        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();

        rt.spawn(async move {
            tracing::info!("Starting sync for account {acct} (silent={silent})");
            let res = svc.sync_account(&acct, 50).await;
            match &res {
                Ok(n) => tracing::info!("Account {acct} sync completed: {n} messages"),
                Err(e) => tracing::error!("Account {acct} sync failed: {e}"),
            }
            let synced_acct = acct.clone();
            let _ = qt_thread.queue(move |mut qobj| {
                qobj.as_mut().set_is_syncing(false);
                match res {
                    Ok(count) => {
                        let msg = if count == 0 {
                            "Mailbox is up to date".to_string()
                        } else {
                            let m = format!("Synced {count} new message(s)");
                            notify_kde("TenebraeMail — New Mail", &m);
                            m
                        };
                        if !silent || count > 0 {
                            qobj.as_mut().set_status_message(QString::from(msg.as_str()));
                            qobj.as_mut()
                                .toast_message(QString::from(msg.as_str()), false);
                        }
                        qobj.as_mut().refresh_cache_stats();
                        let active = qobj.selected_account_id().to_string();
                        if active == synced_acct {
                            qobj.as_mut().reload_folders(&active);
                        }
                    }
                    Err(e) => {
                        let err = e.to_string();
                        if !silent {
                            qobj.as_mut().set_status_message(QString::from("Sync failed"));
                            qobj.as_mut().set_error_message(QString::from(err.as_str()));
                            qobj.as_mut()
                                .toast_message(QString::from(err.as_str()), true);
                        }
                    }
                }
            });
        });
    }

    pub fn set_account_check_interval(
        mut self: Pin<&mut Self>,
        account_id: QString,
        interval_minutes: i64,
    ) {
        let acct = account_id.to_string();
        let secs = if interval_minutes <= 0 {
            0
        } else {
            (interval_minutes.clamp(1, 1440) as u64) * 60
        };
        let svc = self.rust().service.clone();
        match svc.set_account_check_interval(&acct, secs) {
            Ok(updated) => {
                self.as_mut().refresh_all();
                let desc = if updated.check_interval_secs == 0 {
                    format!("{}: automatic mail check disabled (manual only)", updated.email)
                } else {
                    format!(
                        "{}: checking for new mail every {} min",
                        updated.email,
                        updated.check_interval_secs / 60
                    )
                };
                self.as_mut()
                    .toast_message(QString::from(desc.as_str()), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn toggle_read(mut self: Pin<&mut Self>, message_id: QString) {
        self.as_mut().mutate_flag(&message_id.to_string(), |f| f.seen = !f.seen);
    }

    pub fn toggle_starred(mut self: Pin<&mut Self>, message_id: QString) {
        self.as_mut()
            .mutate_flag(&message_id.to_string(), |f| f.flagged = !f.flagged);
    }

    fn mutate_flag(
        self: Pin<&mut Self>,
        message_id: &str,
        mutator: impl FnOnce(&mut MessageFlags) + Send + 'static,
    ) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();
        let mid = message_id.to_string();

        rt.spawn(async move {
            if let Ok(Some(detail)) = svc.get_message_detail(&mid, false) {
                let mut flags = detail.envelope.flags;
                mutator(&mut flags);
                let _ = svc.set_message_flags(&mid, flags).await;
            }
            let _ = qt_thread.queue(move |mut qobj| {
                let acct = qobj.selected_account_id().to_string();
                let fld = qobj.selected_folder_id().to_string();
                qobj.as_mut().reload_folders(&acct);
                qobj.as_mut().reload_messages(&acct, &fld);
                if qobj.selected_message_id().to_string() == mid {
                    qobj.as_mut().load_message_detail(&mid, false);
                }
            });
        });
    }

    pub fn toggle_pinned(mut self: Pin<&mut Self>, message_id: QString) {
        let mid = message_id.to_string();
        let svc = self.rust().service.clone();
        if let Ok(Some(detail)) = svc.get_message_detail(&mid, false) {
            let new_pin = !detail.envelope.is_pinned;
            if svc.set_message_pinned(&mid, new_pin).is_ok() {
                self.as_mut().toast_message(
                    QString::from(if new_pin {
                        "Message pinned (protected from cache eviction)"
                    } else {
                        "Message unpinned"
                    }),
                    false,
                );
                let acct = self.selected_account_id().to_string();
                let fld = self.selected_folder_id().to_string();
                self.as_mut().reload_messages(&acct, &fld);
                self.as_mut().load_message_detail(&mid, false);
            }
        }
    }

    pub fn delete_message(self: Pin<&mut Self>, message_id: QString) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();
        let mid = message_id.to_string();

        rt.spawn(async move {
            let res = svc.delete_message(&mid).await;
            let _ = qt_thread.queue(move |mut qobj| {
                match res {
                    Ok(()) => {
                        qobj.as_mut().set_selected_message_id(QString::from(""));
                        qobj.as_mut().set_current_message_json(QString::from(""));
                        qobj.as_mut().refresh_cache_stats();
                        let acct = qobj.selected_account_id().to_string();
                        qobj.as_mut().reload_folders(&acct);
                        qobj.as_mut()
                            .toast_message(QString::from("Message moved to Trash / deleted"), false);
                    }
                    Err(e) => {
                        qobj.as_mut()
                            .toast_message(QString::from(e.to_string().as_str()), true);
                    }
                }
            });
        });
    }

    pub fn save_attachment_to_dir(
        mut self: Pin<&mut Self>,
        attachment_id: QString,
        dir_url_or_path: QString,
    ) -> QString {
        let svc = self.rust().service.clone();
        let dir = clean_local_path(&dir_url_or_path.to_string());
        match svc.save_attachment(&attachment_id.to_string(), &dir) {
            Ok(saved) => {
                let s = saved.display().to_string();
                self.as_mut().toast_message(
                    QString::from(format!("Saved attachment to {s}").as_str()),
                    false,
                );
                QString::from(s.as_str())
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
                QString::from("")
            }
        }
    }

    // --- Account Management ---

    pub fn autodiscover_provider(self: Pin<&mut Self>, email: QString) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();
        let addr = email.to_string();

        rt.spawn(async move {
            let res = svc.autodiscover(&addr).await;
            let _ = qt_thread.queue(move |mut qobj| match res {
                Ok(settings) => {
                    if let Ok(j) = serde_json::to_string(&settings) {
                        qobj.as_mut().autodiscover_result(QString::from(j.as_str()));
                    }
                }
                Err(e) => {
                    qobj.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
            });
        });
    }

    pub fn save_account_json(
        mut self: Pin<&mut Self>,
        account_json: QString,
        secret: QString,
    ) -> bool {
        let svc = self.rust().service.clone();
        let parsed: Result<AccountFormInput, _> = serde_json::from_str(&account_json.to_string());
        match parsed {
            Ok(form) => {
                let cfg = form.into_config();
                let sec_str = secret.to_string();
                let sec_opt = if sec_str.is_empty() {
                    None
                } else {
                    Some(sec_str.as_str())
                };
                match svc.add_or_update_account(cfg, sec_opt) {
                    Ok(saved) => {
                        self.as_mut()
                            .set_selected_account_id(QString::from(saved.id.as_str()));
                        self.as_mut().refresh_all();
                        self.as_mut().toast_message(
                            QString::from(format!("Saved account {}", saved.email).as_str()),
                            false,
                        );
                        self.as_mut().sync_current_account();
                        true
                    }
                    Err(e) => {
                        self.as_mut()
                            .toast_message(QString::from(e.to_string().as_str()), true);
                        false
                    }
                }
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(format!("Invalid account data: {e}").as_str()), true);
                false
            }
        }
    }

    pub fn delete_account(mut self: Pin<&mut Self>, account_id: QString) {
        let svc = self.rust().service.clone();
        let id = account_id.to_string();
        match svc.delete_account(&id) {
            Ok(()) => {
                if self.selected_account_id().to_string() == id {
                    self.as_mut().set_selected_account_id(QString::from(""));
                }
                self.as_mut().refresh_all();
                self.as_mut()
                    .toast_message(QString::from("Account removed"), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn test_account_json(self: Pin<&mut Self>, account_json: QString, secret: QString) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();
        let json_str = account_json.to_string();
        let sec_str = secret.to_string();

        rt.spawn(async move {
            let outcome = match serde_json::from_str::<AccountFormInput>(&json_str) {
                Ok(form) => {
                    let cfg = form.into_config();
                    let sec_opt = if sec_str.is_empty() {
                        None
                    } else {
                        Some(sec_str.as_str())
                    };
                    svc.test_account_connection(&cfg, sec_opt).await
                }
                Err(e) => Err(tenebraemail_core::MailError::Validation(e.to_string())),
            };

            let _ = qt_thread.queue(move |mut qobj| match outcome {
                Ok(msg) => qobj
                    .as_mut()
                    .connection_test_result(true, QString::from(msg.as_str())),
                Err(e) => qobj
                    .as_mut()
                    .connection_test_result(false, QString::from(e.to_string().as_str())),
            });
        });
    }

    // --- Composer ---

    pub fn prepare_compose(
        mut self: Pin<&mut Self>,
        mode: QString,
        account_id: QString,
        original_message_id: QString,
    ) {
        let svc = self.rust().service.clone();
        let cm = match mode.to_string().to_ascii_lowercase().as_str() {
            "reply" => ComposeMode::Reply,
            "reply_all" | "replyall" => ComposeMode::ReplyAll,
            "forward" | "fwd" => ComposeMode::Forward,
            _ => ComposeMode::New,
        };
        let acct_str = account_id.to_string();
        let acct_opt = if acct_str.is_empty() || acct_str == LOCAL_WELCOME_ACCOUNT_ID {
            None
        } else {
            Some(acct_str.as_str())
        };
        let orig_str = original_message_id.to_string();
        let orig_opt = if orig_str.is_empty() {
            None
        } else {
            Some(orig_str.as_str())
        };

        match svc.prepare_compose(cm, acct_opt, orig_opt) {
            Ok(draft) => {
                if let Ok(j) = serde_json::to_string(&draft) {
                    self.as_mut().compose_ready(QString::from(j.as_str()));
                }
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn inspect_attachment_file(
        &self,
        file_url_or_path: QString,
        is_inline: bool,
    ) -> QString {
        let path = clean_local_path(&file_url_or_path.to_string());
        match self.rust().service.inspect_draft_attachment(&path, is_inline) {
            Ok(att) => QString::from(
                serde_json::to_string(&att)
                    .unwrap_or_default()
                    .as_str(),
            ),
            Err(_) => QString::from(""),
        }
    }

    pub fn check_attachment_reminder(&self, draft_json: QString) -> bool {
        serde_json::from_str::<DraftMessage>(&draft_json.to_string())
            .map(|d| self.rust().service.check_attachment_reminder(&d))
            .unwrap_or(false)
    }

    pub fn save_draft_json(mut self: Pin<&mut Self>, draft_json: QString) -> QString {
        let svc = self.rust().service.clone();
        match parse_draft_payload(&draft_json.to_string()) {
            Ok(draft) => match svc.save_draft(draft) {
                Ok(saved) => {
                    self.as_mut().refresh_drafts();
                    QString::from(saved.id.as_str())
                }
                Err(e) => {
                    self.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                    QString::from("")
                }
            },
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
                QString::from("")
            }
        }
    }

    pub fn delete_draft(mut self: Pin<&mut Self>, draft_id: QString) {
        let svc = self.rust().service.clone();
        if svc.delete_draft(&draft_id.to_string()).is_ok() {
            self.as_mut().refresh_drafts();
        }
    }

    pub fn send_draft_json(mut self: Pin<&mut Self>, draft_json: QString) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();
        let raw = draft_json.to_string();

        self.as_mut()
            .set_status_message(QString::from("Sending message over TLS…"));

        rt.spawn(async move {
            let outcome = match parse_draft_payload(&raw) {
                Ok(draft) => svc.send_draft(&draft).await,
                Err(e) => Err(e),
            };
            let _ = qt_thread.queue(move |mut qobj| match outcome {
                Ok(msg_id) => {
                    qobj.as_mut().set_status_message(QString::from("Message sent"));
                    qobj.as_mut().toast_message(QString::from("Message sent successfully"), false);
                    qobj.as_mut().message_sent_ok(QString::from(msg_id.as_str()));
                    qobj.as_mut().refresh_drafts();
                    qobj.as_mut().refresh_cache_stats();
                    let acct = qobj.selected_account_id().to_string();
                    qobj.as_mut().reload_folders(&acct);
                }
                Err(e) => {
                    let msg = e.to_string();
                    qobj.as_mut().set_status_message(QString::from("Send failed"));
                    qobj.as_mut().toast_message(QString::from(msg.as_str()), true);
                }
            });
        });
    }

    pub fn autocomplete_contacts(&self, prefix: QString) -> QString {
        let contacts = self
            .rust()
            .service
            .autocomplete_contacts(&prefix.to_string(), 8)
            .unwrap_or_default();
        QString::from(
            serde_json::to_string(&contacts)
                .unwrap_or_else(|_| "[]".into())
                .as_str(),
        )
    }

    pub fn convert_html_to_plain(&self, html: QString) -> QString {
        QString::from(html_to_plain_text(&html.to_string()).as_str())
    }

    // --- Cache & Settings ---

    pub fn check_cache_disk_space_json(&self, requested_max_mb: i64) -> QString {
        let svc = self.rust().service.clone();
        let check = svc.check_cache_disk_space(requested_max_mb.max(16) as u64);
        let json = serde_json::to_string(&check).unwrap_or_else(|_| "{}".to_string());
        QString::from(json.as_str())
    }

    pub fn apply_cache_max_mb(mut self: Pin<&mut Self>, max_mb: i64) {
        let svc = self.rust().service.clone();
        let requested = max_mb.max(16) as u64;
        let disk_check = svc.check_cache_disk_space(requested);
        match svc.set_cache_max_mb(requested) {
            Ok(stats) => {
                self.as_mut().refresh_cache_stats();
                if let Some(warn) = disk_check.warning_message {
                    self.as_mut()
                        .toast_message(QString::from(warn.as_str()), true);
                } else {
                    self.as_mut().toast_message(
                        QString::from(
                            format!(
                                "Encrypted cache limit updated to {} MiB",
                                stats.max_size_mb
                            )
                            .as_str(),
                        ),
                        false,
                    );
                }
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn compact_cache(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        match svc.compact_cache() {
            Ok(_) => {
                self.as_mut().refresh_cache_stats();
                self.as_mut()
                    .toast_message(QString::from("Encrypted cache compacted"), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn clear_cache(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        match svc.clear_cache() {
            Ok(_) => {
                self.as_mut().refresh_all();
                self.as_mut()
                    .toast_message(QString::from("Local encrypted cache cleared"), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn update_security_json(mut self: Pin<&mut Self>, security_json: QString) {
        let svc = self.rust().service.clone();
        match serde_json::from_str::<SecurityConfig>(&security_json.to_string()) {
            Ok(sec) => match svc.update_security_config(sec) {
                Ok(()) => {
                    self.as_mut().refresh_all();
                    self.as_mut()
                        .toast_message(QString::from("Security settings saved"), false);
                }
                Err(e) => {
                    self.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
            },
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(format!("Invalid security config: {e}").as_str()), true);
            }
        }
    }

    pub fn update_composer_config_json(mut self: Pin<&mut Self>, composer_json: QString) {
        let svc = self.rust().service.clone();
        match serde_json::from_str::<ComposerConfig>(&composer_json.to_string()) {
            Ok(comp) => match svc.update_composer_config(comp) {
                Ok(()) => {
                    self.as_mut().refresh_all();
                    self.as_mut()
                        .toast_message(QString::from("Composer preferences saved"), false);
                }
                Err(e) => {
                    self.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
            },
            Err(e) => {
                self.as_mut().toast_message(
                    QString::from(format!("Invalid composer config: {e}").as_str()),
                    true,
                );
            }
        }
    }

    // --- Themes & Layout ---

    fn refresh_appearance_state(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        let cfg = svc.config_snapshot();
        let themes = svc.list_themes();
        let active = svc.active_theme();
        let providers = svc.oauth_providers();
        apply_native_palette(&active);

        if let Ok(j) = serde_json::to_string(&cfg.appearance) {
            self.as_mut().set_appearance_json(QString::from(j.as_str()));
        }
        if let Ok(j) = serde_json::to_string(&cfg.window_state) {
            self.as_mut()
                .set_window_state_json(QString::from(j.as_str()));
        }
        if let Ok(j) = serde_json::to_string(&themes) {
            self.as_mut().set_themes_json(QString::from(j.as_str()));
        }
        if let Ok(j) = serde_json::to_string(&active) {
            self.as_mut()
                .set_active_theme_json(QString::from(j.as_str()));
        }
        if let Ok(j) = serde_json::to_string(&providers) {
            self.as_mut()
                .set_oauth_providers_json(QString::from(j.as_str()));
        }
    }

    pub fn apply_theme(mut self: Pin<&mut Self>, theme_id: QString) {
        let svc = self.rust().service.clone();
        match svc.set_theme(&theme_id.to_string()) {
            Ok(active) => {
                self.as_mut().refresh_appearance_state();
                self.as_mut().toast_message(
                    QString::from(format!("Applied theme: {}", active.name).as_str()),
                    false,
                );
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn apply_layout_mode(mut self: Pin<&mut Self>, layout_mode: QString) {
        let svc = self.rust().service.clone();
        let parsed = match layout_mode.to_string().as_str() {
            "horizontal_split" => LayoutMode::HorizontalSplit,
            "compact_two_pane" => LayoutMode::CompactTwoPane,
            _ => LayoutMode::ClassicThreeColumn,
        };
        match svc.set_layout_mode(parsed) {
            Ok(_) => {
                self.as_mut().refresh_appearance_state();
                let label = match parsed {
                    LayoutMode::ClassicThreeColumn => "Classic 3-Column",
                    LayoutMode::HorizontalSplit => "Horizontal Split",
                    LayoutMode::CompactTwoPane => "Compact Two-Pane",
                };
                self.as_mut().toast_message(
                    QString::from(format!("Switched layout to {label}").as_str()),
                    false,
                );
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn apply_reader_background(mut self: Pin<&mut Self>, mode: QString) {
        let svc = self.rust().service.clone();
        let parsed = match mode.to_string().as_str() {
            "light" => ReaderBackground::Light,
            "dark" => ReaderBackground::Dark,
            _ => ReaderBackground::Theme,
        };
        if svc.set_reader_background(parsed).is_ok() {
            self.as_mut().refresh_appearance_state();
        }
    }

    pub fn update_appearance_json(mut self: Pin<&mut Self>, appearance_json: QString) {
        let svc = self.rust().service.clone();
        match serde_json::from_str::<AppearanceConfig>(&appearance_json.to_string()) {
            Ok(appearance) => match svc.update_appearance_config(appearance) {
                Ok(active) => {
                    self.as_mut().refresh_appearance_state();
                    self.as_mut().toast_message(
                        QString::from(
                            format!("Appearance updated ({})", active.name).as_str(),
                        ),
                        false,
                    );
                }
                Err(e) => {
                    self.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
            },
            Err(e) => {
                self.as_mut().toast_message(
                    QString::from(format!("Invalid appearance settings: {e}").as_str()),
                    true,
                );
            }
        }
    }

    pub fn reload_themes(mut self: Pin<&mut Self>) {
        self.as_mut().refresh_appearance_state();
        self.as_mut().toast_message(
            QString::from("Rescanned built-in, KDE Plasma, and custom themes"),
            false,
        );
    }

    pub fn save_window_state_json(mut self: Pin<&mut Self>, state_json: QString) {
        let svc = self.rust().service.clone();
        if let Ok(state) = serde_json::from_str::<WindowStateConfig>(&state_json.to_string()) {
            let clamped = state.clamped();
            if svc.update_window_state(clamped.clone()).is_ok() {
                if let Ok(j) = serde_json::to_string(&clamped) {
                    self.as_mut()
                        .set_window_state_json(QString::from(j.as_str()));
                }
            }
        }
    }

    // --- Web Authorization (OAuth 2.0 + PKCE) ---

    pub fn start_web_auth(mut self: Pin<&mut Self>, request_json: QString) {
        // Cancel any previous pending web authorization attempt.
        self.as_mut().cancel_web_auth();

        let req: WebAuthRequest = match serde_json::from_str(&request_json.to_string()) {
            Ok(r) => r,
            Err(e) => {
                self.as_mut().web_auth_completed(
                    false,
                    QString::from(""),
                    QString::from(format!("Invalid web auth request: {e}").as_str()),
                );
                return;
            }
        };

        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let abort_slot = self.rust().web_auth_abort.clone();
        let qt_thread = self.qt_thread();
        let strict_tls = svc.config_snapshot().security.strict_tls;

        self.as_mut().set_web_auth_in_progress(true);
        self.as_mut().set_web_auth_url(QString::from(""));

        let handle = rt.spawn(async move {
            match oauth2::start_web_authorization(req).await {
                Ok(pending) => {
                    let auth_url = pending.authorize_url.clone();
                    let _ = oauth2::open_in_system_browser(&auth_url);

                    let url_for_ui = auth_url.clone();
                    let _ = qt_thread.queue(move |mut qobj| {
                        qobj.as_mut()
                            .set_web_auth_url(QString::from(url_for_ui.as_str()));
                        qobj.as_mut()
                            .web_auth_started(QString::from(url_for_ui.as_str()));
                    });

                    let exchanged = pending
                        .wait_and_exchange(strict_tls, Duration::from_secs(180))
                        .await;

                    let _ = qt_thread.queue(move |mut qobj| {
                        qobj.as_mut().set_web_auth_in_progress(false);
                        match exchanged {
                            Ok(bundle) => {
                                let json = serde_json::to_string(&bundle).unwrap_or_default();
                                let msg = format!(
                                    "Web authorization succeeded for {} (tokens stored securely in OS Keyring)",
                                    bundle.provider_id
                                );
                                qobj.as_mut().web_auth_completed(
                                    true,
                                    QString::from(json.as_str()),
                                    QString::from(msg.as_str()),
                                );
                            }
                            Err(e) => {
                                let err = e.to_string();
                                qobj.as_mut().web_auth_completed(
                                    false,
                                    QString::from(""),
                                    QString::from(err.as_str()),
                                );
                            }
                        }
                    });
                }
                Err(e) => {
                    let err = e.to_string();
                    let _ = qt_thread.queue(move |mut qobj| {
                        qobj.as_mut().set_web_auth_in_progress(false);
                        qobj.as_mut().web_auth_completed(
                            false,
                            QString::from(""),
                            QString::from(err.as_str()),
                        );
                    });
                }
            }
        });

        if let Ok(mut guard) = abort_slot.lock() {
            *guard = Some(handle.abort_handle());
        }
    }

    pub fn cancel_web_auth(mut self: Pin<&mut Self>) {
        if let Ok(mut guard) = self.rust().web_auth_abort.lock() {
            if let Some(handle) = guard.take() {
                handle.abort();
            }
        }
        if *self.web_auth_in_progress() {
            self.as_mut().set_web_auth_in_progress(false);
            self.as_mut().set_web_auth_url(QString::from(""));
            self.as_mut().web_auth_completed(
                false,
                QString::from(""),
                QString::from("Web authorization cancelled"),
            );
        }
    }
}

fn parse_draft_payload(raw: &str) -> tenebraemail_core::Result<DraftMessage> {
    if let Ok(draft) = serde_json::from_str::<DraftMessage>(raw) {
        return Ok(draft);
    }
    // Flexible QML form JSON fallback
    let v: serde_json::Value = serde_json::from_str(raw)?;
    let split_list = |key: &str| -> Vec<String> {
        if let Some(arr) = v[key].as_array() {
            arr.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        } else if let Some(s) = v[key].as_str() {
            s.split([',', ';'])
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        } else {
            Vec::new()
        }
    };

    let priority = match v["priority"].as_str().unwrap_or("normal") {
        "high" => MessagePriority::High,
        "low" => MessagePriority::Low,
        _ => MessagePriority::Normal,
    };

    let attachments = serde_json::from_value(v["attachments"].clone()).unwrap_or_default();

    Ok(DraftMessage {
        id: v["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        account_id: v["account_id"].as_str().unwrap_or_default().to_string(),
        from: None,
        to: split_list("to"),
        cc: split_list("cc"),
        bcc: split_list("bcc"),
        reply_to: v["reply_to"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        subject: v["subject"].as_str().unwrap_or_default().to_string(),
        is_html: v["is_html"].as_bool().unwrap_or(true),
        html_body: v["html_body"].as_str().unwrap_or_default().to_string(),
        plain_body: v["plain_body"].as_str().unwrap_or_default().to_string(),
        attachments,
        priority,
        request_read_receipt: v["request_read_receipt"].as_bool().unwrap_or(false),
        in_reply_to: v["in_reply_to"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        references: v["references"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        updated_at: chrono::Utc::now(),
    })
}
