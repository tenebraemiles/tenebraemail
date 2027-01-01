use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Supported incoming mail protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IncomingProtocol {
    Imap,
    Pop3,
    Jmap,
}

impl Default for IncomingProtocol {
    fn default() -> Self {
        Self::Imap
    }
}

/// Transport security mode for network protocols.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TlsMode {
    /// Direct TLS connection (e.g., IMAPS 993, POP3S 995, SMTPS 465).
    ImplicitTls,
    /// Opportunistic/enforced STARTTLS upgrade (e.g., IMAP 143, POP3 110, SMTP 587).
    StartTls,
}

impl Default for TlsMode {
    fn default() -> Self {
        Self::ImplicitTls
    }
}

/// Authentication mechanism for mail servers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    Password,
    #[serde(alias = "oauth2")]
    OAuth2,
}

impl Default for AuthMethod {
    fn default() -> Self {
        Self::Password
    }
}

/// Well-known semantic folder roles (RFC 6154 Special-Use + Gmail extensions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderRole {
    Inbox,
    Starred,
    Important,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    Custom,
}

impl Default for FolderRole {
    fn default() -> Self {
        Self::Custom
    }
}

impl FolderRole {
    pub fn from_name_or_attr(name: &str, attrs: &[String]) -> Self {
        for attr in attrs {
            let lower = attr.to_ascii_lowercase();
            if lower.contains("flagged") || lower.contains("starred") {
                return Self::Starred;
            }
            if lower.contains("important") {
                return Self::Important;
            }
            if lower.contains("sent") {
                return Self::Sent;
            }
            if lower.contains("draft") {
                return Self::Drafts;
            }
            if lower.contains("trash") || lower.contains("deleted") {
                return Self::Trash;
            }
            if lower.contains("junk") || lower.contains("spam") {
                return Self::Junk;
            }
            if lower.contains("archive") || lower.contains("all") {
                return Self::Archive;
            }
        }

        let lower = name.to_ascii_lowercase();
        let stripped = strip_gmail_prefix(&lower);
        match stripped {
            "inbox" => Self::Inbox,
            "starred" | "com estrela" | "destacados" | "markiert" => Self::Starred,
            "important" | "importante" | "importantes" | "wichtig" => Self::Important,
            "sent" | "sent items" | "sent mail" | "enviados" | "e-mails enviados" => Self::Sent,
            "drafts" | "draft" | "rascunhos" | "borradores" | "entwürfe" => Self::Drafts,
            "trash" | "deleted" | "deleted items" | "deleted messages" | "bin" | "lixeira"
            | "papelera" | "corbeille" | "papierkorb" => Self::Trash,
            "junk" | "spam" | "spams" | "junk e-mail" | "junk email" | "bulk" | "bulk mail"
            | "lixo eletrônico" | "lixo eletronico" => Self::Junk,
            "archive" | "archives" | "all mail" | "todos os e-mails" | "todos" => Self::Archive,
            _ => Self::Custom,
        }
    }

    pub fn is_system(self) -> bool {
        self != Self::Custom
    }

    /// Returns true if newly arrived unread mail in a folder with this role may trigger
    /// desktop notifications and "new mail" highlights.
    /// Excludes Spam/Junk, Trash, Sent, and Drafts.
    pub fn allows_notifications(self) -> bool {
        !matches!(self, Self::Junk | Self::Trash | Self::Sent | Self::Drafts)
    }

    pub fn sort_order(self) -> u8 {
        match self {
            Self::Inbox => 0,
            Self::Starred => 1,
            Self::Important => 2,
            Self::Drafts => 3,
            Self::Sent => 4,
            Self::Archive => 5,
            Self::Junk => 6,
            Self::Trash => 7,
            Self::Custom => 8,
        }
    }
}

pub fn strip_gmail_prefix(path: &str) -> &str {
    for prefix in [
        "[gmail]/",
        "[google mail]/",
        "[Gmail]/",
        "[Google Mail]/",
        "[GMAIL]/",
    ] {
        if let Some(rest) = path.strip_prefix(prefix) {
            return rest;
        }
    }
    path
}

