use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::CString;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tenebraemail_core::composer::ComposeMode;
use tenebraemail_core::config::{
    AccountConfig, AppearanceConfig, ComposerConfig, SecurityConfig, WindowStateConfig,
};
use tenebraemail_core::models::{
    AuthMethod, DraftMessage, Folder, FolderRole, IncomingProtocol, LayoutMode, MessageEnvelope,
    MessageFlags, MessagePriority, ReaderBackground, ThemeDefinition, TlsMode,
};
use tenebraemail_core::protocols::oauth2::{self, WebAuthRequest};
use tenebraemail_core::sanitize::html_to_plain_text;
use tenebraemail_core::service::LOCAL_WELCOME_ACCOUNT_ID;
use tenebraemail_core::MailService;

unsafe extern "C" {
    fn tenebrae_send_kde_notification(title: *const std::ffi::c_char, body: *const std::ffi::c_char);
    fn tenebrae_open_external_url(url: *const std::ffi::c_char) -> bool;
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

#[derive(PartialEq, Eq)]
struct PaletteCacheKey {
    follow_system: bool,
    window_bg: String,
    view_bg: String,
    alternate_bg: String,
    text: String,
    muted_text: String,
    accent: String,
    accent_text: String,
}

static LAST_APPLIED_PALETTE: OnceLock<Mutex<Option<PaletteCacheKey>>> = OnceLock::new();

fn apply_native_palette(theme: &ThemeDefinition, force: bool) {
    let key = PaletteCacheKey {
        follow_system: theme.follow_system,
        window_bg: theme.window_bg.clone(),
        view_bg: theme.view_bg.clone(),
        alternate_bg: theme.alternate_bg.clone(),
        text: theme.text.clone(),
        muted_text: theme.muted_text.clone(),
        accent: theme.accent.clone(),
        accent_text: theme.accent_text.clone(),
    };
    let cache = LAST_APPLIED_PALETTE.get_or_init(|| Mutex::new(None));
    if !force {
        if let Ok(guard) = cache.lock() {
            if guard.as_ref() == Some(&key) {
                return;
            }
        }
    }
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(key);
    }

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
        #[qproperty(QString, app_version)]
        #[qproperty(QString, keyring_backend)]
        #[qproperty(QString, cipher_name)]
        #[qproperty(QString, security_json)]
        #[qproperty(QString, composer_config_json)]
        #[qproperty(QString, appearance_json)]
        #[qproperty(QString, window_state_json)]
        #[qproperty(QString, shortcuts_json)]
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
        #[qproperty(bool, is_loading_more)]
        #[qproperty(bool, has_more_messages)]
        #[qproperty(bool, vault_locked)]
        #[qproperty(i64, pending_action_count)]
        #[qproperty(QString, pending_action_summary)]
        #[qproperty(bool, undo_banner_visible)]
        #[qproperty(QString, undo_banner_text)]
        #[qproperty(i64, undo_banner_duration_ms)]
        #[qproperty(i64, undo_banner_token)]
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
        fn load_more_messages(self: Pin<&mut MailController>);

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
        fn set_account_notifications_enabled(
            self: Pin<&mut MailController>,
            account_id: QString,
            enabled: bool,
        );

        #[qinvokable]
        fn set_all_notifications_enabled(self: Pin<&mut MailController>, enabled: bool);

        #[qinvokable]
        fn sync_account_aliases(self: Pin<&mut MailController>, account_id: QString);

        #[qinvokable]
        fn toggle_read(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn toggle_starred(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn toggle_pinned(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn delete_message(self: Pin<&mut MailController>, message_id: QString);

        #[qinvokable]
        fn delete_messages_json(self: Pin<&mut MailController>, message_ids_json: QString);

        #[qinvokable]
        fn move_messages_json(
            self: Pin<&mut MailController>,
            message_ids_json: QString,
            target_folder_id: QString,
        );

        #[qinvokable]
        fn mark_messages_spam_json(self: Pin<&mut MailController>, message_ids_json: QString);

        #[qinvokable]
        fn set_messages_read_json(
            self: Pin<&mut MailController>,
            message_ids_json: QString,
            seen: bool,
        );

        #[qinvokable]
        fn set_messages_starred_json(
            self: Pin<&mut MailController>,
            message_ids_json: QString,
            flagged: bool,
        );

        #[qinvokable]
        fn empty_trash(self: Pin<&mut MailController>, account_id: QString);

        #[qinvokable]
        fn clear_action_queue(self: Pin<&mut MailController>);

        #[qinvokable]
        fn undo_last_action(self: Pin<&mut MailController>);

        #[qinvokable]
        fn flush_staged_undo_actions_now(self: Pin<&mut MailController>);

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

        #[qinvokable]
        fn update_shortcuts_json(self: Pin<&mut MailController>, shortcuts_json: QString);

        #[qinvokable]
        fn reset_shortcuts(self: Pin<&mut MailController>);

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

        /// Opens an external URL only if it parses cleanly as `http`, `https`, or `mailto`.
        #[qinvokable]
        fn open_external_url(self: Pin<&mut MailController>, raw_url: QString);
    }

    impl cxx_qt::Threading for MailController {}
}

#[derive(Debug, Clone)]
enum PendingActionKind {
    DeleteMessages {
        /// `(message_id, folder_id, was_unread)`
        items: Vec<(String, String, bool)>,
        label: String,
    },
    MoveMessages {
        /// `(message_id, source_folder_id, was_unread)`
        items: Vec<(String, String, bool)>,
        target_folder_id: String,
        target_folder_name: String,
        label: String,
    },
    SetMessageFlags {
        message_id: String,
        folder_id: String,
        orig_seen: bool,
        flags: MessageFlags,
        label: String,
        notify_on_success: bool,
    },
    SetMessagesRead {
        /// `(message_id, folder_id, orig_seen, target_flags)`
        items: Vec<(String, String, bool, MessageFlags)>,
        seen: bool,
        label: String,
    },
    SetMessagesStarred {
        /// `(message_id, folder_id, orig_seen, target_flags)`
        items: Vec<(String, String, bool, MessageFlags)>,
        flagged: bool,
        label: String,
    },
    EmptyTrash {
        account_id: String,
        trash_folder_id: String,
        label: String,
    },
    SaveDraftRemote {
        draft_id: String,
        label: String,
        notify_on_success: bool,
    },
    DeleteDraftRemote {
        draft_id: String,
        label: String,
    },
    SendDraft {
        draft: DraftMessage,
        label: String,
    },
}

impl PendingActionKind {
    fn label(&self) -> &str {
        match self {
            Self::DeleteMessages { label, .. }
            | Self::MoveMessages { label, .. }
            | Self::SetMessageFlags { label, .. }
            | Self::SetMessagesRead { label, .. }
            | Self::SetMessagesStarred { label, .. }
            | Self::EmptyTrash { label, .. }
            | Self::SaveDraftRemote { label, .. }
            | Self::DeleteDraftRemote { label, .. }
            | Self::SendDraft { label, .. } => label,
        }
    }

    fn is_undoable(&self) -> bool {
        match self {
            Self::DeleteMessages { .. }
            | Self::MoveMessages { .. }
            | Self::EmptyTrash { .. }
            | Self::SendDraft { .. }
            | Self::SetMessagesRead { .. }
            | Self::SetMessagesStarred { .. } => true,
            Self::SetMessageFlags {
                notify_on_success, ..
            } => *notify_on_success,
            Self::SaveDraftRemote { .. } | Self::DeleteDraftRemote { .. } => false,
        }
    }

    fn undo_banner_label(&self) -> String {
        match self {
            Self::DeleteMessages { items, .. } => {
                if items.len() == 1 {
                    "Message deleted".to_string()
                } else {
                    format!("{} messages deleted", items.len())
                }
            }
            Self::MoveMessages {
                items,
                target_folder_name,
                ..
            } => {
                if items.len() == 1 {
                    format!("Moved message to {target_folder_name}")
                } else {
                    format!("Moved {} messages to {target_folder_name}", items.len())
                }
            }
            Self::EmptyTrash { .. } => "Emptying Trash…".to_string(),
            Self::SendDraft { draft, .. } => {
                let subj = draft.subject.trim();
                if !subj.is_empty() {
                    format!("Sending \"{}\"", truncate_label(subj, 38))
                } else if let Some(first_to) = draft.to.first().filter(|s| !s.trim().is_empty()) {
                    format!("Sending message to {}", truncate_label(first_to.trim(), 32))
                } else {
                    "Sending message…".to_string()
                }
            }
            Self::SetMessagesRead { items, seen, .. } => {
                if *seen {
                    format!("Marked {} message(s) as read", items.len())
                } else {
                    format!("Marked {} message(s) as unread", items.len())
                }
            }
            Self::SetMessagesStarred { items, flagged, .. } => {
                if *flagged {
                    format!("Starred {} message(s)", items.len())
                } else {
                    format!("Unstarred {} message(s)", items.len())
                }
            }
            _ => self.label().to_string(),
        }
    }

    fn references_delete(&self, message_id: &str) -> bool {
        match self {
            Self::DeleteMessages { items, .. } => items.iter().any(|(m, _, _)| m == message_id),
            _ => false,
        }
    }

    fn references_move(&self, message_id: &str) -> bool {
        match self {
            Self::MoveMessages { items, .. } => items.iter().any(|(m, _, _)| m == message_id),
            _ => false,
        }
    }

    fn references_flag(&self, message_id: &str) -> bool {
        match self {
            Self::SetMessageFlags { message_id: m, .. } => m == message_id,
            Self::SetMessagesRead { items, .. } | Self::SetMessagesStarred { items, .. } => {
                items.iter().any(|(m, _, _, _)| m == message_id)
            }
            _ => false,
        }
    }

    fn references_empty_trash(&self, folder_id: &str) -> bool {
        matches!(
            self,
            Self::EmptyTrash {
                trash_folder_id, ..
            } if trash_folder_id == folder_id
        )
    }
}

struct StagedUndoAction {
    token: i64,
    action: PendingActionKind,
    duration_ms: i64,
    timer_abort: Option<tokio::task::AbortHandle>,
}

#[derive(Clone, Default)]
struct PendingOverlaySnapshot {
    pending_deletes: HashMap<String, (String, bool)>,
    pending_moves: HashMap<String, (String, String, bool)>,
    pending_empty_folder_ids: HashSet<String>,
    pending_flag_overrides: HashMap<String, (String, bool, MessageFlags)>,
}

#[derive(Default)]
struct ActionQueueState {
    epoch: u64,
    next_undo_token: i64,
    /// Actions waiting in their undo grace period before committing to the server.
    staged: VecDeque<StagedUndoAction>,
    pending: VecDeque<PendingActionKind>,
    active: Option<PendingActionKind>,
    active_abort: Option<tokio::task::AbortHandle>,
    worker_running: bool,
    /// `message_id -> (folder_id, was_unread)` for all staged/queued/in-flight deletions.
    pending_deletes: HashMap<String, (String, bool)>,
    /// `message_id -> (src_folder_id, target_folder_id, was_unread)` for staged/queued/in-flight moves.
    pending_moves: HashMap<String, (String, String, bool)>,
    pending_empty_folder_ids: HashSet<String>,
    /// `message_id -> (folder_id, orig_seen, target_flags)` for staged/queued/in-flight flag updates.
    pending_flag_overrides: HashMap<String, (String, bool, MessageFlags)>,
}

impl ActionQueueState {
    fn snapshot(&self) -> PendingOverlaySnapshot {
        PendingOverlaySnapshot {
            pending_deletes: self.pending_deletes.clone(),
            pending_moves: self.pending_moves.clone(),
            pending_empty_folder_ids: self.pending_empty_folder_ids.clone(),
            pending_flag_overrides: self.pending_flag_overrides.clone(),
        }
    }

    fn total_count(&self) -> i64 {
        let active_n = if self.active.is_some() { 1 } else { 0 };
        (active_n + self.pending.len() + self.staged.len()) as i64
    }

    fn summary(&self) -> String {
        if let Some(ref act) = self.active {
            act.label().to_string()
        } else if let Some(front) = self.pending.front() {
            front.label().to_string()
        } else if let Some(front_staged) = self.staged.front() {
            front_staged.action.label().to_string()
        } else {
            String::new()
        }
    }

    fn latest_undo_banner(&self) -> (bool, String, i64, i64) {
        if let Some(last) = self.staged.back() {
            (
                true,
                last.action.undo_banner_label(),
                last.duration_ms,
                last.token,
            )
        } else {
            (false, String::new(), 0, 0)
        }
    }

    fn any_remaining_references_delete(&self, message_id: &str) -> bool {
        self.active
            .as_ref()
            .map(|a| a.references_delete(message_id))
            .unwrap_or(false)
            || self.pending.iter().any(|a| a.references_delete(message_id))
            || self
                .staged
                .iter()
                .any(|s| s.action.references_delete(message_id))
    }

    fn any_remaining_references_move(&self, message_id: &str) -> bool {
        self.active
            .as_ref()
            .map(|a| a.references_move(message_id))
            .unwrap_or(false)
            || self.pending.iter().any(|a| a.references_move(message_id))
            || self
                .staged
                .iter()
                .any(|s| s.action.references_move(message_id))
    }

    fn any_remaining_references_flag(&self, message_id: &str) -> bool {
        self.active
            .as_ref()
            .map(|a| a.references_flag(message_id))
            .unwrap_or(false)
            || self.pending.iter().any(|a| a.references_flag(message_id))
            || self
                .staged
                .iter()
                .any(|s| s.action.references_flag(message_id))
    }

    fn any_remaining_references_empty_trash(&self, folder_id: &str) -> bool {
        self.active
            .as_ref()
            .map(|a| a.references_empty_trash(folder_id))
            .unwrap_or(false)
            || self
                .pending
                .iter()
                .any(|a| a.references_empty_trash(folder_id))
            || self
                .staged
                .iter()
                .any(|s| s.action.references_empty_trash(folder_id))
    }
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
    app_version: QString,
    keyring_backend: QString,
    cipher_name: QString,
    security_json: QString,
    composer_config_json: QString,
    appearance_json: QString,
    window_state_json: QString,
    shortcuts_json: QString,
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
    is_loading_more: bool,
    has_more_messages: bool,
    vault_locked: bool,
    pending_action_count: i64,
    pending_action_summary: QString,
    undo_banner_visible: bool,
    undo_banner_text: QString,
    undo_banner_duration_ms: i64,
    undo_banner_token: i64,

    service: Arc<MailService>,
    runtime: Arc<tokio::runtime::Runtime>,
    web_auth_abort: Arc<Mutex<Option<tokio::task::AbortHandle>>>,
    action_queue: Arc<Mutex<ActionQueueState>>,
    folders_with_new_mail: Arc<Mutex<HashSet<String>>>,
    remote_images_allowed_for_message: Option<String>,
    view_reload_gen: Arc<AtomicU64>,
    loaded_message_limit: u32,
    loaded_message_count: usize,
}

impl Default for MailControllerRust {
    fn default() -> Self {
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(4)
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
        apply_native_palette(&active_theme, true);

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
            app_version: QString::from(env!("CARGO_PKG_VERSION")),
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
            shortcuts_json: QString::from(
                serde_json::to_string(&cfg.shortcuts).unwrap_or_else(|_| "{}".into()).as_str(),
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
            is_loading_more: false,
            has_more_messages: false,
            vault_locked,
            pending_action_count: 0,
            pending_action_summary: QString::from(""),
            undo_banner_visible: false,
            undo_banner_text: QString::from(""),
            undo_banner_duration_ms: 5000,
            undo_banner_token: 0,
            service,
            runtime,
            web_auth_abort: Arc::new(Mutex::new(None)),
            action_queue: Arc::new(Mutex::new(ActionQueueState::default())),
            folders_with_new_mail: Arc::new(Mutex::new(HashSet::new())),
            remote_images_allowed_for_message: None,
            view_reload_gen: Arc::new(AtomicU64::new(0)),
            loaded_message_limit: 100,
            loaded_message_count: 0,
        }
    }
}

const INITIAL_MESSAGE_PAGE_SIZE: u32 = 100;
const LOAD_MORE_PAGE_SIZE: u32 = 50;

fn compute_has_more(
    svc: &MailService,
    account_id: &str,
    folder_id: &str,
    loaded_count: usize,
) -> bool {
    if account_id.is_empty() || folder_id.is_empty() || loaded_count == 0 {
        return false;
    }
    let cached_total = svc
        .count_folder_messages(account_id, folder_id)
        .unwrap_or(0) as usize;
    if cached_total > loaded_count {
        return true;
    }
    if account_id == LOCAL_WELCOME_ACCOUNT_ID {
        return false;
    }
    let cfg = svc.config_snapshot();
    let Some(acct) = cfg.find_account(account_id) else {
        return false;
    };
    if acct.incoming_protocol == IncomingProtocol::Pop3 {
        return false;
    }
    if let Ok(folders) = svc.list_folders(account_id) {
        if let Some(f) = folders.iter().find(|f| f.id == folder_id) {
            if f.total_count > 0 {
                return (f.total_count as usize) > loaded_count;
            }
        }
    }
    true
}

fn apply_pending_folder_deltas(folders: &mut [Folder], snap: &PendingOverlaySnapshot) {
    if snap.pending_empty_folder_ids.is_empty()
        && snap.pending_deletes.is_empty()
        && snap.pending_moves.is_empty()
        && snap.pending_flag_overrides.is_empty()
    {
        return;
    }
    let is_gmail = folders.iter().any(|f| {
        let p = f.remote_path.to_ascii_lowercase();
        p.starts_with("[gmail]/") || p.starts_with("[google mail]/")
    });
    let trash_id = folders
        .iter()
        .find(|f| f.role == FolderRole::Trash)
        .map(|f| f.id.clone());
    let all_mail_id = if is_gmail {
        folders
            .iter()
            .find(|f| {
                f.selectable
                    && (f.role == FolderRole::Archive
                        || f.remote_path.to_ascii_lowercase().contains("all mail")
                        || f.remote_path.to_ascii_lowercase().contains("todos"))
            })
            .map(|f| f.id.clone())
    } else {
        None
    };

    let mut total_deltas: HashMap<String, i64> = HashMap::new();
    let mut unread_deltas: HashMap<String, i64> = HashMap::new();

    for (fld_id, was_unread) in snap.pending_deletes.values() {
        *total_deltas.entry(fld_id.clone()).or_insert(0) -= 1;
        if *was_unread {
            *unread_deltas.entry(fld_id.clone()).or_insert(0) -= 1;
        }
        // On Gmail, moving messages to Trash also removes them from [Gmail]/All Mail.
        if let Some(ref am_id) = all_mail_id {
            if am_id != fld_id && trash_id.as_deref() != Some(fld_id.as_str()) {
                *total_deltas.entry(am_id.clone()).or_insert(0) -= 1;
                if *was_unread {
                    *unread_deltas.entry(am_id.clone()).or_insert(0) -= 1;
                }
            }
        }
    }

    for (src_id, dst_id, was_unread) in snap.pending_moves.values() {
        *total_deltas.entry(src_id.clone()).or_insert(0) -= 1;
        *total_deltas.entry(dst_id.clone()).or_insert(0) += 1;
        if *was_unread {
            *unread_deltas.entry(src_id.clone()).or_insert(0) -= 1;
            *unread_deltas.entry(dst_id.clone()).or_insert(0) += 1;
        }
    }

    for (mid, (fld_id, orig_seen, target_flags)) in &snap.pending_flag_overrides {
        if snap.pending_deletes.contains_key(mid) || snap.pending_moves.contains_key(mid) {
            continue;
        }
        let delta = match (*orig_seen, target_flags.seen) {
            (false, true) => -1,
            (true, false) => 1,
            _ => 0,
        };
        if delta != 0 {
            *unread_deltas.entry(fld_id.clone()).or_insert(0) += delta;
            if let Some(ref am_id) = all_mail_id {
                if am_id != fld_id && trash_id.as_deref() != Some(fld_id.as_str()) {
                    *unread_deltas.entry(am_id.clone()).or_insert(0) += delta;
                }
            }
        }
    }

    for f in folders.iter_mut() {
        if snap.pending_empty_folder_ids.contains(&f.id) {
            f.unread_count = 0;
            f.total_count = 0;
            continue;
        }
        let t_delta = total_deltas.get(&f.id).copied().unwrap_or(0);
        let u_delta = unread_deltas.get(&f.id).copied().unwrap_or(0);
        if t_delta != 0 || u_delta != 0 {
            let next_total = (f.total_count as i64 + t_delta).max(0) as u32;
            let next_unread = (f.unread_count as i64 + u_delta)
                .max(0)
                .min(next_total as i64) as u32;
            f.total_count = next_total;
            f.unread_count = next_unread;
        }
    }
}

fn apply_new_mail_flags(folders: &mut [Folder], new_mail: &mut HashSet<String>) {
    for f in folders.iter_mut() {
        if f.unread_count == 0 || !f.allows_notifications() {
            new_mail.remove(&f.id);
            f.has_new_messages = false;
        } else {
            f.has_new_messages = new_mail.contains(&f.id);
        }
    }
}

fn pick_next_folder(folders: &[Folder], cur_folder: &str, saved_folder: Option<&str>) -> String {
    if folders.iter().any(|f| f.id == cur_folder && f.selectable) {
        return cur_folder.to_string();
    }
    if let Some(last_f) = saved_folder {
        if folders.iter().any(|f| f.id == last_f && f.selectable) {
            return last_f.to_string();
        }
    }
    folders
        .iter()
        .find(|f| f.role == FolderRole::Inbox && f.selectable)
        .or_else(|| folders.iter().find(|f| f.selectable))
        .map(|f| f.id.clone())
        .unwrap_or_default()
}

fn apply_pending_message_overlays(
    msgs: &mut Vec<MessageEnvelope>,
    snap: &PendingOverlaySnapshot,
) {
    if !snap.pending_deletes.is_empty()
        || !snap.pending_moves.is_empty()
        || !snap.pending_empty_folder_ids.is_empty()
    {
        msgs.retain(|m| {
            !snap.pending_deletes.contains_key(&m.id)
                && !snap.pending_empty_folder_ids.contains(&m.folder_id)
                && !snap
                    .pending_moves
                    .get(&m.id)
                    .map(|(src, _, _)| src == &m.folder_id)
                    .unwrap_or(false)
        });
    }
    if !snap.pending_flag_overrides.is_empty() {
        for m in msgs.iter_mut() {
            if let Some((_, _, ov)) = snap.pending_flag_overrides.get(&m.id) {
                m.flags = *ov;
            }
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
    #[serde(default = "default_true")]
    notifications_enabled: bool,
    #[serde(default)]
    aliases: Vec<tenebraemail_core::AccountAlias>,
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
            notifications_enabled: self.notifications_enabled,
            aliases: self
                .aliases
                .into_iter()
                .filter(|a| !a.email.trim().is_empty() && a.email.contains('@'))
                .collect(),
        }
    }
}

fn truncate_label(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "(No Subject)".to_string();
    }
    let mut chars = trimmed.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn clean_local_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed.starts_with("file:") {
        if let Ok(parsed) = url::Url::parse(trimmed) {
            if let Ok(path) = parsed.to_file_path() {
                return path;
            }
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
        if let Ok(j) = serde_json::to_string(&cfg.shortcuts) {
            self.as_mut().set_shortcuts_json(QString::from(j.as_str()));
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
        self.rust().view_reload_gen.fetch_add(1, Ordering::SeqCst);
        let svc = self.rust().service.clone();
        match svc.list_folders(account_id) {
            Ok(mut folders) => {
                // Apply optimistic pending delete/move/empty/flag deltas so folder unread & total
                // counts stay immediately accurate while queued remote actions commit.
                let snap = self
                    .rust()
                    .action_queue
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .snapshot();
                apply_pending_folder_deltas(&mut folders, &snap);
                {
                    let mut new_mail = self
                        .rust()
                        .folders_with_new_mail
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    apply_new_mail_flags(&mut folders, &mut new_mail);
                }

                if let Ok(j) = serde_json::to_string(&folders) {
                    self.as_mut().set_folders_json(QString::from(j.as_str()));
                }
                let cur_folder = self.selected_folder_id().to_string();
                let saved_folder = svc.config_snapshot().window_state.last_folder_id;
                let next_folder =
                    pick_next_folder(&folders, &cur_folder, saved_folder.as_deref());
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

    /// Clears the "new mail" highlight on `folder_id` (e.g. when the user visits or interacts
    /// with it) and immediately updates `folders_json` in place without reloading messages.
    fn clear_folder_new_mail(mut self: Pin<&mut Self>, folder_id: &str) {
        if folder_id.is_empty() {
            return;
        }
        let removed = {
            let mut set = self
                .rust()
                .folders_with_new_mail
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            set.remove(folder_id)
        };
        if !removed {
            return;
        }
        let current_json = self.folders_json().to_string();
        if let Ok(mut folders) = serde_json::from_str::<Vec<Folder>>(&current_json) {
            let mut changed = false;
            for f in folders.iter_mut() {
                if f.id == folder_id && f.has_new_messages {
                    f.has_new_messages = false;
                    changed = true;
                }
            }
            if changed {
                if let Ok(j) = serde_json::to_string(&folders) {
                    self.as_mut().set_folders_json(QString::from(j.as_str()));
                }
            }
        }
    }

    fn reload_messages(mut self: Pin<&mut Self>, account_id: &str, folder_id: &str) {
        let svc = self.rust().service.clone();
        let query = self.search_query().to_string();
        let is_search = !query.trim().is_empty();
        let limit = self.rust().loaded_message_limit.max(INITIAL_MESSAGE_PAGE_SIZE);
        let res = if is_search {
            svc.search_messages(Some(account_id), &query, 200)
        } else if folder_id.is_empty() {
            Ok(Vec::new())
        } else {
            svc.list_messages(account_id, folder_id, limit, 0)
        };

        match res {
            Ok(mut msgs) => {
                let raw_count = msgs.len();
                // Apply optimistic pending delete/move/empty/flag state so UI responds immediately
                // while queued actions commit to the remote server.
                let snap = self
                    .rust()
                    .action_queue
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .snapshot();
                apply_pending_message_overlays(&mut msgs, &snap);

                self.as_mut().rust_mut().loaded_message_count = raw_count;
                let has_more = if is_search {
                    false
                } else {
                    compute_has_more(&svc, account_id, folder_id, raw_count)
                };
                self.as_mut().set_has_more_messages(has_more);

                if let Ok(j) = serde_json::to_string(&msgs) {
                    self.as_mut().set_messages_json(QString::from(j.as_str()));
                }
                let cur_msg = self.selected_message_id().to_string();
                if cur_msg.is_empty() || !msgs.iter().any(|m| m.id == cur_msg) {
                    if let Some(first) = msgs.first() {
                        let fid = first.id.clone();
                        self.as_mut().load_message_detail(&fid, false);
                    } else {
                        self.as_mut().rust_mut().remote_images_allowed_for_message = None;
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
        let (is_pending_del, flag_override) = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            (
                q.pending_deletes.contains_key(message_id),
                q.pending_flag_overrides
                    .get(message_id)
                    .map(|(_, _, f)| *f),
            )
        };
        if is_pending_del {
            self.as_mut().rust_mut().remote_images_allowed_for_message = None;
            self.as_mut().set_selected_message_id(QString::from(""));
            self.as_mut().set_current_message_json(QString::from(""));
            return;
        }

        let prev_id = self.selected_message_id().to_string();
        let effective_allow_remote_images = if allow_remote_images {
            self.as_mut().rust_mut().remote_images_allowed_for_message =
                Some(message_id.to_string());
            true
        } else if prev_id == message_id {
            self.rust()
                .remote_images_allowed_for_message
                .as_deref()
                == Some(message_id)
        } else {
            self.as_mut().rust_mut().remote_images_allowed_for_message = None;
            false
        };

        let svc = self.rust().service.clone();
        self.as_mut()
            .set_selected_message_id(QString::from(message_id));
        match svc.get_message_detail(message_id, effective_allow_remote_images) {
            Ok(Some(mut detail)) => {
                let db_seen = detail.envelope.flags.seen;
                if let Some(ov) = flag_override {
                    detail.envelope.flags = ov;
                }
                let was_unread = !detail.envelope.flags.seen;
                if was_unread {
                    detail.envelope.flags.seen = true;
                }
                if let Ok(j) = serde_json::to_string(&detail) {
                    self.as_mut()
                        .set_current_message_json(QString::from(j.as_str()));
                }
                // Automatically mark message as read via the immediate FIFO action queue.
                if was_unread {
                    let subj = detail.envelope.subject.clone();
                    let label = format!("Marking \"{}\" as read", truncate_label(&subj, 36));
                    self.as_mut().enqueue_action(PendingActionKind::SetMessageFlags {
                        message_id: message_id.to_string(),
                        folder_id: detail.envelope.folder_id.clone(),
                        orig_seen: db_seen,
                        flags: detail.envelope.flags,
                        label,
                        notify_on_success: false,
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
        let req_gen = self.rust().view_reload_gen.fetch_add(1, Ordering::SeqCst) + 1;
        self.as_mut().rust_mut().remote_images_allowed_for_message = None;
        self.as_mut().rust_mut().loaded_message_limit = INITIAL_MESSAGE_PAGE_SIZE;
        self.as_mut().rust_mut().loaded_message_count = 0;
        self.as_mut().set_is_loading_more(false);
        self.as_mut().set_has_more_messages(false);
        self.as_mut().set_selected_account_id(account_id);
        self.as_mut().set_search_query(QString::from(""));
        self.as_mut().set_selected_folder_id(QString::from(""));
        self.as_mut().set_selected_message_id(QString::from(""));

        // Perform cache reads, decryption, and HTML sanitization off the Qt UI thread so
        // switching accounts never freezes the GUI even while another account is syncing.
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let queue = self.rust().action_queue.clone();
        let new_mail_folders = self.rust().folders_with_new_mail.clone();
        let reload_gen = self.rust().view_reload_gen.clone();
        let qt_thread = self.qt_thread();

        rt.spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || {
                let mut folders = svc.list_folders(&acct)?;
                let snap = queue.lock().unwrap_or_else(|e| e.into_inner()).snapshot();
                apply_pending_folder_deltas(&mut folders, &snap);
                let saved_folder = svc.config_snapshot().window_state.last_folder_id;
                let next_folder = pick_next_folder(&folders, "", saved_folder.as_deref());
                let mut msgs = if next_folder.is_empty() {
                    Vec::new()
                } else {
                    svc.list_messages(&acct, &next_folder, INITIAL_MESSAGE_PAGE_SIZE, 0)?
                };
                let raw_count = msgs.len();
                let has_more = compute_has_more(&svc, &acct, &next_folder, raw_count);
                apply_pending_message_overlays(&mut msgs, &snap);

                let first_detail = if let Some(first) = msgs.first_mut() {
                    if let Ok(Some(mut detail)) = svc.get_message_detail(&first.id, false) {
                        let db_seen = detail.envelope.flags.seen;
                        if let Some((_, _, ov)) = snap.pending_flag_overrides.get(&first.id) {
                            detail.envelope.flags = *ov;
                        }
                        let was_unread = !detail.envelope.flags.seen;
                        if was_unread {
                            detail.envelope.flags.seen = true;
                            first.flags.seen = true;
                            if let Some(f) = folders.iter_mut().find(|f| f.id == next_folder) {
                                f.unread_count = f.unread_count.saturating_sub(1);
                            }
                        }
                        let detail_json =
                            serde_json::to_string(&detail).unwrap_or_else(|_| String::new());
                        Some((
                            first.id.clone(),
                            detail_json,
                            was_unread,
                            db_seen,
                            detail.envelope.folder_id.clone(),
                            detail.envelope.subject.clone(),
                            detail.envelope.flags,
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                };

                {
                    let mut nm = new_mail_folders.lock().unwrap_or_else(|e| e.into_inner());
                    apply_new_mail_flags(&mut folders, &mut nm);
                }

                let folders_json = serde_json::to_string(&folders).unwrap_or_else(|_| "[]".into());
                let msgs_json = serde_json::to_string(&msgs).unwrap_or_else(|_| "[]".into());

                Ok::<_, tenebraemail_core::MailError>((
                    folders_json,
                    next_folder,
                    msgs_json,
                    raw_count,
                    has_more,
                    first_detail,
                ))
            })
            .await;

            let _ = qt_thread.queue(move |mut qobj| {
                if reload_gen.load(Ordering::SeqCst) != req_gen {
                    return;
                }
                match loaded {
                    Ok(Ok((folders_json, next_folder, msgs_json, raw_count, has_more, first_detail))) => {
                        qobj.as_mut().rust_mut().loaded_message_count = raw_count;
                        qobj.as_mut().set_has_more_messages(has_more);
                        qobj.as_mut()
                            .set_folders_json(QString::from(folders_json.as_str()));
                        qobj.as_mut()
                            .set_selected_folder_id(QString::from(next_folder.as_str()));
                        qobj.as_mut()
                            .set_messages_json(QString::from(msgs_json.as_str()));
                        if let Some((
                            fid,
                            detail_json,
                            was_unread,
                            db_seen,
                            folder_id,
                            subj,
                            flags,
                        )) = first_detail
                        {
                            qobj.as_mut()
                                .set_selected_message_id(QString::from(fid.as_str()));
                            qobj.as_mut()
                                .set_current_message_json(QString::from(detail_json.as_str()));
                            if was_unread {
                                let label = format!(
                                    "Marking \"{}\" as read",
                                    truncate_label(&subj, 36)
                                );
                                qobj.as_mut().enqueue_action_with_reload(
                                    PendingActionKind::SetMessageFlags {
                                        message_id: fid,
                                        folder_id,
                                        orig_seen: db_seen,
                                        flags,
                                        label,
                                        notify_on_success: false,
                                    },
                                    false,
                                );
                            }
                        } else {
                            qobj.as_mut().set_selected_message_id(QString::from(""));
                            qobj.as_mut().set_current_message_json(QString::from(""));
                        }
                    }
                    Ok(Err(e)) => {
                        qobj.as_mut()
                            .set_error_message(QString::from(e.to_string().as_str()));
                    }
                    Err(e) => {
                        qobj.as_mut().set_error_message(QString::from(
                            format!("Account load failed: {e}").as_str(),
                        ));
                    }
                }
            });
        });
    }

    pub fn select_folder(mut self: Pin<&mut Self>, folder_id: QString) {
        let acct = self.selected_account_id().to_string();
        let fld = folder_id.to_string();
        let prev_fld = self.selected_folder_id().to_string();
        let req_gen = self.rust().view_reload_gen.fetch_add(1, Ordering::SeqCst) + 1;
        if !prev_fld.is_empty() && prev_fld != fld {
            self.as_mut().clear_folder_new_mail(&prev_fld);
        }
        self.as_mut().clear_folder_new_mail(&fld);
        if fld != prev_fld {
            self.as_mut().rust_mut().remote_images_allowed_for_message = None;
        }
        self.as_mut().rust_mut().loaded_message_limit = INITIAL_MESSAGE_PAGE_SIZE;
        self.as_mut().rust_mut().loaded_message_count = 0;
        self.as_mut().set_is_loading_more(false);
        self.as_mut().set_has_more_messages(false);
        self.as_mut().set_selected_folder_id(folder_id);
        self.as_mut().set_search_query(QString::from(""));

        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let queue = self.rust().action_queue.clone();
        let reload_gen = self.rust().view_reload_gen.clone();
        let qt_thread = self.qt_thread();
        let acct_bg = acct.clone();
        let fld_bg = fld.clone();

        rt.spawn(async move {
            let loaded = tokio::task::spawn_blocking(move || {
                let mut msgs = if fld_bg.is_empty() {
                    Vec::new()
                } else {
                    svc.list_messages(&acct_bg, &fld_bg, INITIAL_MESSAGE_PAGE_SIZE, 0)?
                };
                let raw_count = msgs.len();
                let has_more = compute_has_more(&svc, &acct_bg, &fld_bg, raw_count);
                let snap = queue.lock().unwrap_or_else(|e| e.into_inner()).snapshot();
                apply_pending_message_overlays(&mut msgs, &snap);
                let is_empty = msgs.is_empty();
                let msgs_json = serde_json::to_string(&msgs).unwrap_or_else(|_| "[]".into());
                let first_detail = if let Some(first) = msgs.first() {
                    if let Ok(Some(mut detail)) = svc.get_message_detail(&first.id, false) {
                        let db_seen = detail.envelope.flags.seen;
                        if let Some((_, _, ov)) = snap.pending_flag_overrides.get(&first.id) {
                            detail.envelope.flags = *ov;
                        }
                        let was_unread = !detail.envelope.flags.seen;
                        if was_unread {
                            detail.envelope.flags.seen = true;
                        }
                        let detail_json =
                            serde_json::to_string(&detail).unwrap_or_else(|_| String::new());
                        Some((
                            first.id.clone(),
                            detail_json,
                            was_unread,
                            db_seen,
                            detail.envelope.folder_id.clone(),
                            detail.envelope.subject.clone(),
                            detail.envelope.flags,
                        ))
                    } else {
                        None
                    }
                } else {
                    None
                };
                Ok::<_, tenebraemail_core::MailError>((
                    msgs_json,
                    is_empty,
                    raw_count,
                    has_more,
                    first_detail,
                ))
            })
            .await;

            let _ = qt_thread.queue(move |mut qobj| {
                if reload_gen.load(Ordering::SeqCst) != req_gen {
                    return;
                }
                match loaded {
                    Ok(Ok((msgs_json, is_empty, raw_count, has_more, first_detail))) => {
                        qobj.as_mut().rust_mut().loaded_message_count = raw_count;
                        qobj.as_mut().set_has_more_messages(has_more);
                        qobj.as_mut()
                            .set_messages_json(QString::from(msgs_json.as_str()));
                        if let Some((
                            fid,
                            detail_json,
                            was_unread,
                            db_seen,
                            folder_id,
                            subj,
                            flags,
                        )) = first_detail
                        {
                            qobj.as_mut()
                                .set_selected_message_id(QString::from(fid.as_str()));
                            qobj.as_mut()
                                .set_current_message_json(QString::from(detail_json.as_str()));
                            if was_unread {
                                let label = format!(
                                    "Marking \"{}\" as read",
                                    truncate_label(&subj, 36)
                                );
                                qobj.as_mut().enqueue_action_with_reload(
                                    PendingActionKind::SetMessageFlags {
                                        message_id: fid,
                                        folder_id,
                                        orig_seen: db_seen,
                                        flags,
                                        label,
                                        notify_on_success: false,
                                    },
                                    false,
                                );
                            }
                        } else {
                            qobj.as_mut().set_selected_message_id(QString::from(""));
                            qobj.as_mut().set_current_message_json(QString::from(""));
                        }

                        // If this remote folder has no cached messages yet, fetch it on demand.
                        if is_empty
                            && !*qobj.is_syncing()
                            && !acct.is_empty()
                            && acct != LOCAL_WELCOME_ACCOUNT_ID
                            && !fld.is_empty()
                        {
                            let svc2 = qobj.rust().service.clone();
                            let rt2 = qobj.rust().runtime.clone();
                            let qt2 = qobj.qt_thread();
                            qobj.as_mut().set_is_syncing(true);
                            qobj.as_mut()
                                .set_status_message(QString::from("Syncing folder…"));

                            rt2.spawn(async move {
                                let res = svc2.sync_folder(&acct, &fld, 50).await;
                                let _ = qt2.queue(move |mut qobj| {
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
                                            qobj.as_mut().reload_folders(&cur_a);
                                        }
                                        Err(e) => {
                                            qobj.as_mut().set_status_message(QString::from(
                                                "Folder sync failed",
                                            ));
                                            qobj.as_mut().toast_message(
                                                QString::from(e.to_string().as_str()),
                                                true,
                                            );
                                        }
                                    }
                                });
                            });
                        }
                    }
                    Ok(Err(e)) => {
                        qobj.as_mut()
                            .set_error_message(QString::from(e.to_string().as_str()));
                    }
                    Err(e) => {
                        qobj.as_mut().set_error_message(QString::from(
                            format!("Folder load failed: {e}").as_str(),
                        ));
                    }
                }
            });
        });
    }

    pub fn select_message(
        mut self: Pin<&mut Self>,
        message_id: QString,
        allow_remote_images: bool,
    ) {
        let cur_fld = self.selected_folder_id().to_string();
        self.as_mut().clear_folder_new_mail(&cur_fld);
        let mid = message_id.to_string();
        if !allow_remote_images
            && mid == self.selected_message_id().to_string()
            && !self.current_message_json().to_string().is_empty()
        {
            return;
        }
        self.as_mut().load_message_detail(&mid, allow_remote_images);
    }

    /// Autoloads the next page of older messages when the user scrolls near the bottom of the
    /// message list: first serves any remaining older emails from the local encrypted cache,
    /// then fetches the next page from the remote IMAP/JMAP server off the UI thread.
    pub fn load_more_messages(mut self: Pin<&mut Self>) {
        if *self.is_loading_more() || !*self.has_more_messages() {
            return;
        }
        if !self.search_query().to_string().trim().is_empty() {
            return;
        }
        let acct = self.selected_account_id().to_string();
        let fld = self.selected_folder_id().to_string();
        if acct.is_empty() || fld.is_empty() {
            return;
        }

        let req_gen = self.rust().view_reload_gen.load(Ordering::SeqCst);
        let cur_loaded = self.rust().loaded_message_count;
        let cur_limit = self.rust().loaded_message_limit;
        let next_limit = (cur_loaded as u32)
            .saturating_add(LOAD_MORE_PAGE_SIZE)
            .max(cur_limit.saturating_add(LOAD_MORE_PAGE_SIZE));

        self.as_mut().set_is_loading_more(true);

        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let queue = self.rust().action_queue.clone();
        let reload_gen = self.rust().view_reload_gen.clone();
        let qt_thread = self.qt_thread();

        rt.spawn(async move {
            // Phase 1: check if local cache already holds more older messages beyond `cur_loaded`.
            let cached_total = {
                let svc_c = svc.clone();
                let acct_c = acct.clone();
                let fld_c = fld.clone();
                tokio::task::spawn_blocking(move || {
                    svc_c.count_folder_messages(&acct_c, &fld_c).unwrap_or(0) as usize
                })
                .await
                .unwrap_or(0)
            };

            let mut fetched_remote = false;
            let mut remote_has_more: Option<bool> = None;
            let mut remote_error: Option<String> = None;

            if cached_total <= cur_loaded {
                // Phase 2: fetch the next page of older messages from IMAP/JMAP server.
                match svc
                    .fetch_older_folder_messages(&acct, &fld, cur_loaded, LOAD_MORE_PAGE_SIZE as usize)
                    .await
                {
                    Ok((inserted, srv_more)) => {
                        fetched_remote = inserted > 0;
                        remote_has_more = Some(srv_more);
                    }
                    Err(e) => {
                        tracing::warn!("Failed loading older messages for {fld}: {e}");
                        remote_error = Some(e.to_string());
                        remote_has_more = Some(false);
                    }
                }
            }

            // Reload the expanded window from the WAL reader connection off the UI thread.
            let loaded = {
                let svc_r = svc.clone();
                let acct_r = acct.clone();
                let fld_r = fld.clone();
                let queue_r = queue.clone();
                tokio::task::spawn_blocking(move || {
                    let mut msgs = svc_r.list_messages(&acct_r, &fld_r, next_limit, 0)?;
                    let raw_count = msgs.len();
                    let snap = queue_r.lock().unwrap_or_else(|e| e.into_inner()).snapshot();
                    apply_pending_message_overlays(&mut msgs, &snap);
                    let msgs_json = serde_json::to_string(&msgs).unwrap_or_else(|_| "[]".into());
                    let cached_after = svc_r
                        .count_folder_messages(&acct_r, &fld_r)
                        .unwrap_or(0) as usize;
                    let has_more = match remote_has_more {
                        Some(srv_more) => srv_more || cached_after > raw_count,
                        None => compute_has_more(&svc_r, &acct_r, &fld_r, raw_count),
                    };
                    Ok::<_, tenebraemail_core::MailError>((msgs_json, raw_count, has_more))
                })
                .await
            };

            let _ = qt_thread.queue(move |mut qobj| {
                if reload_gen.load(Ordering::SeqCst) != req_gen {
                    return;
                }
                qobj.as_mut().set_is_loading_more(false);
                match loaded {
                    Ok(Ok((msgs_json, raw_count, has_more))) => {
                        qobj.as_mut().rust_mut().loaded_message_limit = next_limit;
                        qobj.as_mut().rust_mut().loaded_message_count = raw_count;
                        qobj.as_mut().set_has_more_messages(has_more);
                        qobj.as_mut()
                            .set_messages_json(QString::from(msgs_json.as_str()));
                        if fetched_remote {
                            qobj.as_mut().refresh_cache_stats();
                        }
                    }
                    Ok(Err(e)) => {
                        qobj.as_mut().set_has_more_messages(false);
                        qobj.as_mut()
                            .set_status_message(QString::from(format!("Load more failed: {e}").as_str()));
                    }
                    Err(e) => {
                        qobj.as_mut().set_has_more_messages(false);
                        qobj.as_mut()
                            .set_status_message(QString::from(format!("Load more failed: {e}").as_str()));
                    }
                }
                if let Some(err) = remote_error {
                    qobj.as_mut()
                        .set_status_message(QString::from(format!("Could not load older messages: {err}").as_str()));
                }
            });
        });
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
                Ok(rep) => tracing::info!(
                    "Account {acct} sync completed: {} newly cached, {} new notifiable",
                    rep.newly_cached_count,
                    rep.new_notifiable_count
                ),
                Err(e) => tracing::error!("Account {acct} sync failed: {e}"),
            }
            let synced_acct = acct.clone();
            let _ = qt_thread.queue(move |mut qobj| {
                qobj.as_mut().set_is_syncing(false);
                match res {
                    Ok(report) => {
                        if !report.folders_with_new_mail.is_empty() {
                            let mut nm = qobj
                                .rust()
                                .folders_with_new_mail
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            for fid in &report.folders_with_new_mail {
                                nm.insert(fid.clone());
                            }
                        }

                        let should_notify = qobj
                            .rust()
                            .service
                            .should_notify_for_account(&synced_acct);
                        let new_notif = report.new_notifiable_count;
                        let msg = if new_notif > 0 {
                            let m = if new_notif == 1 {
                                "1 new message".to_string()
                            } else {
                                format!("{new_notif} new messages")
                            };
                            if should_notify {
                                let acct_label = qobj
                                    .rust()
                                    .service
                                    .config_snapshot()
                                    .find_account(&synced_acct)
                                    .map(|a| {
                                        if a.display_name.trim().is_empty() {
                                            a.email.clone()
                                        } else {
                                            a.display_name.clone()
                                        }
                                    });
                                let title = match acct_label {
                                    Some(name) => format!("TenebraeMail — {name}"),
                                    None => "TenebraeMail — New Mail".to_string(),
                                };
                                let notif_body = match (
                                    new_notif,
                                    report.latest_notifiable_sender.as_deref(),
                                    report.latest_notifiable_subject.as_deref(),
                                ) {
                                    (1, Some(sender), Some(subj)) => {
                                        format!("{sender}\n{subj}")
                                    }
                                    (1, Some(sender), None) => format!("New message from {sender}"),
                                    (n, Some(sender), Some(subj)) if n > 1 => {
                                        format!("{n} new messages — {sender}: {subj}")
                                    }
                                    _ => m.clone(),
                                };
                                notify_kde(&title, &notif_body);
                            }
                            m
                        } else if report.newly_cached_count > 0 {
                            format!("Synced {} message(s)", report.newly_cached_count)
                        } else {
                            "Mailbox is up to date".to_string()
                        };

                        if !silent || (new_notif > 0 && should_notify) {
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

    fn refresh_accounts_json_only(mut self: Pin<&mut Self>) {
        let accounts = self.rust().service.accounts();
        if let Ok(j) = serde_json::to_string(&accounts) {
            self.as_mut().set_accounts_json(QString::from(j.as_str()));
        }
    }

    fn refresh_appearance_json_only(mut self: Pin<&mut Self>) {
        let cfg = self.rust().service.config_snapshot();
        if let Ok(j) = serde_json::to_string(&cfg.appearance) {
            self.as_mut().set_appearance_json(QString::from(j.as_str()));
        }
    }

    pub fn open_external_url(mut self: Pin<&mut Self>, raw_url: QString) {
        let raw = raw_url.to_string();
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.len() > 8192
            || trimmed.chars().any(|c| c.is_control() || matches!(c, '\r' | '\n' | '\0'))
        {
            self.as_mut()
                .toast_message(QString::from("Blocked invalid external link"), true);
            return;
        }
        match url::Url::parse(trimmed) {
            Ok(parsed) if matches!(parsed.scheme(), "http" | "https" | "mailto") => {
                if let Ok(c_url) = CString::new(parsed.as_str()) {
                    let ok = unsafe { tenebrae_open_external_url(c_url.as_ptr()) };
                    if !ok {
                        self.as_mut().toast_message(
                            QString::from("Failed to open external link in system handler"),
                            true,
                        );
                    }
                }
            }
            Ok(parsed) => {
                let msg = format!(
                    "Blocked unsafe link scheme '{}:' (only http, https, and mailto are allowed)",
                    parsed.scheme()
                );
                self.as_mut()
                    .toast_message(QString::from(msg.as_str()), true);
            }
            Err(_) => {
                self.as_mut()
                    .toast_message(QString::from("Blocked malformed external link"), true);
            }
        }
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
                self.as_mut().refresh_accounts_json_only();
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

    pub fn set_account_notifications_enabled(
        mut self: Pin<&mut Self>,
        account_id: QString,
        enabled: bool,
    ) {
        let acct = account_id.to_string();
        let svc = self.rust().service.clone();
        match svc.set_account_notifications_enabled(&acct, enabled) {
            Ok(updated) => {
                self.as_mut().refresh_accounts_json_only();
                self.as_mut().refresh_appearance_json_only();
                let label = if updated.display_name.trim().is_empty() {
                    updated.email.as_str()
                } else {
                    updated.display_name.as_str()
                };
                let msg = if updated.notifications_enabled {
                    format!("Notifications enabled for {label}")
                } else {
                    format!("Notifications disabled for {label}")
                };
                self.as_mut()
                    .toast_message(QString::from(msg.as_str()), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn set_all_notifications_enabled(mut self: Pin<&mut Self>, enabled: bool) {
        let svc = self.rust().service.clone();
        match svc.set_all_notifications_enabled(enabled) {
            Ok(()) => {
                self.as_mut().refresh_accounts_json_only();
                self.as_mut().refresh_appearance_json_only();
                let msg = if enabled {
                    "Notifications enabled for all accounts"
                } else {
                    "Notifications disabled for all accounts"
                };
                self.as_mut().toast_message(QString::from(msg), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    pub fn sync_account_aliases(self: Pin<&mut Self>, account_id: QString) {
        let acct = account_id.to_string();
        if acct.is_empty() || acct == LOCAL_WELCOME_ACCOUNT_ID {
            return;
        }
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();

        rt.spawn(async move {
            let res = svc.sync_account_aliases(&acct).await;
            let _ = qt_thread.queue(move |mut qobj| match res {
                Ok(aliases) => {
                    qobj.as_mut().refresh_all();
                    let msg = format!("Synced {} sender alias(es)", aliases.len());
                    qobj.as_mut()
                        .toast_message(QString::from(msg.as_str()), false);
                }
                Err(e) => {
                    qobj.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
            });
        });
    }

    pub fn toggle_read(mut self: Pin<&mut Self>, message_id: QString) {
        let cur_fld = self.selected_folder_id().to_string();
        self.as_mut().clear_folder_new_mail(&cur_fld);
        let mid = message_id.to_string();
        self.as_mut().mutate_flag(&mid, |f| f.seen = !f.seen, |f, subj| {
            if f.seen {
                format!("Marking \"{subj}\" as read")
            } else {
                format!("Marking \"{subj}\" as unread")
            }
        });
    }

    pub fn toggle_starred(mut self: Pin<&mut Self>, message_id: QString) {
        let mid = message_id.to_string();
        self.as_mut().mutate_flag(&mid, |f| f.flagged = !f.flagged, |f, subj| {
            if f.flagged {
                format!("Starring \"{subj}\"")
            } else {
                format!("Unstarring \"{subj}\"")
            }
        });
    }

    fn mutate_flag(
        mut self: Pin<&mut Self>,
        message_id: &str,
        mutator: impl FnOnce(&mut MessageFlags),
        label_fn: impl FnOnce(&MessageFlags, &str) -> String,
    ) {
        let svc = self.rust().service.clone();
        let Ok(Some(env)) = svc.get_message_envelope(message_id) else {
            return;
        };
        let mut flags = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if q.pending_deletes.contains_key(message_id) {
                return;
            }
            q.pending_flag_overrides
                .get(message_id)
                .map(|(_, _, f)| *f)
                .unwrap_or(env.flags)
        };
        mutator(&mut flags);
        let subj = truncate_label(&env.subject, 36);
        let label = label_fn(&flags, &subj);
        self.as_mut().enqueue_action(PendingActionKind::SetMessageFlags {
            message_id: message_id.to_string(),
            folder_id: env.folder_id,
            orig_seen: env.flags.seen,
            flags,
            label,
            notify_on_success: true,
        });
    }

    pub fn toggle_pinned(mut self: Pin<&mut Self>, message_id: QString) {
        let mid = message_id.to_string();
        let svc = self.rust().service.clone();
        if let Ok(Some(env)) = svc.get_message_envelope(&mid) {
            let new_pin = !env.is_pinned;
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

    pub fn delete_message(mut self: Pin<&mut Self>, message_id: QString) {
        let cur_fld = self.selected_folder_id().to_string();
        self.as_mut().clear_folder_new_mail(&cur_fld);
        let mid = message_id.to_string();
        if mid.is_empty() {
            return;
        }
        {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if q.pending_deletes.contains_key(&mid) {
                return;
            }
        }
        let Ok(Some(env)) = self.rust().service.get_message_envelope(&mid) else {
            return;
        };
        let effective_seen = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            q.pending_flag_overrides
                .get(&mid)
                .map(|(_, _, f)| f.seen)
                .unwrap_or(env.flags.seen)
        };
        let subj = truncate_label(&env.subject, 36);
        let label = format!("Deleting \"{subj}\"");
        self.as_mut().enqueue_action(PendingActionKind::DeleteMessages {
            items: vec![(mid, env.folder_id, !effective_seen)],
            label,
        });
    }

    /// Enqueues deletions for multiple selected messages in ONE fast O(1) UI pass
    /// (zero body decryption, single batch remote command, single UI refresh).
    pub fn delete_messages_json(mut self: Pin<&mut Self>, message_ids_json: QString) {
        let cur_fld = self.selected_folder_id().to_string();
        self.as_mut().clear_folder_new_mail(&cur_fld);
        let Ok(ids) = serde_json::from_str::<Vec<String>>(&message_ids_json.to_string()) else {
            return;
        };
        let mut unique_ids = Vec::with_capacity(ids.len());
        let mut seen_ids = HashSet::with_capacity(ids.len());
        for mid in ids {
            if !mid.is_empty() && seen_ids.insert(mid.clone()) {
                unique_ids.push(mid);
            }
        }
        if unique_ids.is_empty() {
            return;
        }
        if unique_ids.len() == 1 {
            self.as_mut()
                .delete_message(QString::from(unique_ids[0].as_str()));
            return;
        }

        let svc = self.rust().service.clone();
        let Ok(metas) = svc.get_messages_meta_batch(&unique_ids) else {
            return;
        };
        let items: Vec<(String, String, bool)> = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            metas
                .into_iter()
                .filter(|(mid, _, _, _, _)| !q.pending_deletes.contains_key(mid))
                .map(|(mid, _, fld_id, _, db_flags)| {
                    let eff_seen = q
                        .pending_flag_overrides
                        .get(&mid)
                        .map(|(_, _, f)| f.seen)
                        .unwrap_or(db_flags.seen);
                    (mid, fld_id, !eff_seen)
                })
                .collect()
        };
        if items.is_empty() {
            return;
        }
        let label = format!("Deleting {} messages", items.len());
        self.as_mut()
            .enqueue_action(PendingActionKind::DeleteMessages { items, label });
    }

    /// Moves one or more messages to `target_folder_id` via the immediate FIFO action queue.
    pub fn move_messages_json(
        mut self: Pin<&mut Self>,
        message_ids_json: QString,
        target_folder_id: QString,
    ) {
        let cur_fld = self.selected_folder_id().to_string();
        self.as_mut().clear_folder_new_mail(&cur_fld);
        let target_id = target_folder_id.to_string();
        if target_id.is_empty() {
            return;
        }
        let Ok(ids) = serde_json::from_str::<Vec<String>>(&message_ids_json.to_string()) else {
            return;
        };
        let mut unique_ids = Vec::with_capacity(ids.len());
        let mut seen_ids = HashSet::with_capacity(ids.len());
        for mid in ids {
            if !mid.is_empty() && seen_ids.insert(mid.clone()) {
                unique_ids.push(mid);
            }
        }
        if unique_ids.is_empty() {
            return;
        }

        let svc = self.rust().service.clone();
        let Ok(metas) = svc.get_messages_meta_batch(&unique_ids) else {
            return;
        };
        let Some((_, acct_id, _, _, _)) = metas.first() else {
            return;
        };
        let target_folder_name = svc
            .list_folders(acct_id)
            .ok()
            .and_then(|flds| {
                flds.into_iter()
                    .find(|f| f.id == target_id && f.selectable)
                    .map(|f| f.name)
            });
        let Some(target_name) = target_folder_name else {
            self.as_mut()
                .toast_message(QString::from("Cannot move messages into this folder"), true);
            return;
        };

        let items: Vec<(String, String, bool)> = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            metas
                .into_iter()
                .filter(|(mid, _, fld_id, _, _)| {
                    fld_id != &target_id
                        && !q.pending_deletes.contains_key(mid)
                        && !q.pending_moves.contains_key(mid)
                })
                .map(|(mid, _, fld_id, _, db_flags)| {
                    let eff_seen = q
                        .pending_flag_overrides
                        .get(&mid)
                        .map(|(_, _, f)| f.seen)
                        .unwrap_or(db_flags.seen);
                    (mid, fld_id, !eff_seen)
                })
                .collect()
        };
        if items.is_empty() {
            return;
        }
        let label = if items.len() == 1 {
            format!("Moving message to {}", truncate_label(&target_name, 26))
        } else {
            format!(
                "Moving {} messages to {}",
                items.len(),
                truncate_label(&target_name, 24)
            )
        };
        self.as_mut().enqueue_action(PendingActionKind::MoveMessages {
            items,
            target_folder_id: target_id,
            target_folder_name: target_name,
            label,
        });
    }

    /// Marks one or more messages as Spam by moving them to the account's Spam/Junk folder
    /// (or moves them back to Inbox if already in Spam/Junk).
    pub fn mark_messages_spam_json(mut self: Pin<&mut Self>, message_ids_json: QString) {
        let Ok(ids) = serde_json::from_str::<Vec<String>>(&message_ids_json.to_string()) else {
            return;
        };
        let Some(first_id) = ids.iter().find(|s| !s.is_empty()) else {
            return;
        };
        let svc = self.rust().service.clone();
        let Ok(metas) = svc.get_messages_meta_batch(&[first_id.clone()]) else {
            return;
        };
        let Some((_, acct_id, src_fld_id, _, _)) = metas.first() else {
            return;
        };
        let Ok(folders) = svc.list_folders(acct_id) else {
            return;
        };
        let junk = folders
            .iter()
            .find(|f| f.role == FolderRole::Junk && f.selectable)
            .or_else(|| folders.iter().find(|f| f.role == FolderRole::Junk));
        let in_junk = junk.map(|j| &j.id == src_fld_id).unwrap_or(false);
        let target_id = if in_junk {
            folders
                .iter()
                .find(|f| f.role == FolderRole::Inbox && f.selectable)
                .map(|f| f.id.clone())
        } else {
            junk.map(|j| j.id.clone())
        };
        match target_id {
            Some(tid) => {
                self.as_mut()
                    .move_messages_json(message_ids_json, QString::from(tid.as_str()));
            }
            None => {
                self.as_mut().toast_message(
                    QString::from("No Spam / Junk folder found for this account"),
                    true,
                );
            }
        }
    }

    /// Enqueues Mark Read / Mark Unread for multiple selected messages in ONE O(1) UI pass.
    pub fn set_messages_read_json(
        mut self: Pin<&mut Self>,
        message_ids_json: QString,
        seen: bool,
    ) {
        let cur_fld = self.selected_folder_id().to_string();
        self.as_mut().clear_folder_new_mail(&cur_fld);
        let Ok(ids) = serde_json::from_str::<Vec<String>>(&message_ids_json.to_string()) else {
            return;
        };
        let mut unique_ids = Vec::with_capacity(ids.len());
        let mut seen_ids = HashSet::with_capacity(ids.len());
        for mid in ids {
            if !mid.is_empty() && seen_ids.insert(mid.clone()) {
                unique_ids.push(mid);
            }
        }
        if unique_ids.is_empty() {
            return;
        }

        let svc = self.rust().service.clone();
        let Ok(metas) = svc.get_messages_meta_batch(&unique_ids) else {
            return;
        };
        let items: Vec<(String, String, bool, MessageFlags)> = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            metas
                .into_iter()
                .filter_map(|(mid, _, fld_id, _, db_flags)| {
                    if q.pending_deletes.contains_key(&mid) {
                        return None;
                    }
                    let mut flags = q
                        .pending_flag_overrides
                        .get(&mid)
                        .map(|(_, _, f)| *f)
                        .unwrap_or(db_flags);
                    if flags.seen == seen {
                        return None;
                    }
                    flags.seen = seen;
                    Some((mid, fld_id, db_flags.seen, flags))
                })
                .collect()
        };
        if items.is_empty() {
            return;
        }
        let n = items.len();
        let label = if seen {
            if n == 1 {
                "Marking 1 message as read".to_string()
            } else {
                format!("Marking {n} messages as read")
            }
        } else if n == 1 {
            "Marking 1 message as unread".to_string()
        } else {
            format!("Marking {n} messages as unread")
        };
        self.as_mut()
            .enqueue_action(PendingActionKind::SetMessagesRead { items, seen, label });
    }

    /// Enqueues Star / Unstar for multiple selected messages in ONE O(1) UI pass.
    pub fn set_messages_starred_json(
        mut self: Pin<&mut Self>,
        message_ids_json: QString,
        flagged: bool,
    ) {
        let Ok(ids) = serde_json::from_str::<Vec<String>>(&message_ids_json.to_string()) else {
            return;
        };
        let mut unique_ids = Vec::with_capacity(ids.len());
        let mut seen_ids = HashSet::with_capacity(ids.len());
        for mid in ids {
            if !mid.is_empty() && seen_ids.insert(mid.clone()) {
                unique_ids.push(mid);
            }
        }
        if unique_ids.is_empty() {
            return;
        }

        let svc = self.rust().service.clone();
        let Ok(metas) = svc.get_messages_meta_batch(&unique_ids) else {
            return;
        };
        let items: Vec<(String, String, bool, MessageFlags)> = {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            metas
                .into_iter()
                .filter_map(|(mid, _, fld_id, _, db_flags)| {
                    if q.pending_deletes.contains_key(&mid) {
                        return None;
                    }
                    let mut flags = q
                        .pending_flag_overrides
                        .get(&mid)
                        .map(|(_, _, f)| *f)
                        .unwrap_or(db_flags);
                    if flags.flagged == flagged {
                        return None;
                    }
                    flags.flagged = flagged;
                    Some((mid, fld_id, db_flags.seen, flags))
                })
                .collect()
        };
        if items.is_empty() {
            return;
        }
        let n = items.len();
        let label = if flagged {
            if n == 1 {
                "Starring 1 message".to_string()
            } else {
                format!("Starring {n} messages")
            }
        } else if n == 1 {
            "Unstarring 1 message".to_string()
        } else {
            format!("Unstarring {n} messages")
        };
        self.as_mut()
            .enqueue_action(PendingActionKind::SetMessagesStarred {
                items,
                flagged,
                label,
            });
    }

    /// Permanently empties the Trash folder for `account_id` via the immediate FIFO action queue.
    pub fn empty_trash(mut self: Pin<&mut Self>, account_id: QString) {
        let acct = {
            let s = account_id.to_string();
            if s.is_empty() {
                self.selected_account_id().to_string()
            } else {
                s
            }
        };
        if acct.is_empty() {
            return;
        }
        let svc = self.rust().service.clone();
        let Ok(folders) = svc.list_folders(&acct) else {
            return;
        };
        let Some(trash) = folders
            .iter()
            .find(|f| f.role == FolderRole::Trash && f.selectable)
            .or_else(|| folders.iter().find(|f| f.role == FolderRole::Trash))
        else {
            self.as_mut()
                .toast_message(QString::from("No Trash folder found for this account"), true);
            return;
        };

        {
            let q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if q.pending_empty_folder_ids.contains(&trash.id) {
                return;
            }
        }

        let acct_name = svc
            .config_snapshot()
            .find_account(&acct)
            .map(|a| {
                if a.display_name.trim().is_empty() {
                    a.email.clone()
                } else {
                    a.display_name.clone()
                }
            })
            .unwrap_or_else(|| "Account".to_string());
        let label = format!("Emptying Trash ({})", truncate_label(&acct_name, 28));
        self.as_mut().enqueue_action(PendingActionKind::EmptyTrash {
            account_id: acct,
            trash_folder_id: trash.id.clone(),
            label,
        });
    }

    /// Cancels any active remote action and clears the pending action queue
    /// (invoked when the user explicitly confirms exiting before all actions complete).
    pub fn clear_action_queue(mut self: Pin<&mut Self>) {
        let cleared_count = {
            let mut q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let count = q.total_count();
            q.epoch = q.epoch.wrapping_add(1);
            for mut staged in q.staged.drain(..) {
                if let Some(abort) = staged.timer_abort.take() {
                    abort.abort();
                }
            }
            q.pending.clear();
            q.active = None;
            if let Some(abort) = q.active_abort.take() {
                abort.abort();
            }
            q.worker_running = false;
            q.pending_deletes.clear();
            q.pending_moves.clear();
            q.pending_empty_folder_ids.clear();
            q.pending_flag_overrides.clear();
            count
        };
        tracing::warn!("Cleared {cleared_count} pending mail action(s) from queue");
        self.as_mut().set_pending_action_count(0);
        self.as_mut().set_pending_action_summary(QString::from(""));
        self.as_mut().set_undo_banner_visible(false);
        self.as_mut().set_undo_banner_text(QString::from(""));
        self.as_mut()
            .set_status_message(QString::from("Pending actions cancelled"));
        let acct = self.selected_account_id().to_string();
        if !acct.is_empty() {
            self.as_mut().reload_folders(&acct);
        }
    }

    /// Cancels the most recent undoable action that is still within its grace period,
    /// restoring any deleted/moved/flagged messages directly from the local encrypted cache
    /// (or reopening the Composer with the exact draft if undoing a delayed Send).
    pub fn undo_last_action(mut self: Pin<&mut Self>) {
        let (undone_opt, count, summary, banner) = {
            let mut q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let Some(mut last) = q.staged.pop_back() else {
                return;
            };
            if let Some(abort) = last.timer_abort.take() {
                abort.abort();
            }
            match &last.action {
                PendingActionKind::DeleteMessages { items, .. } => {
                    for (m, _, _) in items {
                        if !q.any_remaining_references_delete(m) {
                            q.pending_deletes.remove(m);
                        }
                    }
                }
                PendingActionKind::MoveMessages { items, .. } => {
                    for (m, _, _) in items {
                        if !q.any_remaining_references_move(m) {
                            q.pending_moves.remove(m);
                        }
                    }
                }
                PendingActionKind::EmptyTrash {
                    trash_folder_id, ..
                } => {
                    if !q.any_remaining_references_empty_trash(trash_folder_id) {
                        q.pending_empty_folder_ids.remove(trash_folder_id);
                    }
                }
                PendingActionKind::SetMessageFlags { message_id, .. } => {
                    if !q.any_remaining_references_flag(message_id) {
                        q.pending_flag_overrides.remove(message_id);
                    }
                }
                PendingActionKind::SetMessagesRead { items, .. }
                | PendingActionKind::SetMessagesStarred { items, .. } => {
                    for (m, _, _, _) in items {
                        if !q.any_remaining_references_flag(m) {
                            q.pending_flag_overrides.remove(m);
                        }
                    }
                }
                PendingActionKind::SendDraft { .. }
                | PendingActionKind::SaveDraftRemote { .. }
                | PendingActionKind::DeleteDraftRemote { .. } => {}
            }
            (
                Some(last.action),
                q.total_count(),
                q.summary(),
                q.latest_undo_banner(),
            )
        };

        self.as_mut().set_pending_action_count(count);
        self.as_mut()
            .set_pending_action_summary(QString::from(summary.as_str()));
        self.as_mut().set_undo_banner_visible(banner.0);
        self.as_mut()
            .set_undo_banner_text(QString::from(banner.1.as_str()));
        self.as_mut().set_undo_banner_duration_ms(banner.2);
        self.as_mut().set_undo_banner_token(banner.3);

        if let Some(undone) = undone_opt {
            match undone {
                PendingActionKind::SendDraft { draft, .. } => {
                    self.as_mut()
                        .set_status_message(QString::from("Send cancelled — draft reopened"));
                    self.as_mut().toast_message(
                        QString::from("Send undone — message reopened in Composer"),
                        false,
                    );
                    if let Ok(j) = serde_json::to_string(&draft) {
                        self.as_mut().compose_ready(QString::from(j.as_str()));
                    }
                }
                _ => {
                    self.as_mut().set_status_message(QString::from("Action undone"));
                    let acct = self.selected_account_id().to_string();
                    if !acct.is_empty() {
                        self.as_mut().reload_folders(&acct);
                    }
                }
            }
        }
    }

    /// Immediately promotes all staged undo actions into the FIFO execution queue (aborting
    /// their grace-period timers) so they execute right away — invoked when closing the app
    /// or clicking Dismiss on the undo banner.
    pub fn flush_staged_undo_actions_now(mut self: Pin<&mut Self>) {
        let (should_spawn, epoch, count, summary) = {
            let mut q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if q.staged.is_empty() {
                return;
            }
            while let Some(mut s) = q.staged.pop_front() {
                if let Some(abort) = s.timer_abort.take() {
                    abort.abort();
                }
                q.pending.push_back(s.action);
            }
            let spawn = !q.worker_running && !q.pending.is_empty();
            if spawn {
                q.worker_running = true;
            }
            (spawn, q.epoch, q.total_count(), q.summary())
        };

        self.as_mut().set_undo_banner_visible(false);
        self.as_mut().set_undo_banner_text(QString::from(""));
        self.as_mut().set_pending_action_count(count);
        self.as_mut()
            .set_pending_action_summary(QString::from(summary.as_str()));
        if !summary.is_empty() {
            self.as_mut()
                .set_status_message(QString::from(format!("{summary}…").as_str()));
        }

        if should_spawn {
            spawn_action_worker(
                self.rust().service.clone(),
                self.rust().runtime.clone(),
                self.rust().action_queue.clone(),
                self.qt_thread(),
                epoch,
            );
        }
    }

    fn enqueue_action(self: Pin<&mut Self>, action: PendingActionKind) {
        self.enqueue_action_with_reload(action, true);
    }

    fn enqueue_action_with_reload(
        mut self: Pin<&mut Self>,
        action: PendingActionKind,
        reload_ui: bool,
    ) {
        let skip_folder_reload = !reload_ui
            || matches!(
                action,
                PendingActionKind::SaveDraftRemote { .. } | PendingActionKind::SendDraft { .. }
            );
        let undo_secs = AppearanceConfig::clamp_undo_delay_secs(
            self.rust().service.config_snapshot().appearance.undo_delay_secs,
        );
        let stage_for_undo = action.is_undoable() && undo_secs > 0;
        let cur_selected_mid = self.selected_message_id().to_string();

        let (
            should_spawn,
            staged_token_opt,
            count,
            summary,
            epoch,
            clear_selected_msg,
            cleared_folder,
            banner,
        ) = {
            let mut q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let (clear_sel, cleared_fld) = match &action {
                PendingActionKind::DeleteMessages { items, .. } => {
                    let mut hit_sel = false;
                    for (mid, fld_id, was_unread) in items {
                        q.pending_deletes
                            .insert(mid.clone(), (fld_id.clone(), *was_unread));
                        q.pending_flag_overrides.remove(mid);
                        if mid == &cur_selected_mid {
                            hit_sel = true;
                        }
                    }
                    (hit_sel, None)
                }
                PendingActionKind::MoveMessages {
                    items,
                    target_folder_id,
                    ..
                } => {
                    let mut hit_sel = false;
                    for (mid, src_fld_id, was_unread) in items {
                        q.pending_moves.insert(
                            mid.clone(),
                            (src_fld_id.clone(), target_folder_id.clone(), *was_unread),
                        );
                        q.pending_flag_overrides.remove(mid);
                        if mid == &cur_selected_mid {
                            hit_sel = true;
                        }
                    }
                    (hit_sel, None)
                }
                PendingActionKind::SaveDraftRemote { .. }
                | PendingActionKind::DeleteDraftRemote { .. }
                | PendingActionKind::SendDraft { .. } => (false, None),
                PendingActionKind::SetMessageFlags {
                    message_id,
                    folder_id,
                    orig_seen,
                    flags,
                    ..
                } => {
                    let existing_orig = q
                        .pending_flag_overrides
                        .get(message_id)
                        .map(|(_, os, _)| *os)
                        .unwrap_or(*orig_seen);
                    q.pending_flag_overrides.insert(
                        message_id.clone(),
                        (folder_id.clone(), existing_orig, *flags),
                    );
                    (false, None)
                }
                PendingActionKind::SetMessagesRead { items, .. }
                | PendingActionKind::SetMessagesStarred { items, .. } => {
                    for (mid, fld_id, orig_seen, flags) in items {
                        let existing_orig = q
                            .pending_flag_overrides
                            .get(mid)
                            .map(|(_, os, _)| *os)
                            .unwrap_or(*orig_seen);
                        q.pending_flag_overrides
                            .insert(mid.clone(), (fld_id.clone(), existing_orig, *flags));
                    }
                    (false, None)
                }
                PendingActionKind::EmptyTrash {
                    trash_folder_id, ..
                } => {
                    q.pending_empty_folder_ids.insert(trash_folder_id.clone());
                    (false, Some(trash_folder_id.clone()))
                }
            };

            let (spawn, tok_opt) = if stage_for_undo {
                q.next_undo_token += 1;
                let tok = q.next_undo_token;
                q.staged.push_back(StagedUndoAction {
                    token: tok,
                    action,
                    duration_ms: (undo_secs * 1000) as i64,
                    timer_abort: None,
                });
                (false, Some(tok))
            } else {
                q.pending.push_back(action);
                let spawn = !q.worker_running;
                if spawn {
                    q.worker_running = true;
                }
                (spawn, None)
            };

            (
                spawn,
                tok_opt,
                q.total_count(),
                q.summary(),
                q.epoch,
                clear_sel,
                cleared_fld,
                q.latest_undo_banner(),
            )
        };

        self.as_mut().set_pending_action_count(count);
        self.as_mut()
            .set_pending_action_summary(QString::from(summary.as_str()));
        self.as_mut()
            .set_status_message(QString::from(format!("{summary}…").as_str()));
        self.as_mut().set_undo_banner_visible(banner.0);
        self.as_mut()
            .set_undo_banner_text(QString::from(banner.1.as_str()));
        self.as_mut().set_undo_banner_duration_ms(banner.2);
        self.as_mut().set_undo_banner_token(banner.3);

        // Apply optimistic UI update immediately (once for the whole batch!).
        if clear_selected_msg {
            self.as_mut().rust_mut().remote_images_allowed_for_message = None;
            self.as_mut().set_selected_message_id(QString::from(""));
            self.as_mut().set_current_message_json(QString::from(""));
        }
        if let Some(empty_fid) = cleared_folder {
            if self.selected_folder_id().to_string() == empty_fid {
                self.as_mut().rust_mut().remote_images_allowed_for_message = None;
                self.as_mut().set_selected_message_id(QString::from(""));
                self.as_mut().set_current_message_json(QString::from(""));
            }
        }
        let acct = self.selected_account_id().to_string();
        if !acct.is_empty() && !skip_folder_reload {
            // reload_folders updates both optimistic unread counts AND calls reload_messages once.
            self.as_mut().reload_folders(&acct);
        }

        if let Some(tok) = staged_token_opt {
            let svc = self.rust().service.clone();
            let rt = self.rust().runtime.clone();
            let rt_for_worker = rt.clone();
            let queue = self.rust().action_queue.clone();
            let qt_thread = self.qt_thread();

            let timer_handle = rt.spawn(async move {
                tokio::time::sleep(Duration::from_secs(undo_secs)).await;
                let (spawn_now, next_banner, next_count, next_summary) = {
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    if q.epoch != epoch {
                        return;
                    }
                    let Some(pos) = q.staged.iter().position(|s| s.token == tok) else {
                        return;
                    };
                    let staged = q.staged.remove(pos).unwrap();
                    q.pending.push_back(staged.action);
                    let spawn = !q.worker_running;
                    if spawn {
                        q.worker_running = true;
                    }
                    (spawn, q.latest_undo_banner(), q.total_count(), q.summary())
                };

                let qt_ui = qt_thread.clone();
                let _ = qt_ui.queue(move |mut qobj| {
                    qobj.as_mut().set_undo_banner_visible(next_banner.0);
                    qobj.as_mut()
                        .set_undo_banner_text(QString::from(next_banner.1.as_str()));
                    qobj.as_mut().set_undo_banner_duration_ms(next_banner.2);
                    qobj.as_mut().set_undo_banner_token(next_banner.3);
                    qobj.as_mut().set_pending_action_count(next_count);
                    qobj.as_mut()
                        .set_pending_action_summary(QString::from(next_summary.as_str()));
                });

                if spawn_now {
                    spawn_action_worker(svc, rt_for_worker, queue, qt_thread, epoch);
                }
            });

            let mut q = self
                .rust()
                .action_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = q.staged.iter_mut().find(|s| s.token == tok) {
                entry.timer_abort = Some(timer_handle.abort_handle());
            } else {
                timer_handle.abort();
            }
        } else if should_spawn {
            spawn_action_worker(
                self.rust().service.clone(),
                self.rust().runtime.clone(),
                self.rust().action_queue.clone(),
                self.qt_thread(),
                epoch,
            );
        }
    }

    pub fn save_attachment_to_dir(
        self: Pin<&mut Self>,
        attachment_id: QString,
        dir_url_or_path: QString,
    ) -> QString {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();
        let att_id = attachment_id.to_string();
        let dir = clean_local_path(&dir_url_or_path.to_string());

        rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || svc.save_attachment(&att_id, &dir)).await;
            let _ = qt_thread.queue(move |mut qobj| match res {
                Ok(Ok(saved)) => {
                    let s = saved.display().to_string();
                    qobj.as_mut().toast_message(
                        QString::from(format!("Saved attachment to {s}").as_str()),
                        false,
                    );
                }
                Ok(Err(e)) => {
                    qobj.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
                Err(e) => {
                    qobj.as_mut().toast_message(
                        QString::from(format!("Failed saving attachment: {e}").as_str()),
                        true,
                    );
                }
            });
        });

        QString::from("")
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
                    let draft_id = saved.id.clone();
                    let is_remote = !saved.account_id.is_empty()
                        && saved.account_id != LOCAL_WELCOME_ACCOUNT_ID;
                    if is_remote {
                        // Coalesce any older queued SaveDraftRemote for the same draft_id.
                        {
                            let mut q = self
                                .rust()
                                .action_queue
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            q.pending.retain(|a| {
                                !matches!(
                                    a,
                                    PendingActionKind::SaveDraftRemote { draft_id: did, .. }
                                    if did == &draft_id
                                )
                            });
                        }
                        self.as_mut()
                            .enqueue_action(PendingActionKind::SaveDraftRemote {
                                draft_id: draft_id.clone(),
                                label: "Saving draft to remote Drafts folder".to_string(),
                                notify_on_success: false,
                            });
                    }
                    QString::from(draft_id.as_str())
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
        let did = draft_id.to_string();
        if did.is_empty() {
            return;
        }
        // Queue remote + local draft deletion in FIFO order (so any in-flight SaveDraftRemote
        // finishes first and gets removed cleanly from the server too).
        self.as_mut()
            .enqueue_action(PendingActionKind::DeleteDraftRemote {
                draft_id: did,
                label: "Deleting draft".to_string(),
            });
    }

    pub fn send_draft_json(mut self: Pin<&mut Self>, draft_json: QString) {
        let svc = self.rust().service.clone();
        let raw = draft_json.to_string();
        let draft = match parse_draft_payload(&raw) {
            Ok(d) => d,
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
                return;
            }
        };
        // Validate recipients, headers, and attachments up front so any error shows immediately
        // inside the composer before closing it or starting the undo countdown.
        if let Err(e) = svc.validate_draft_for_send(&draft) {
            self.as_mut()
                .toast_message(QString::from(e.to_string().as_str()), true);
            return;
        }

        let label = {
            let subj = draft.subject.trim();
            if !subj.is_empty() {
                format!("Sending \"{}\"", truncate_label(subj, 32))
            } else if let Some(first_to) = draft.to.first().filter(|s| !s.trim().is_empty()) {
                format!("Sending to {}", truncate_label(first_to.trim(), 28))
            } else {
                "Sending message".to_string()
            }
        };

        // Close composer immediately; the SendDraft action enters the undo grace period
        // (or executes right away if undo_delay_secs == 0).
        self.as_mut().message_sent_ok(QString::from(""));
        self.as_mut()
            .enqueue_action(PendingActionKind::SendDraft { draft, label });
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

    pub fn compact_cache(self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();

        rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || svc.compact_cache()).await;
            let _ = qt_thread.queue(move |mut qobj| match res {
                Ok(Ok(_)) => {
                    qobj.as_mut().refresh_cache_stats();
                    qobj.as_mut()
                        .toast_message(QString::from("Encrypted cache compacted"), false);
                }
                Ok(Err(e)) => {
                    qobj.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
                Err(e) => {
                    qobj.as_mut().toast_message(
                        QString::from(format!("Cache compaction failed: {e}").as_str()),
                        true,
                    );
                }
            });
        });
    }

    pub fn clear_cache(self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        let rt = self.rust().runtime.clone();
        let qt_thread = self.qt_thread();

        rt.spawn(async move {
            let res = tokio::task::spawn_blocking(move || svc.clear_cache()).await;
            let _ = qt_thread.queue(move |mut qobj| match res {
                Ok(Ok(_)) => {
                    qobj.as_mut().refresh_all();
                    qobj.as_mut()
                        .toast_message(QString::from("Local encrypted cache cleared"), false);
                }
                Ok(Err(e)) => {
                    qobj.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
                Err(e) => {
                    qobj.as_mut().toast_message(
                        QString::from(format!("Cache clear failed: {e}").as_str()),
                        true,
                    );
                }
            });
        });
    }

    pub fn update_security_json(mut self: Pin<&mut Self>, security_json: QString) {
        let svc = self.rust().service.clone();
        match serde_json::from_str::<SecurityConfig>(&security_json.to_string()) {
            Ok(sec) => match svc.update_security_config(sec.clone()) {
                Ok(()) => {
                    if let Ok(j) = serde_json::to_string(&sec) {
                        self.as_mut().set_security_json(QString::from(j.as_str()));
                    }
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
            Ok(comp) => match svc.update_composer_config(comp.clone()) {
                Ok(()) => {
                    if let Ok(j) = serde_json::to_string(&comp) {
                        self.as_mut()
                            .set_composer_config_json(QString::from(j.as_str()));
                    }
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

    pub fn update_shortcuts_json(mut self: Pin<&mut Self>, shortcuts_json: QString) {
        let svc = self.rust().service.clone();
        match serde_json::from_str::<tenebraemail_core::ShortcutsConfig>(&shortcuts_json.to_string()) {
            Ok(sc) => match svc.update_shortcuts(sc) {
                Ok(saved) => {
                    if let Ok(j) = serde_json::to_string(&saved) {
                        self.as_mut().set_shortcuts_json(QString::from(j.as_str()));
                    }
                }
                Err(e) => {
                    self.as_mut()
                        .toast_message(QString::from(e.to_string().as_str()), true);
                }
            },
            Err(e) => {
                self.as_mut().toast_message(
                    QString::from(format!("Invalid shortcuts config: {e}").as_str()),
                    true,
                );
            }
        }
    }

    pub fn reset_shortcuts(mut self: Pin<&mut Self>) {
        let svc = self.rust().service.clone();
        match svc.reset_shortcuts() {
            Ok(saved) => {
                if let Ok(j) = serde_json::to_string(&saved) {
                    self.as_mut().set_shortcuts_json(QString::from(j.as_str()));
                }
                self.as_mut()
                    .toast_message(QString::from("Keyboard shortcuts reset to defaults"), false);
            }
            Err(e) => {
                self.as_mut()
                    .toast_message(QString::from(e.to_string().as_str()), true);
            }
        }
    }

    // --- Themes & Layout ---

    fn refresh_appearance_state_inner(mut self: Pin<&mut Self>, force_palette: bool) {
        let svc = self.rust().service.clone();
        let cfg = svc.config_snapshot();
        let themes = svc.list_themes();
        let active = svc.active_theme();
        let providers = svc.oauth_providers();
        apply_native_palette(&active, force_palette);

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

    fn refresh_appearance_state(self: Pin<&mut Self>) {
        self.refresh_appearance_state_inner(false);
    }

    pub fn apply_theme(mut self: Pin<&mut Self>, theme_id: QString) {
        let svc = self.rust().service.clone();
        match svc.set_theme(&theme_id.to_string()) {
            Ok(active) => {
                self.as_mut().refresh_appearance_state_inner(true);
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
                self.as_mut().refresh_appearance_json_only();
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
            self.as_mut().refresh_appearance_json_only();
        }
    }

    pub fn update_appearance_json(mut self: Pin<&mut Self>, appearance_json: QString) {
        let svc = self.rust().service.clone();
        match serde_json::from_str::<AppearanceConfig>(&appearance_json.to_string()) {
            Ok(appearance) => match svc.update_appearance_config(appearance) {
                Ok(active) => {
                    self.as_mut().refresh_appearance_state_inner(false);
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
        self.as_mut().refresh_appearance_state_inner(true);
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

    let from_addr = if let Some(email) = v["from_email"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let name = v["from_name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Some(tenebraemail_core::EmailAddress::new(name, email))
    } else if v["from"].is_object() {
        serde_json::from_value(v["from"].clone()).ok()
    } else {
        None
    };

    Ok(DraftMessage {
        id: v["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        account_id: v["account_id"].as_str().unwrap_or_default().to_string(),
        from: from_addr,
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
        remote_draft_uid: v["remote_draft_uid"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        updated_at: chrono::Utc::now(),
    })
}

fn spawn_action_worker(
    svc: Arc<MailService>,
    rt: Arc<tokio::runtime::Runtime>,
    queue: Arc<Mutex<ActionQueueState>>,
    qt_thread: cxx_qt::CxxQtThread<qobject::MailController>,
    epoch: u64,
) {
    rt.spawn(async move {
        loop {
            let (next_action, start_count, start_summary) = {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                if q.epoch != epoch {
                    return;
                }
                match q.pending.pop_front() {
                    Some(act) => {
                        q.active = Some(act.clone());
                        (act, q.total_count(), q.summary())
                    }
                    None => {
                        q.active = None;
                        q.active_abort = None;
                        q.worker_running = false;
                        let rem_count = q.total_count();
                        let rem_summary = q.summary();
                        let _ = qt_thread.queue(move |mut qobj| {
                            qobj.as_mut().set_pending_action_count(rem_count);
                            qobj.as_mut()
                                .set_pending_action_summary(QString::from(rem_summary.as_str()));
                        });
                        return;
                    }
                }
            };

            let start_summary_ui = start_summary.clone();
            let _ = qt_thread.queue(move |mut qobj| {
                qobj.as_mut().set_pending_action_count(start_count);
                qobj.as_mut()
                    .set_pending_action_summary(QString::from(start_summary_ui.as_str()));
            });

            // Execute the remote + cache commit inside an abortable child task so
            // clear_action_queue() can stop it immediately on forced exit.
            let svc_task = svc.clone();
            let action_for_task = next_action.clone();
            let handle = tokio::spawn(async move {
                match action_for_task {
                    PendingActionKind::DeleteMessages { items, .. } => {
                        let ids: Vec<String> = items.into_iter().map(|(m, _, _)| m).collect();
                        svc_task
                            .delete_messages(&ids)
                            .await
                            .map(|(count, moved_to_trash)| {
                                if moved_to_trash {
                                    if count == 1 {
                                        "Message moved to Trash".to_string()
                                    } else {
                                        format!("{count} messages moved to Trash")
                                    }
                                } else if count == 1 {
                                    "Message permanently deleted".to_string()
                                } else {
                                    format!("{count} messages permanently deleted")
                                }
                            })
                    }
                    PendingActionKind::SetMessageFlags {
                        message_id,
                        flags,
                        notify_on_success,
                        ..
                    } => svc_task.set_message_flags(&message_id, flags).await.map(|()| {
                        if notify_on_success {
                            "Updated message flags".to_string()
                        } else {
                            String::new()
                        }
                    }),
                    PendingActionKind::SetMessagesRead { items, seen, .. } => {
                        let ids: Vec<String> = items.into_iter().map(|(m, _, _, _)| m).collect();
                        svc_task.set_messages_read(&ids, seen).await.map(|count| {
                            if seen {
                                format!("Marked {count} message(s) as read")
                            } else {
                                format!("Marked {count} message(s) as unread")
                            }
                        })
                    }
                    PendingActionKind::SetMessagesStarred { items, flagged, .. } => {
                        let ids: Vec<String> = items.into_iter().map(|(m, _, _, _)| m).collect();
                        svc_task
                            .set_messages_starred(&ids, flagged)
                            .await
                            .map(|count| {
                                if flagged {
                                    format!("Starred {count} message(s)")
                                } else {
                                    format!("Unstarred {count} message(s)")
                                }
                            })
                    }
                    PendingActionKind::EmptyTrash { account_id, .. } => {
                        svc_task.empty_trash(&account_id).await.map(|removed| {
                            if removed == 0 {
                                "Trash is already empty".to_string()
                            } else if removed == 1 {
                                "Trash emptied (1 message permanently deleted)".to_string()
                            } else {
                                format!("Trash emptied ({removed} messages permanently deleted)")
                            }
                        })
                    }
                    PendingActionKind::MoveMessages {
                        items,
                        target_folder_id,
                        target_folder_name,
                        ..
                    } => {
                        let ids: Vec<String> = items.into_iter().map(|(m, _, _)| m).collect();
                        svc_task
                            .move_messages(&ids, &target_folder_id)
                            .await
                            .map(|count| {
                                if count == 1 {
                                    format!("Moved message to {target_folder_name}")
                                } else {
                                    format!("Moved {count} messages to {target_folder_name}")
                                }
                            })
                    }
                    PendingActionKind::SaveDraftRemote {
                        draft_id,
                        notify_on_success,
                        ..
                    } => svc_task.sync_draft_remote(&draft_id).await.map(|_| {
                        if notify_on_success {
                            "Draft saved to remote Drafts folder".to_string()
                        } else {
                            String::new()
                        }
                    }),
                    PendingActionKind::DeleteDraftRemote { draft_id, .. } => svc_task
                        .delete_draft_and_remote(&draft_id)
                        .await
                        .map(|()| "Draft deleted".to_string()),
                    PendingActionKind::SendDraft { draft, .. } => svc_task
                        .send_draft(&draft)
                        .await
                        .map(|_| "Message sent successfully".to_string()),
                }
            });

            {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                if q.epoch != epoch {
                    handle.abort();
                    return;
                }
                q.active_abort = Some(handle.abort_handle());
            }

            let outcome = match handle.await {
                Ok(res) => res.map_err(|e| e.to_string()),
                Err(join_err) if join_err.is_cancelled() => return,
                Err(join_err) => Err(format!("Action task panicked: {join_err}")),
            };

            let (remaining_count, next_summary, finished_mid, refresh_cache, refresh_drafts_flag, toast_success) = {
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                if q.epoch != epoch {
                    return;
                }
                q.active = None;
                q.active_abort = None;
                let (mid, ref_cache, ref_drafts, do_toast) = match &next_action {
                    PendingActionKind::DeleteMessages { items, .. } => {
                        for (m, _, _) in items {
                            if !q.any_remaining_references_delete(m) {
                                q.pending_deletes.remove(m);
                            }
                        }
                        (String::new(), true, false, false)
                    }
                    PendingActionKind::SetMessageFlags {
                        message_id, flags, ..
                    } => {
                        if !q.any_remaining_references_flag(message_id) {
                            q.pending_flag_overrides.remove(message_id);
                        }
                        if outcome.is_ok() {
                            if let Some((_, was_unread)) = q.pending_deletes.get_mut(message_id) {
                                *was_unread = !flags.seen;
                            }
                            if let Some((_, _, was_unread)) = q.pending_moves.get_mut(message_id) {
                                *was_unread = !flags.seen;
                            }
                        }
                        (message_id.clone(), false, false, false)
                    }
                    PendingActionKind::SetMessagesRead { items, seen, .. } => {
                        for (m, _, _, _) in items {
                            if !q.any_remaining_references_flag(m) {
                                q.pending_flag_overrides.remove(m);
                            }
                            if outcome.is_ok() {
                                if let Some((_, was_unread)) = q.pending_deletes.get_mut(m) {
                                    *was_unread = !*seen;
                                }
                                if let Some((_, _, was_unread)) = q.pending_moves.get_mut(m) {
                                    *was_unread = !*seen;
                                }
                            }
                        }
                        (String::new(), false, false, false)
                    }
                    PendingActionKind::SetMessagesStarred { items, .. } => {
                        for (m, _, _, _) in items {
                            if !q.any_remaining_references_flag(m) {
                                q.pending_flag_overrides.remove(m);
                            }
                        }
                        (String::new(), false, false, false)
                    }
                    PendingActionKind::EmptyTrash {
                        trash_folder_id, ..
                    } => {
                        if !q.any_remaining_references_empty_trash(trash_folder_id) {
                            q.pending_empty_folder_ids.remove(trash_folder_id);
                        }
                        (String::new(), true, false, true)
                    }
                    PendingActionKind::MoveMessages { items, .. } => {
                        for (m, _, _) in items {
                            if !q.any_remaining_references_move(m) {
                                q.pending_moves.remove(m);
                            }
                        }
                        (String::new(), true, false, false)
                    }
                    PendingActionKind::SaveDraftRemote { .. }
                    | PendingActionKind::DeleteDraftRemote { .. } => {
                        (String::new(), false, true, false)
                    }
                    PendingActionKind::SendDraft { .. } => (String::new(), true, true, true),
                };
                (
                    q.total_count(),
                    q.summary(),
                    mid,
                    ref_cache,
                    ref_drafts,
                    do_toast,
                )
            };

            match &outcome {
                Ok(done_msg) => {
                    tracing::info!(
                        "Committed queued action '{}' ({} remaining)",
                        next_action.label(),
                        remaining_count
                    );
                    let done_msg = done_msg.clone();
                    let _ = qt_thread.queue(move |mut qobj| {
                        qobj.as_mut().set_pending_action_count(remaining_count);
                        qobj.as_mut()
                            .set_pending_action_summary(QString::from(next_summary.as_str()));
                        if refresh_cache {
                            qobj.as_mut().refresh_cache_stats();
                        }
                        if refresh_drafts_flag {
                            qobj.as_mut().refresh_drafts();
                        }
                        let acct = qobj.selected_account_id().to_string();
                        if !acct.is_empty() {
                            qobj.as_mut().reload_folders(&acct);
                            if !refresh_cache
                                && !finished_mid.is_empty()
                                && qobj.selected_message_id().to_string() == finished_mid
                            {
                                qobj.as_mut().load_message_detail(&finished_mid, false);
                            }
                        }
                        if !done_msg.is_empty() {
                            qobj.as_mut()
                                .set_status_message(QString::from(done_msg.as_str()));
                            if toast_success {
                                qobj.as_mut()
                                    .toast_message(QString::from(done_msg.as_str()), false);
                            }
                        } else if remaining_count == 0 {
                            qobj.as_mut().set_status_message(QString::from("Ready"));
                        }
                    });
                }
                Err(e) => {
                    let err_msg = format!("{} failed: {e}", next_action.label());
                    tracing::error!("{err_msg}");
                    let _ = qt_thread.queue(move |mut qobj| {
                        qobj.as_mut().set_pending_action_count(remaining_count);
                        qobj.as_mut()
                            .set_pending_action_summary(QString::from(next_summary.as_str()));
                        qobj.as_mut()
                            .set_status_message(QString::from("Action failed"));
                        qobj.as_mut()
                            .toast_message(QString::from(err_msg.as_str()), true);
                        let acct = qobj.selected_account_id().to_string();
                        if !acct.is_empty() {
                            qobj.as_mut().reload_folders(&acct);
                        }
                    });
                }
            }
        }
    });
}