fn default_true_bool() -> bool {
    true
}

/// Email address with optional display name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct EmailAddress {
    pub name: Option<String>,
    pub address: String,
}

impl EmailAddress {
    pub fn new(name: Option<String>, address: impl Into<String>) -> Self {
        Self {
            name: name.filter(|s| !s.trim().is_empty()),
            address: address.into().trim().to_string(),
        }
    }

    pub fn format_display(&self) -> String {
        match &self.name {
            Some(n) if !n.is_empty() => format!("{n} <{}>", self.address),
            _ => self.address.clone(),
        }
    }

    pub fn initials(&self) -> String {
        let source = self
            .name
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.address);
        let parts: Vec<&str> = source
            .split(|c: char| c.is_whitespace() || c == '.' || c == '_' || c == '-' || c == '@')
            .filter(|s| !s.is_empty())
            .collect();
        match parts.as_slice() {
            [] => "?".to_string(),
            [single] => single.chars().take(2).collect::<String>().to_uppercase(),
            [first, second, ..] => {
                let mut out = String::new();
                if let Some(c) = first.chars().next() {
                    out.push(c);
                }
                if let Some(c) = second.chars().next() {
                    out.push(c);
                }
                out.to_uppercase()
            }
        }
    }
}

/// Parsed security/authentication indicators from message headers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityMetadata {
    pub spf: Option<String>,
    pub dkim: Option<String>,
    pub dmarc: Option<String>,
    pub tls_encrypted: bool,
}

/// Message flags stored both remotely and locally.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageFlags {
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub deleted: bool,
    pub draft: bool,
}

impl MessageFlags {
    pub fn to_bitmask(self) -> u32 {
        let mut bits = 0u32;
        if self.seen {
            bits |= 1 << 0;
        }
        if self.flagged {
            bits |= 1 << 1;
        }
        if self.answered {
            bits |= 1 << 2;
        }
        if self.deleted {
            bits |= 1 << 3;
        }
        if self.draft {
            bits |= 1 << 4;
        }
        bits
    }

    pub fn from_bitmask(bits: u32) -> Self {
        Self {
            seen: (bits & (1 << 0)) != 0,
            flagged: (bits & (1 << 1)) != 0,
            answered: (bits & (1 << 2)) != 0,
            deleted: (bits & (1 << 3)) != 0,
            draft: (bits & (1 << 4)) != 0,
        }
    }
}

/// Represents a mail folder / mailbox (supporting hierarchical parent/child trees).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Folder {
    pub id: String,
    pub account_id: String,
    pub name: String,
    pub remote_path: String,
    /// Normalized display path (e.g. `Work/Clients/Acme`, with `[Gmail]/` stripped for system folders).
    #[serde(default)]
    pub full_path: String,
    /// Parent folder's normalized path, or `None` for top-level folders.
    #[serde(default)]
    pub parent_path: Option<String>,
    /// Nesting depth (`0` = root, `1` = subfolder, `2` = sub-subfolder, ...).
    #[serde(default)]
    pub depth: u32,
    /// False for virtual / `\Noselect` parent container folders synthesized to hold subfolders.
    #[serde(default = "default_true_bool")]
    pub selectable: bool,
    /// True if at least one child folder nests beneath this folder.
    #[serde(default)]
    pub has_children: bool,
    pub role: FolderRole,
    pub unread_count: u32,
    pub total_count: u32,
    pub uid_validity: Option<u32>,
    /// True when genuinely new, unread, notifiable mail arrived in this folder since
    /// the user last visited or interacted with it (used for Thunderbird-style counter coloring).
    #[serde(default)]
    pub has_new_messages: bool,
}

impl Folder {
    /// Returns true if newly arrived unread mail in this folder may trigger desktop
    /// notifications and "new mail" counter highlighting (excludes Spam/Junk, Trash,
    /// Sent, Drafts, and any subfolders nested beneath Spam or Trash).
    pub fn allows_notifications(&self) -> bool {
        if !self.role.allows_notifications() {
            return false;
        }
        let path_to_check = if !self.full_path.trim().is_empty() {
            self.full_path.as_str()
        } else {
            self.remote_path.as_str()
        };
        for seg in path_to_check.split('/') {
            let clean = strip_gmail_prefix(seg.trim()).to_ascii_lowercase();
            if matches!(
                clean.as_str(),
                "spam"
                    | "spams"
                    | "junk"
                    | "junk email"
                    | "junk e-mail"
                    | "bulk"
                    | "bulk mail"
                    | "lixo eletrônico"
                    | "lixo eletronico"
                    | "trash"
                    | "deleted"
                    | "deleted items"
                    | "deleted messages"
                    | "bin"
                    | "lixeira"
                    | "papelera"
                    | "corbeille"
                    | "papierkorb"
            ) {
                return false;
            }
        }
        true
    }
}

/// Summary of a remote account synchronization run.
#[derive(Debug, Clone, Default)]
pub struct SyncReport {
    /// Number of messages newly inserted into the local encrypted cache during this sync
    /// (excludes updates to already-cached messages).
    pub newly_cached_count: usize,
    /// Number of genuinely new, unread, notifiable messages (never notified before,
    /// deduplicated by Message-ID across folders, and excluding Spam/Trash/Sent/Drafts).
    pub new_notifiable_count: usize,
    /// Folder IDs that received genuinely new unread notifiable messages during this sync.
    pub folders_with_new_mail: Vec<String>,
    /// Sender display label of the newest notifiable message (for single-mail notification body).
    pub latest_notifiable_sender: Option<String>,
    /// Subject of the newest notifiable message.
    pub latest_notifiable_subject: Option<String>,
}

/// Organizes a flat list of folders (from IMAP/Gmail/JMAP/cache) into a clean hierarchical
/// depth-first tree:
/// - Strips Gmail's `[Gmail]/` & `[Google Mail]/` container prefix so system folders sit cleanly at root.
/// - Synthesizes any missing / `\Noselect` parent folders so subfolders ALWAYS appear under their parent.
/// - Orders system folders first (Inbox, Starred, Important, Drafts, Sent, Archive, Junk, Trash),
///   followed by custom folders & nested subfolders in alphabetical tree order.
pub fn organize_folder_hierarchy(account_id: &str, raw_folders: Vec<Folder>) -> Vec<Folder> {
    use std::collections::{HashMap, HashSet};

    let mut by_norm_path: HashMap<String, Folder> = HashMap::new();

    for mut f in raw_folders {
        let source_path = if !f.full_path.trim().is_empty() {
            f.full_path.trim()
        } else {
            f.remote_path.trim()
        };
        let trimmed_remote = source_path.trim_matches('/');
        if trimmed_remote.is_empty()
            || trimmed_remote.eq_ignore_ascii_case("[gmail]")
            || trimmed_remote.eq_ignore_ascii_case("[google mail]")
        {
            continue;
        }

        // Normalize Gmail container prefix (`[Gmail]/Sent Mail` -> `Sent Mail`, etc.)
        let norm_path = strip_gmail_prefix(trimmed_remote)
            .trim_matches('/')
            .to_string();
        if norm_path.is_empty() {
            continue;
        }

        let segments: Vec<&str> = norm_path.split('/').filter(|s| !s.is_empty()).collect();
        if segments.is_empty() {
            continue;
        }

        let leaf_name = if f.role == FolderRole::Inbox {
            "Inbox".to_string()
        } else {
            segments.last().copied().unwrap_or(&norm_path).to_string()
        };

        let (parent_path, depth) = if f.role.is_system() && segments.len() == 1 {
            (None, 0)
        } else if segments.len() > 1 {
            (
                Some(segments[..segments.len() - 1].join("/")),
                (segments.len() - 1) as u32,
            )
        } else {
            (None, 0)
        };

        f.name = leaf_name;
        f.full_path = norm_path.clone();
        f.parent_path = parent_path;
        f.depth = depth;
        f.has_children = false;

        // If a real selectable folder arrives for a path that was previously synthesized, replace it.
        match by_norm_path.get(&norm_path) {
            Some(existing) if existing.selectable && !f.selectable => {}
            _ => {
                by_norm_path.insert(norm_path, f);
            }
        }
    }

    // Synthesize any missing / `\Noselect` ancestor folders so no subfolder is ever orphaned!
    let all_paths: Vec<String> = by_norm_path.keys().cloned().collect();
    for path in all_paths {
        let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        for prefix_len in 1..segments.len() {
            let ancestor_path = segments[..prefix_len].join("/");
            if !by_norm_path.contains_key(&ancestor_path) {
                let parent_path = if prefix_len > 1 {
                    Some(segments[..prefix_len - 1].join("/"))
                } else {
                    None
                };
                let name = segments[prefix_len - 1].to_string();
                by_norm_path.insert(
                    ancestor_path.clone(),
                    Folder {
                        id: format!("{account_id}:__virtual__:{ancestor_path}"),
                        account_id: account_id.to_string(),
                        name,
                        remote_path: ancestor_path.clone(),
                        full_path: ancestor_path,
                        parent_path,
                        depth: (prefix_len - 1) as u32,
                        selectable: false,
                        has_children: true,
                        role: FolderRole::Custom,
                        unread_count: 0,
                        total_count: 0,
                        uid_validity: None,
                        has_new_messages: false,
                    },
                );
            }
        }
    }

    // Build parent -> children adjacency map.
    let mut children_map: HashMap<Option<String>, Vec<String>> = HashMap::new();
    let mut parents_with_children: HashSet<String> = HashSet::new();

    for (path, folder) in &by_norm_path {
        if let Some(ref p) = folder.parent_path {
            parents_with_children.insert(p.clone());
        }
        children_map
            .entry(folder.parent_path.clone())
            .or_default()
            .push(path.clone());
    }

    for (path, folder) in by_norm_path.iter_mut() {
        folder.has_children = parents_with_children.contains(path);
    }

    // Sort siblings at every level: system folders by semantic order, custom folders alphabetically.
    for siblings in children_map.values_mut() {
        siblings.sort_by(|a, b| {
            let fa = &by_norm_path[a];
            let fb = &by_norm_path[b];
            fa.role
                .sort_order()
                .cmp(&fb.role.sort_order())
                .then_with(|| fa.name.to_lowercase().cmp(&fb.name.to_lowercase()))
        });
    }

    // Depth-first traversal to emit flat list in exact visual tree order.
    let mut ordered = Vec::with_capacity(by_norm_path.len());
    fn visit(
        parent: Option<String>,
        children_map: &HashMap<Option<String>, Vec<String>>,
        by_norm_path: &HashMap<String, Folder>,
        ordered: &mut Vec<Folder>,
    ) {
        if let Some(kids) = children_map.get(&parent) {
            for path in kids {
                if let Some(folder) = by_norm_path.get(path) {
                    ordered.push(folder.clone());
                    visit(Some(path.clone()), children_map, by_norm_path, ordered);
                }
            }
        }
    }

    visit(None, &children_map, &by_norm_path, &mut ordered);
    ordered
}

/// Attachment metadata (binary payload stored encrypted separately in cache).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentMeta {
    pub id: String,
    pub message_id: String,
    pub filename: String,
    pub content_type: String,
    pub content_id: Option<String>,
    pub size_bytes: u64,
    pub is_inline: bool,
    pub is_cached: bool,
}

/// Full parsed attachment with bytes (used during ingestion and saving).
#[derive(Debug, Clone)]
pub struct AttachmentData {
    pub meta: AttachmentMeta,
    pub data: Vec<u8>,
}

/// Lightweight envelope shown in the message list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageEnvelope {
    pub id: String,
    pub account_id: String,
    pub folder_id: String,
    pub remote_uid: String,
    pub message_id_header: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub subject: String,
    pub from: Vec<EmailAddress>,
    pub to: Vec<EmailAddress>,
    pub cc: Vec<EmailAddress>,
    pub reply_to: Vec<EmailAddress>,
    pub date: DateTime<Utc>,
    pub snippet: String,
    pub flags: MessageFlags,
    pub has_attachments: bool,
    pub has_body_cached: bool,
    pub size_bytes: u64,
    pub is_pinned: bool,
    pub security: SecurityMetadata,
}

/// Decrypted full message body for the viewer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDetail {
    pub envelope: MessageEnvelope,
    pub text_body: Option<String>,
    pub html_body_sanitized: Option<String>,
    pub has_blocked_remote_images: bool,
    pub raw_html_available: bool,
    pub attachments: Vec<AttachmentMeta>,
}

/// Message priority level for outgoing mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessagePriority {
    High,
    Normal,
    Low,
}

impl Default for MessagePriority {
    fn default() -> Self {
        Self::Normal
    }
}

/// Attachment entry attached to a draft being composed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftAttachment {
    pub id: String,
    pub path: String,
    pub filename: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub is_inline: bool,
    pub content_id: Option<String>,
}

/// Full composer draft state (encrypted at rest when saved).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DraftMessage {
    pub id: String,
    pub account_id: String,
    pub from: Option<EmailAddress>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    pub is_html: bool,
    pub html_body: String,
    pub plain_body: String,
    pub attachments: Vec<DraftAttachment>,
    pub priority: MessagePriority,
    pub request_read_receipt: bool,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    #[serde(default)]
    pub remote_draft_uid: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl Default for DraftMessage {
    fn default() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            account_id: String::new(),
            from: None,
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: None,
            subject: String::new(),
            is_html: true,
            html_body: String::new(),
            plain_body: String::new(),
            attachments: Vec::new(),
            priority: MessagePriority::Normal,
            request_read_receipt: false,
            in_reply_to: None,
            references: Vec::new(),
            remote_draft_uid: None,
            updated_at: Utc::now(),
        }
    }
}

/// Contact entry for composer recipient autocomplete.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    pub name: Option<String>,
    pub email: String,
    pub use_count: u32,
    pub last_used_at: DateTime<Utc>,
}

/// Cache storage statistics reported to the user interface.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheStats {
    pub used_bytes: u64,
    pub max_bytes: u64,
    pub max_size_mb: u64,
    pub message_count: u64,
    pub cached_body_count: u64,
    pub attachment_count: u64,
    pub db_file_bytes: u64,
    pub cipher_name: String,
}

/// Auto-discovered provider settings.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderSettings {
    pub provider_name: String,
    pub incoming_protocol: IncomingProtocol,
    pub incoming_host: String,
    pub incoming_port: u16,
    pub incoming_tls: TlsMode,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_tls: TlsMode,
    pub jmap_url: Option<String>,
    pub username_hint: String,
    #[serde(default)]
    pub recommended_auth: AuthMethod,
    #[serde(default)]
    pub oauth_provider_id: Option<String>,
}

/// Workspace layout arrangement for the main mail window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    /// Sidebar | Message List | Reading Pane side-by-side (vertical split).
    ClassicThreeColumn,
    /// Sidebar | Message List on top, Reading Pane on bottom (horizontal split).
    HorizontalSplit,
    /// Sidebar | Focused single main pane toggling between Message List and Reading Pane.
    CompactTwoPane,
}

impl Default for LayoutMode {
    fn default() -> Self {
        Self::ClassicThreeColumn
    }
}

/// Row density for the message list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageDensity {
    Compact,
    Comfortable,
    Relaxed,
}

impl Default for MessageDensity {
    fn default() -> Self {
        Self::Comfortable
    }
}

/// Reading pane body background override (for HTML emails that assume light/dark paper).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReaderBackground {
    /// Follow the active application / KDE theme.
    Theme,
    /// Crisp light canvas (`#ffffff` background, dark text).
    Light,
    /// Comfortable dark canvas (`#16181d` background, light text).
    Dark,
}

impl Default for ReaderBackground {
    fn default() -> Self {
        Self::Theme
    }
}

/// Complete UI color theme definition (used for built-in, KDE `.colors`, and custom TOML themes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeDefinition {
    pub id: String,
    pub name: String,
    /// Source category: "system", "builtin", "kde", or "custom".
    pub source: String,
    pub is_dark: bool,
    /// When true, the UI inherits the native KDE Plasma / OS palette instead of overriding.
    #[serde(default)]
    pub follow_system: bool,
    pub window_bg: String,
    pub view_bg: String,
    pub alternate_bg: String,
    pub sidebar_bg: String,
    pub text: String,
    pub muted_text: String,
    pub accent: String,
    pub accent_text: String,
    pub border: String,
    pub positive: String,
    pub warning: String,
    pub negative: String,
}

/// Metadata for an OAuth2-capable mail service shown in the Web Sign-In wizard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthProviderDescriptor {
    pub id: String,
    pub name: String,
    pub domains: Vec<String>,
    pub auth_url: String,
    pub token_url: String,
    pub scopes: Vec<String>,
    pub default_imap_host: String,
    pub default_imap_port: u16,
    pub default_imap_tls: TlsMode,
    pub default_smtp_host: String,
    pub default_smtp_port: u16,
    pub default_smtp_tls: TlsMode,
    pub has_env_client_id: bool,
    pub setup_hint: String,
}

/// Stored OAuth2 token bundle persisted encrypted inside the OS Keyring / Vault.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthTokenBundle {
    pub provider_id: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ts: Option<i64>,
    pub token_url: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub scope: Option<String>,
    pub email_hint: Option<String>,
}

impl OAuthTokenBundle {
    /// Returns true if the token is expired or within 90 seconds of expiry.
    pub fn needs_refresh(&self) -> bool {
        match self.expires_at_ts {
            Some(ts) => Utc::now().timestamp() + 90 >= ts,
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_folder(remote: &str, role: FolderRole, selectable: bool) -> Folder {
        Folder {
            id: format!("a1:{remote}"),
            account_id: "a1".into(),
            name: remote.rsplit('/').next().unwrap_or(remote).into(),
            remote_path: remote.into(),
            full_path: remote.into(),
            parent_path: None,
            depth: 0,
            selectable,
            has_children: false,
            role,
            unread_count: 0,
            total_count: 0,
            uid_validity: None,
            has_new_messages: false,
        }
    }

    #[test]
    fn organizes_gmail_folders_and_synthesizes_missing_parents() {
        let raw = vec![
            mk_folder("Work/Clients/Acme", FolderRole::Custom, true),
            mk_folder("[Gmail]/Sent Mail", FolderRole::Sent, true),
            mk_folder("[Gmail]/Starred", FolderRole::Starred, true),
            mk_folder("[Gmail]", FolderRole::Custom, false),
            mk_folder("INBOX", FolderRole::Inbox, true),
            mk_folder("Personal/Receipts", FolderRole::Custom, true),
            mk_folder("Personal", FolderRole::Custom, true),
        ];

        let tree = organize_folder_hierarchy("a1", raw);
        let summary: Vec<(&str, u32, bool, bool)> = tree
            .iter()
            .map(|f| (f.name.as_str(), f.depth, f.selectable, f.has_children))
            .collect();

        assert_eq!(
            summary,
            vec![
                ("Inbox", 0, true, false),
                ("Starred", 0, true, false),
                ("Sent Mail", 0, true, false),
                ("Personal", 0, true, true),
                ("Receipts", 1, true, false),
                ("Work", 0, false, true),
                ("Clients", 1, false, true),
                ("Acme", 2, true, false),
            ]
        );
    }
}

