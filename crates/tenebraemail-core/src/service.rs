use crate::cache::{CachedBodyPayload, EncryptedCache};
use crate::composer::{
    build_rfc5322_draft_bytes, build_rfc5322_message, draft_attachment_from_path, prepare_draft,
    should_warn_missing_attachment, ComposeMode,
};
use crate::config::{
    AccountConfig, AppConfig, AppPaths, AppearanceConfig, CacheConfig, ComposerConfig,
    SecurityConfig, WindowStateConfig,
};
use crate::crypto::SecretManager;
use crate::error::{MailError, Result};
use crate::mime::parse_raw_email;
use crate::models::{
    AuthMethod, CacheStats, Contact, DraftAttachment, DraftMessage, EmailAddress, Folder,
    FolderRole, IncomingProtocol, LayoutMode, MessageDetail, MessageEnvelope, MessageFlags,
    OAuthProviderDescriptor, OAuthTokenBundle, ProviderSettings, ReaderBackground,
    SecurityMetadata, SyncReport, ThemeDefinition,
};
use crate::protocols::{autoconfig, imap, jmap, oauth2, pop3, smtp};
use crate::sanitize::{sanitize_attachment_filename, sanitize_email_html};
use crate::theme;
use chrono::Utc;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub const LOCAL_WELCOME_ACCOUNT_ID: &str = "local";

/// High-level mail engine orchestrating configuration, OS keyring/crypto,
/// encrypted local SQLite cache, protocols (IMAP/POP3/SMTP/JMAP), and composer.
pub struct MailService {
    paths: AppPaths,
    config: RwLock<AppConfig>,
    secrets: RwLock<SecretManager>,
    cache: RwLock<Option<Arc<EncryptedCache>>>,
}

impl MailService {
    /// Opens TenebraeMail using the standard platform config directory:
    /// - Linux: `$HOME/.config/tenebraemail/` (or `$XDG_CONFIG_HOME/tenebraemail/`)
    /// - Windows: `%APPDATA%\tenebraemail\`
    pub fn open_default() -> Result<Self> {
        let paths = AppPaths::resolve()?;
        Self::open_at(paths, true)
    }

    /// Opens TenebraeMail at a specific directory (great for tests or portable mode).
    pub fn open_at(paths: AppPaths, allow_os_keyring: bool) -> Result<Self> {
        let config = AppConfig::load_or_create(&paths)?;
        let cache_dir = paths.ensure_dirs(config.cache.custom_cache_dir.as_deref())?;
        let secrets = SecretManager::init(paths.vault_file.clone(), allow_os_keyring)?;

        let cache = if !secrets.is_locked() {
            let cipher = secrets.cipher()?.clone();
            let opened = match EncryptedCache::open(
                &cache_dir,
                cipher.clone(),
                config.cache.max_size_mb,
            ) {
                Ok(c) => c,
                Err(MailError::Crypto(reason)) => {
                    // The local mail cache was encrypted with a previous/replaced key (e.g. OS
                    // keyring reset). Since this is a local cache and accounts live in config.toml,
                    // safely rebuild the encrypted cache DB rather than crashing on startup.
                    tracing::warn!(
                        "Encrypted cache key mismatch ({reason}); rebuilding local encrypted cache database"
                    );
                    for name in ["mail_cache.db", "mail_cache.db-wal", "mail_cache.db-shm"] {
                        let p = cache_dir.join(name);
                        if p.exists() {
                            let _ = std::fs::remove_file(&p);
                        }
                    }
                    EncryptedCache::open(&cache_dir, cipher, config.cache.max_size_mb)?
                }
                Err(e) => return Err(e),
            };
            Some(Arc::new(opened))
        } else {
            None
        };

        let svc = Self {
            paths,
            config: RwLock::new(config),
            secrets: RwLock::new(secrets),
            cache: RwLock::new(cache),
        };

        // Seed helpful encrypted welcome email if unlocked and no accounts exist yet.
        if !svc.is_locked() && svc.accounts().is_empty() {
            let _ = svc.seed_welcome_message();
        }
        Ok(svc)
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn config_snapshot(&self) -> AppConfig {
        self.config
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn is_locked(&self) -> bool {
        self.secrets
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .is_locked()
    }

    pub fn keyring_backend_name(&self) -> String {
        self.secrets
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .backend()
            .display_name()
    }

    fn require_cache(&self) -> Result<Arc<EncryptedCache>> {
        self.cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or(MailError::VaultLocked)
    }

    /// Unlocks a master-password-protected vault and opens the encrypted local cache.
    pub fn unlock_vault(&self, password: &str) -> Result<()> {
        let cipher = {
            let mut secrets = self.secrets.write().unwrap_or_else(|e| e.into_inner());
            secrets.unlock_with_master_password(password)?;
            secrets.cipher()?.clone()
        };
        let cfg = self.config_snapshot();
        let cache_dir = self
            .paths
            .ensure_dirs(cfg.cache.custom_cache_dir.as_deref())?;
        let opened = Arc::new(EncryptedCache::open(
            &cache_dir,
            cipher,
            cfg.cache.max_size_mb,
        )?);
        *self.cache.write().unwrap_or_else(|e| e.into_inner()) = Some(opened);
        Ok(())
    }

    /// Enables Argon2id master-password protection for the local encryption key.
    pub fn enable_master_password(&self, new_password: &str) -> Result<()> {
        {
            let mut secrets = self.secrets.write().unwrap_or_else(|e| e.into_inner());
            secrets.enable_master_password(new_password)?;
        }
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        cfg.security.master_password_enabled = true;
        cfg.save(&self.paths)?;
        Ok(())
    }

    // --- Accounts ---

    pub fn accounts(&self) -> Vec<AccountConfig> {
        self.config_snapshot().accounts
    }

    pub async fn autodiscover(&self, email: &str) -> Result<ProviderSettings> {
        autoconfig::autodiscover(email).await
    }

    pub fn add_or_update_account(
        &self,
        mut account: AccountConfig,
        secret: Option<&str>,
    ) -> Result<AccountConfig> {
        if account.id.trim().is_empty() {
            account.id = uuid::Uuid::new_v4().to_string();
        }
        if account.username.trim().is_empty() {
            account.username = account.email.clone();
        }
        account.validate()?;

        if let Some(sec) = secret {
            if !sec.is_empty() {
                let secrets = self.secrets.read().unwrap_or_else(|e| e.into_inner());
                secrets.set_account_secret(&account.id, sec)?;
            }
        }

        {
            let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = cfg.find_account_mut(&account.id) {
                *existing = account.clone();
            } else {
                cfg.accounts.push(account.clone());
            }
            cfg.save(&self.paths)?;
        }

        if let Ok(cache) = self.require_cache() {
            cache.ensure_default_folders(&account.id)?;
        }
        Ok(account)
    }

    pub fn delete_account(&self, account_id: &str) -> Result<()> {
        {
            let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
            cfg.accounts.retain(|a| a.id != account_id);
            cfg.save(&self.paths)?;
        }
        {
            let secrets = self.secrets.read().unwrap_or_else(|e| e.into_inner());
            let _ = secrets.delete_account_secret(account_id);
        }
        if let Ok(cache) = self.require_cache() {
            cache.delete_account_data(account_id)?;
        }
        Ok(())
    }

    /// Updates the automatic new-mail check interval (in seconds; 0 = manual only) for one account.
    pub fn set_account_check_interval(
        &self,
        account_id: &str,
        interval_secs: u64,
    ) -> Result<AccountConfig> {
        let clamped = if interval_secs == 0 {
            0
        } else {
            interval_secs.clamp(60, 86_400)
        };
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        let account = cfg
            .find_account_mut(account_id)
            .ok_or_else(|| MailError::NotFound(format!("Account {account_id}")))?;
        account.check_interval_secs = clamped;
        let updated = account.clone();
        cfg.save(&self.paths)?;
        Ok(updated)
    }

    /// Returns whether desktop new-mail notifications should be emitted for `account_id`.
    /// Requires both the global master notification switch and the account's own setting.
    pub fn should_notify_for_account(&self, account_id: &str) -> bool {
        let cfg = self.config_snapshot();
        if !cfg.appearance.notifications_enabled {
            return false;
        }
        cfg.find_account(account_id)
            .map(|a| a.notifications_enabled)
            .unwrap_or(true)
    }

    /// Enables or disables desktop notifications for a single account.
    /// If enabling notifications for an account while the global master switch is off,
    /// the global switch is also re-enabled so the account can notify immediately.
    pub fn set_account_notifications_enabled(
        &self,
        account_id: &str,
        enabled: bool,
    ) -> Result<AccountConfig> {
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        let account = cfg
            .find_account_mut(account_id)
            .ok_or_else(|| MailError::NotFound(format!("Account {account_id}")))?;
        account.notifications_enabled = enabled;
        let updated = account.clone();
        if enabled {
            cfg.appearance.notifications_enabled = true;
        }
        cfg.save(&self.paths)?;
        Ok(updated)
    }

    /// Enables or disables desktop notifications globally and across all configured accounts.
    pub fn set_all_notifications_enabled(&self, enabled: bool) -> Result<()> {
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        cfg.appearance.notifications_enabled = enabled;
        for acct in &mut cfg.accounts {
            acct.notifications_enabled = enabled;
        }
        cfg.save(&self.paths)?;
        Ok(())
    }

    /// Merges newly discovered aliases (e.g. from JMAP `Identity/get`) into an account
    /// without dropping manually added aliases, and persists to `config.toml`.
    pub fn merge_discovered_aliases(
        &self,
        account_id: &str,
        discovered: Vec<crate::config::AccountAlias>,
    ) -> Result<Vec<crate::config::AccountAlias>> {
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        let account = cfg
            .find_account_mut(account_id)
            .ok_or_else(|| MailError::NotFound(format!("Account {account_id}")))?;
        let primary_lower = account.email.trim().to_ascii_lowercase();
        for new_al in discovered {
            let lower = new_al.email.trim().to_ascii_lowercase();
            if lower.is_empty() || lower == primary_lower {
                continue;
            }
            if let Some(existing) = account
                .aliases
                .iter_mut()
                .find(|a| a.email.trim().eq_ignore_ascii_case(&lower))
            {
                if existing.display_name.trim().is_empty() && !new_al.display_name.trim().is_empty()
                {
                    existing.display_name = new_al.display_name;
                }
                if existing.jmap_identity_id.is_none() {
                    existing.jmap_identity_id = new_al.jmap_identity_id;
                }
                if existing.reply_to.is_none() {
                    existing.reply_to = new_al.reply_to;
                }
                if existing.signature_plain.is_none() {
                    existing.signature_plain = new_al.signature_plain;
                }
            } else {
                account.aliases.push(new_al);
            }
        }
        let result = account.aliases.clone();
        cfg.save(&self.paths)?;
        Ok(result)
    }

    /// Resolves a JMAP session URL for alias discovery if the account uses JMAP or is hosted on
    /// a JMAP-capable provider like Fastmail (including custom domains connected via IMAP).
    fn static_jmap_url_for_account(account: &AccountConfig) -> Option<String> {
        if let Some(ref url) = account.jmap_url {
            if !url.trim().is_empty() {
                return Some(url.trim().to_string());
            }
        }
        if autoconfig::is_fastmail_host(&account.incoming_host)
            || autoconfig::is_fastmail_host(&account.smtp_host)
        {
            return Some("https://api.fastmail.com/jmap/session".to_string());
        }
        if account.incoming_protocol == IncomingProtocol::Jmap {
            return Some(jmap::session_url(account));
        }
        None
    }

    /// Actively fetches sender aliases from the remote server when supported (JMAP `Identity/get`,
    /// including Fastmail accounts configured via JMAP or IMAP with custom domains).
    /// Returns the merged alias list.
    pub async fn sync_account_aliases(
        &self,
        account_id: &str,
    ) -> Result<Vec<crate::config::AccountAlias>> {
        let cfg = self.config_snapshot();
        let mut account = cfg
            .find_account(account_id)
            .cloned()
            .ok_or_else(|| MailError::NotFound(format!("Account '{account_id}' not found")))?;

        let resolved_url = match Self::static_jmap_url_for_account(&account) {
            Some(url) => Some(url),
            None => autoconfig::discover_jmap_session_url(&account.email).await,
        };

        let Some(jmap_url) = resolved_url else {
            return Err(MailError::Validation(
                "Automatic alias discovery is supported for JMAP / Fastmail accounts. For other IMAP/POP3 providers, add aliases manually below.".to_string(),
            ));
        };

        let persist_jmap_url = account.jmap_url.as_deref().unwrap_or("").trim().is_empty();
        account.jmap_url = Some(jmap_url.clone());

        let secret = self.resolve_account_secret(&account).await?;
        let discovered = match jmap::list_identities(&account, &secret, cfg.security.strict_tls)
            .await
        {
            Ok(list) => list,
            Err(e) => {
                let err_str = e.to_string();
                if err_str.contains("401") || err_str.contains("403") {
                    return Err(MailError::Jmap(format!(
                        "Could not authenticate with JMAP ({jmap_url}) to fetch aliases ({err_str}). On Fastmail, ensure your App Password allows JMAP/All access or switch this account to JMAP with an API Token (Email + Submission scopes)."
                    )));
                }
                return Err(e);
            }
        };

        if persist_jmap_url {
            let mut wcfg = self.config.write().unwrap_or_else(|e| e.into_inner());
            if let Some(a) = wcfg.find_account_mut(account_id) {
                a.jmap_url = Some(jmap_url);
                let _ = wcfg.save(&self.paths);
            }
        }
        self.merge_discovered_aliases(account_id, discovered)
    }

    /// Tests both incoming (IMAP/POP3/JMAP) and outgoing (SMTP) connections.
    pub async fn test_account_connection(
        &self,
        account: &AccountConfig,
        secret_override: Option<&str>,
    ) -> Result<String> {
        account.validate()?;
        let secret = match secret_override {
            Some(s) if !s.is_empty() => {
                if let Ok(bundle) = serde_json::from_str::<OAuthTokenBundle>(s) {
                    bundle.access_token
                } else {
                    s.to_string()
                }
            }
            _ => self.resolve_account_secret(account).await?,
        };
        let strict_tls = self.config_snapshot().security.strict_tls;

        let in_msg = match account.incoming_protocol {
            IncomingProtocol::Imap => imap::test_connection(account, &secret, strict_tls).await?,
            IncomingProtocol::Pop3 => pop3::test_connection(account, &secret, strict_tls).await?,
            IncomingProtocol::Jmap => jmap::test_connection(account, &secret, strict_tls).await?,
        };

        if account.incoming_protocol == IncomingProtocol::Jmap && account.smtp_host.trim().is_empty()
        {
            return Ok(in_msg);
        }

        let out_msg = smtp::test_connection(account, &secret, strict_tls).await?;
        Ok(format!("{in_msg}\n{out_msg}"))
    }

    pub fn oauth_providers(&self) -> Vec<OAuthProviderDescriptor> {
        oauth2::known_oauth_providers()
    }

    /// Persists an `OAuthTokenBundle` securely inside the OS Keyring / encrypted vault.
    pub fn store_oauth_bundle(&self, account_id: &str, bundle: &OAuthTokenBundle) -> Result<()> {
        let serialized = serde_json::to_string(bundle)?;
        let secrets = self.secrets.read().unwrap_or_else(|e| e.into_inner());
        secrets.set_account_secret(account_id, &serialized)
    }

    /// Resolves an account's password or valid OAuth2 access token, transparently refreshing
    /// expired OAuth2 tokens via `refresh_token` and updating the OS Keyring / vault.
    pub async fn resolve_account_secret(&self, account: &AccountConfig) -> Result<String> {
        let stored = self
            .get_account_secret(&account.id)?
            .ok_or_else(|| {
                MailError::Keyring(format!("No credentials stored for {}", account.email))
            })?;

        if account.auth_method == AuthMethod::OAuth2 {
            if let Ok(bundle) = serde_json::from_str::<OAuthTokenBundle>(&stored) {
                if bundle.needs_refresh() {
                    let strict_tls = self.config_snapshot().security.strict_tls;
                    let refreshed = oauth2::refresh_access_token(&bundle, strict_tls).await?;
                    let _ = self.store_oauth_bundle(&account.id, &refreshed);
                    return Ok(refreshed.access_token);
                }
                return Ok(bundle.access_token);
            }
        }
        Ok(stored)
    }

    fn get_account_secret(&self, account_id: &str) -> Result<Option<String>> {
        let secrets = self.secrets.read().unwrap_or_else(|e| e.into_inner());
        Ok(secrets
            .get_account_secret(account_id)?
            .map(|z| z.to_string()))
    }

    // --- Folders & Sync ---

    pub fn list_folders(&self, account_id: &str) -> Result<Vec<Folder>> {
        let cache = self.require_cache()?;
        cache.ensure_default_folders(account_id)
    }

    /// Synchronizes folders and messages for an account across IMAP, POP3, or JMAP.
    /// Returns a `SyncReport` describing newly cached messages and genuinely new,
    /// unread, notifiable mail (excluding Spam/Trash/Sent/Drafts and previously notified items).
    pub async fn sync_account(&self, account_id: &str, max_fetch: usize) -> Result<SyncReport> {
        if account_id == LOCAL_WELCOME_ACCOUNT_ID {
            return Ok(SyncReport::default());
        }
        let cfg = self.config_snapshot();
        let account = cfg
            .find_account(account_id)
            .cloned()
            .ok_or_else(|| MailError::NotFound(format!("Account '{account_id}' not found")))?;
        let secret = self.resolve_account_secret(&account).await?;
        let cache = self.require_cache()?;
        let strict_tls = cfg.security.strict_tls;
        let cache_atts = cfg.cache.cache_attachments;
        let max_att_bytes = cfg.cache.max_single_attachment_mb * 1024 * 1024;

        let report = match account.incoming_protocol {
            IncomingProtocol::Imap => {
                let (remote_folders, msgs, status_counts) = imap::sync_account_single_session(
                    &account,
                    &secret,
                    max_fetch,
                    strict_tls,
                    |folder_id| {
                        cache
                            .highest_numeric_uid(&account.id, folder_id)
                            .unwrap_or(0)
                    },
                )
                .await?;
                let cache_w = cache.clone();
                let acct_id_w = account.id.clone();
                let rep = tokio::task::spawn_blocking(move || -> Result<SyncReport> {
                    cache_w.sync_remote_folder_list(&acct_id_w, &remote_folders)?;
                    let rep = cache_w.upsert_synced_messages(
                        &acct_id_w,
                        &msgs,
                        cache_atts,
                        max_att_bytes,
                        true,
                    )?;
                    cache_w.set_folder_counts_batch(&status_counts)?;
                    Ok(rep)
                })
                .await
                .map_err(|e| MailError::Cache(format!("Cache write task failed: {e}")))??;
                // For IMAP accounts hosted on a JMAP-capable provider (e.g. Fastmail custom domains),
                // automatically discover sending identities / aliases via JMAP Identity/get.
                if let Some(jmap_url) = Self::static_jmap_url_for_account(&account) {
                    let mut jmap_acct = account.clone();
                    jmap_acct.jmap_url = Some(jmap_url);
                    match jmap::list_identities(&jmap_acct, &secret, strict_tls).await {
                        Ok(remote_aliases) => {
                            let count = remote_aliases.len();
                            if let Ok(merged) =
                                self.merge_discovered_aliases(&account.id, remote_aliases)
                            {
                                tracing::info!(
                                    "Discovered {} JMAP alias(es) for IMAP account {} ({} total)",
                                    count,
                                    account.email,
                                    merged.len()
                                );
                            }
                        }
                        Err(e) => {
                            tracing::debug!(
                                "Optional JMAP alias discovery skipped for IMAP account {}: {e}",
                                account.email
                            );
                        }
                    }
                }
                rep
            }
            IncomingProtocol::Pop3 => {
                let folders = cache.ensure_default_folders(&account.id)?;
                let inbox = folders
                    .into_iter()
                    .find(|f| f.role == FolderRole::Inbox)
                    .ok_or_else(|| MailError::Cache("Missing Inbox folder".into()))?;

                let fetched = pop3::fetch_new_messages(
                    &account,
                    &secret,
                    &inbox.id,
                    max_fetch,
                    strict_tls,
                    |uidl| cache.is_pop3_uidl_seen(&account.id, uidl).unwrap_or(false),
                )
                .await?;

                let (uidls, parsed_msgs): (Vec<String>, Vec<_>) = fetched.into_iter().unzip();
                let cache_w = cache.clone();
                let acct_id_w = account.id.clone();
                tokio::task::spawn_blocking(move || -> Result<SyncReport> {
                    let rep = cache_w.upsert_synced_messages(
                        &acct_id_w,
                        &parsed_msgs,
                        cache_atts,
                        max_att_bytes,
                        true,
                    )?;
                    for uidl in uidls {
                        cache_w.mark_pop3_uidl_seen(&acct_id_w, &uidl)?;
                    }
                    Ok(rep)
                })
                .await
                .map_err(|e| MailError::Cache(format!("Cache write task failed: {e}")))??
            }
            IncomingProtocol::Jmap => {
                let (remote_folders, remote_aliases, all_msgs, status_counts) =
                    jmap::sync_account_single_session(&account, &secret, max_fetch, strict_tls)
                        .await?;
                if !remote_aliases.is_empty() {
                    let _ = self.merge_discovered_aliases(&account.id, remote_aliases);
                }
                let cache_w = cache.clone();
                let acct_id_w = account.id.clone();
                tokio::task::spawn_blocking(move || -> Result<SyncReport> {
                    cache_w.sync_remote_folder_list(&acct_id_w, &remote_folders)?;
                    let rep = cache_w.upsert_synced_messages(
                        &acct_id_w,
                        &all_msgs,
                        cache_atts,
                        max_att_bytes,
                        true,
                    )?;
                    cache_w.set_folder_counts_batch(&status_counts)?;
                    Ok(rep)
                })
                .await
                .map_err(|e| MailError::Cache(format!("Cache write task failed: {e}")))??
            }
        };

        Ok(report)
    }

    /// Synchronizes a specific folder on demand (e.g. when opening Spam, Trash, Archive, or a custom label).
    pub async fn sync_folder(
        &self,
        account_id: &str,
        folder_id: &str,
        max_fetch: usize,
    ) -> Result<usize> {
        if account_id == LOCAL_WELCOME_ACCOUNT_ID {
            return Ok(0);
        }
        let cfg = self.config_snapshot();
        let account = cfg
            .find_account(account_id)
            .cloned()
            .ok_or_else(|| MailError::NotFound(format!("Account '{account_id}' not found")))?;
        let cache = self.require_cache()?;
        let Some(folder) = cache
            .list_folders(account_id)?
            .into_iter()
            .find(|f| f.id == folder_id && f.selectable)
        else {
            return Ok(0);
        };
        let secret = self.resolve_account_secret(&account).await?;
        let strict_tls = cfg.security.strict_tls;
        let cache_atts = cfg.cache.cache_attachments;
        let max_att_bytes = cfg.cache.max_single_attachment_mb * 1024 * 1024;

        let msgs = match account.incoming_protocol {
            IncomingProtocol::Imap => {
                let since_uid = cache.highest_numeric_uid(&account.id, &folder.id)?;
                imap::fetch_folder_messages(
                    &account,
                    &secret,
                    &folder,
                    since_uid,
                    max_fetch,
                    strict_tls,
                )
                .await?
            }
            IncomingProtocol::Jmap => {
                jmap::fetch_folder_messages(&account, &secret, &folder, max_fetch, strict_tls)
                    .await?
            }
            IncomingProtocol::Pop3 => return Ok(0),
        };

        let cache_w = cache.clone();
        let count = tokio::task::spawn_blocking(move || {
            cache_w.upsert_messages_batch(&msgs, cache_atts, max_att_bytes)
        })
        .await
        .map_err(|e| MailError::Cache(format!("Cache write task failed: {e}")))??;
        Ok(count)
    }

    /// Returns how many messages are currently cached locally for `(account_id, folder_id)`.
    pub fn count_folder_messages(&self, account_id: &str, folder_id: &str) -> Result<u32> {
        self.require_cache()?
            .count_folder_messages(account_id, folder_id)
    }

    /// Fetches the next page of older messages from the remote server (IMAP or JMAP) when the
    /// user scrolls near the bottom of the message list, storing them in the encrypted cache.
    ///
    /// Returns `(newly_cached_count, has_more_older_on_server)`.
    pub async fn fetch_older_folder_messages(
        &self,
        account_id: &str,
        folder_id: &str,
        already_loaded: usize,
        page_size: usize,
    ) -> Result<(usize, bool)> {
        if account_id == LOCAL_WELCOME_ACCOUNT_ID || folder_id.is_empty() || page_size == 0 {
            return Ok((0, false));
        }
        let cfg = self.config_snapshot();
        let Some(account) = cfg.find_account(account_id).cloned() else {
            return Ok((0, false));
        };
        let cache = self.require_cache()?;
        let Some(folder) = cache
            .list_folders(account_id)?
            .into_iter()
            .find(|f| f.id == folder_id && f.selectable)
        else {
            return Ok((0, false));
        };
        let strict_tls = cfg.security.strict_tls;
        let cache_atts = cfg.cache.cache_attachments;
        let max_att_bytes = cfg.cache.max_single_attachment_mb * 1024 * 1024;

        match account.incoming_protocol {
            IncomingProtocol::Pop3 => Ok((0, false)),
            IncomingProtocol::Imap => {
                let secret = self.resolve_account_secret(&account).await?;
                let lowest_uid = cache.lowest_numeric_uid(&account.id, &folder.id)?;
                let (msgs, has_more) = match lowest_uid {
                    Some(uid) if uid > 1 => {
                        imap::fetch_older_folder_messages(
                            &account,
                            &secret,
                            &folder,
                            uid,
                            page_size,
                            strict_tls,
                        )
                        .await?
                    }
                    Some(_) => (Vec::new(), false),
                    None => {
                        let initial = imap::fetch_folder_messages(
                            &account,
                            &secret,
                            &folder,
                            0,
                            page_size,
                            strict_tls,
                        )
                        .await?;
                        let more = initial.len() >= page_size;
                        (initial, more)
                    }
                };
                if msgs.is_empty() {
                    return Ok((0, false));
                }
                let cache_w = cache.clone();
                let count = tokio::task::spawn_blocking(move || {
                    cache_w.upsert_messages_batch(&msgs, cache_atts, max_att_bytes)
                })
                .await
                .map_err(|e| MailError::Cache(format!("Cache write task failed: {e}")))??;
                Ok((count, has_more))
            }
            IncomingProtocol::Jmap => {
                let secret = self.resolve_account_secret(&account).await?;
                let (msgs, has_more) = jmap::fetch_folder_messages_page(
                    &account,
                    &secret,
                    &folder,
                    already_loaded,
                    page_size,
                    strict_tls,
                )
                .await?;
                if msgs.is_empty() {
                    return Ok((0, false));
                }
                let cache_w = cache.clone();
                let count = tokio::task::spawn_blocking(move || {
                    cache_w.upsert_messages_batch(&msgs, cache_atts, max_att_bytes)
                })
                .await
                .map_err(|e| MailError::Cache(format!("Cache write task failed: {e}")))??;
                Ok((count, has_more))
            }
        }
    }

    // --- Messages & Attachments ---

    pub fn list_messages(
        &self,
        account_id: &str,
        folder_id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<MessageEnvelope>> {
        let cache = self.require_cache()?;
        cache.list_messages(account_id, folder_id, limit, offset)
    }

    pub fn get_message_envelope(&self, message_id: &str) -> Result<Option<MessageEnvelope>> {
        self.require_cache()?.get_message_envelope(message_id)
    }

    pub fn get_messages_meta_batch(
        &self,
        message_ids: &[String],
    ) -> Result<Vec<(String, String, String, String, MessageFlags)>> {
        self.require_cache()?.get_messages_meta_batch(message_ids)
    }

    pub fn search_messages(
        &self,
        account_id: Option<&str>,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MessageEnvelope>> {
        let cache = self.require_cache()?;
        cache.search_messages(account_id, query, limit)
    }

    /// Returns a decrypted, sanitized `MessageDetail` safe for rendering in the UI.
    pub fn get_message_detail(
        &self,
        message_id: &str,
        allow_remote_images: bool,
    ) -> Result<Option<MessageDetail>> {
        let cache = self.require_cache()?;
        let Some((envelope, body_opt, attachments)) = cache.get_message(message_id)? else {
            return Ok(None);
        };
        let sec = self.config_snapshot().security;
        let block_images = sec.block_remote_images && !allow_remote_images;

        let (text_body, html_body_sanitized, has_blocked_remote_images, raw_html_available) =
            match body_opt {
                Some(payload) => {
                    let raw_html_available = payload.raw_html_body.is_some();
                    let (sanitized, blocked) = match payload.raw_html_body {
                        Some(mut raw) => {
                            // Inline cached `cid:` raster images as `data:image/...;base64,...`
                            // with size & replacement caps to prevent memory-amplification bombs.
                            const MAX_INLINE_HTML_BYTES: usize = 12 * 1024 * 1024;
                            const MAX_REPLACEMENTS_PER_CID: usize = 8;
                            for att in &attachments {
                                if raw.len() >= MAX_INLINE_HTML_BYTES {
                                    break;
                                }
                                if att.is_inline && att.is_cached {
                                    if let Some(ref cid_raw) = att.content_id {
                                        let cid = cid_raw.trim();
                                        if cid.is_empty() {
                                            continue;
                                        }
                                        let ct = att.content_type.to_ascii_lowercase();
                                        if matches!(
                                            ct.as_str(),
                                            "image/png"
                                                | "image/jpeg"
                                                | "image/jpg"
                                                | "image/gif"
                                                | "image/webp"
                                        ) {
                                            let needle = format!("cid:{cid}");
                                            if !raw.contains(&needle) {
                                                continue;
                                            }
                                            if let Ok(Some((_, bytes))) =
                                                cache.get_attachment_data(&att.id)
                                            {
                                                if bytes.len() > 6 * 1024 * 1024 {
                                                    continue;
                                                }
                                                use base64::engine::general_purpose::STANDARD as B64;
                                                use base64::Engine;
                                                let data_uri =
                                                    format!("data:{ct};base64,{}", B64.encode(&bytes));
                                                raw = raw.replacen(
                                                    &needle,
                                                    &data_uri,
                                                    MAX_REPLACEMENTS_PER_CID,
                                                );
                                            }
                                        }
                                    }
                                }
                            }
                            let res =
                                sanitize_email_html(&raw, block_images, sec.strip_tracking_params);
                            (Some(res.html), res.blocked_remote_images)
                        }
                        None => (None, false),
                    };
                    (payload.text_body, sanitized, blocked, raw_html_available)
                }
                None => (None, None, false, false),
            };

        Ok(Some(MessageDetail {
            envelope,
            text_body,
            html_body_sanitized,
            has_blocked_remote_images,
            raw_html_available,
            attachments,
        }))
    }

    fn is_gmail_account(account: &AccountConfig, folders: &[Folder]) -> bool {
        account
            .incoming_host
            .to_ascii_lowercase()
            .contains("gmail.com")
            || account.oauth_provider.as_deref() == Some("google")
            || folders.iter().any(|f| {
                let p = f.remote_path.to_ascii_lowercase();
                p.starts_with("[gmail]/") || p.starts_with("[google mail]/")
            })
    }

    /// Commits message flag changes to the remote server FIRST (IMAP/JMAP), then updates
    /// the local encrypted cache (propagating across Gmail label siblings) and refreshes
    /// authoritative folder unread counts.
    pub async fn set_message_flags(&self, message_id: &str, flags: MessageFlags) -> Result<()> {
        let cache = self.require_cache()?;
        let meta_row = cache
            .get_messages_meta_batch(&[message_id.to_string()])?
            .into_iter()
            .next();
        let mut imap_status_updates: Vec<(String, u32, u32)> = Vec::new();

        if let Some((_, account_id, folder_id, remote_uid, _)) = meta_row {
            let cfg = self.config_snapshot();
            if let Some(account) = cfg.find_account(&account_id) {
                match account.incoming_protocol {
                    IncomingProtocol::Imap => {
                        let secret = self.resolve_account_secret(account).await?;
                        let account_folders = cache.list_folders(&account.id)?;
                        let remote_folder = account_folders
                            .iter()
                            .find(|f| f.id == folder_id)
                            .map(|f| f.remote_path.clone())
                            .unwrap_or_else(|| "INBOX".to_string());

                        // On Gmail (or IMAP accounts with an All Mail / Archive folder), check
                        // All Mail (and Inbox when toggling inside All Mail) for updated unread counts.
                        let mut status_targets: Vec<(String, String)> = Vec::new();
                        let is_gmail = Self::is_gmail_account(account, &account_folders);

                        if is_gmail {
                            for f in &account_folders {
                                if !f.selectable {
                                    continue;
                                }
                                let is_all_mail = f.role == FolderRole::Archive
                                    || f.remote_path.to_ascii_lowercase().contains("all mail")
                                    || f.remote_path.to_ascii_lowercase().contains("todos");
                                let is_inbox_when_editing_elsewhere =
                                    f.role == FolderRole::Inbox && f.remote_path != remote_folder;
                                if is_all_mail || is_inbox_when_editing_elsewhere {
                                    status_targets.push((f.id.clone(), f.remote_path.clone()));
                                }
                            }
                        }

                        let remote_status_paths: Vec<String> =
                            status_targets.iter().map(|(_, rp)| rp.clone()).collect();

                        let updated = imap::update_remote_flags_and_check_status(
                            account,
                            &secret,
                            &remote_folder,
                            &remote_uid,
                            flags,
                            &remote_status_paths,
                            cfg.security.strict_tls,
                        )
                        .await?;

                        for (remote_path, total, unseen) in updated {
                            if let Some((fid, _)) =
                                status_targets.iter().find(|(_, rp)| rp == &remote_path)
                            {
                                tracing::info!(
                                    "Updated folder '{}' unread count after flag change: {unseen} unread / {total} total",
                                    remote_path
                                );
                                imap_status_updates.push((fid.clone(), total, unseen));
                            }
                        }
                    }
                    IncomingProtocol::Jmap => {
                        let secret = self.resolve_account_secret(account).await?;
                        jmap::update_message_flags(
                            account,
                            &secret,
                            &remote_uid,
                            flags,
                            cfg.security.strict_tls,
                        )
                        .await?;
                    }
                    IncomingProtocol::Pop3 => {
                        // POP3 has no server-side read/star flags; local cache only.
                    }
                }
            }
        }

        cache.update_flags(message_id, flags)?;
        for (fid, total, unseen) in imap_status_updates {
            let _ = cache.set_folder_counts(&fid, total, unseen);
        }
        Ok(())
    }

    /// Marks a batch of messages as read/unread in a single remote session per folder
    /// and a single local SQLite transaction.
    pub async fn set_messages_read(&self, message_ids: &[String], seen: bool) -> Result<usize> {
        self.set_messages_single_flag_batch(message_ids, "\\Seen", "$seen", seen, |mut f| {
            f.seen = seen;
            f
        })
        .await
    }

    /// Stars/unstars a batch of messages in a single remote session per folder
    /// and a single local SQLite transaction.
    pub async fn set_messages_starred(
        &self,
        message_ids: &[String],
        flagged: bool,
    ) -> Result<usize> {
        self.set_messages_single_flag_batch(
            message_ids,
            "\\Flagged",
            "$flagged",
            flagged,
            |mut f| {
                f.flagged = flagged;
                f
            },
        )
        .await
    }

    async fn set_messages_single_flag_batch(
        &self,
        message_ids: &[String],
        imap_flag: &str,
        jmap_keyword: &str,
        add: bool,
        mutator: impl Fn(MessageFlags) -> MessageFlags,
    ) -> Result<usize> {
        if message_ids.is_empty() {
            return Ok(0);
        }
        let cache = self.require_cache()?;
        let metas = cache.get_messages_meta_batch(message_ids)?;
        if metas.is_empty() {
            return Ok(0);
        }

        // Group by (account_id, folder_id) so each folder commits in ONE remote session.
        let mut groups: std::collections::BTreeMap<(String, String), Vec<(String, String)>> =
            std::collections::BTreeMap::new();
        for (mid, acct_id, fld_id, uid, _flags) in metas {
            groups
                .entry((acct_id, fld_id))
                .or_default()
                .push((mid, uid));
        }

        let cfg = self.config_snapshot();
        let mut total_updated = 0usize;

        for ((acct_id, fld_id), items) in groups {
            let group_mids: Vec<String> = items.iter().map(|(m, _)| m.clone()).collect();
            let group_uids: Vec<String> = items.iter().map(|(_, u)| u.clone()).collect();
            let mut imap_status_updates: Vec<(String, u32, u32)> = Vec::new();

            if let Some(account) = cfg.find_account(&acct_id) {
                match account.incoming_protocol {
                    IncomingProtocol::Imap => {
                        let secret = self.resolve_account_secret(account).await?;
                        let account_folders = cache.list_folders(&account.id)?;
                        let remote_folder = account_folders
                            .iter()
                            .find(|f| f.id == fld_id)
                            .map(|f| f.remote_path.clone())
                            .unwrap_or_else(|| "INBOX".to_string());

                        let mut status_targets: Vec<(String, String)> = Vec::new();
                        status_targets.push((fld_id.clone(), remote_folder.clone()));
                        if Self::is_gmail_account(account, &account_folders) {
                            for f in &account_folders {
                                if !f.selectable {
                                    continue;
                                }
                                let is_all_mail = f.role == FolderRole::Archive
                                    || f.remote_path.to_ascii_lowercase().contains("all mail")
                                    || f.remote_path.to_ascii_lowercase().contains("todos");
                                let is_inbox = f.role == FolderRole::Inbox;
                                if (is_all_mail || is_inbox)
                                    && !status_targets.iter().any(|(_, rp)| rp == &f.remote_path)
                                {
                                    status_targets.push((f.id.clone(), f.remote_path.clone()));
                                }
                            }
                        }
                        let remote_status_paths: Vec<String> =
                            status_targets.iter().map(|(_, rp)| rp.clone()).collect();

                        let updated = imap::set_remote_flag_batch_and_check_status(
                            account,
                            &secret,
                            &remote_folder,
                            &group_uids,
                            imap_flag,
                            add,
                            &remote_status_paths,
                            cfg.security.strict_tls,
                        )
                        .await?;
                        for (remote_path, total, unseen) in updated {
                            if let Some((fid, _)) =
                                status_targets.iter().find(|(_, rp)| rp == &remote_path)
                            {
                                imap_status_updates.push((fid.clone(), total, unseen));
                            }
                        }
                    }
                    IncomingProtocol::Jmap => {
                        let secret = self.resolve_account_secret(account).await?;
                        jmap::set_messages_keyword(
                            account,
                            &secret,
                            &group_uids,
                            jmap_keyword,
                            add,
                            cfg.security.strict_tls,
                        )
                        .await?;
                    }
                    IncomingProtocol::Pop3 => {}
                }
            }

            cache.update_flags_batch(&group_mids, &mutator)?;
            for (fid, total, unseen) in imap_status_updates {
                let _ = cache.set_folder_counts(&fid, total, unseen);
            }
            total_updated += group_mids.len();
        }
        Ok(total_updated)
    }

    pub fn set_message_pinned(&self, message_id: &str, pinned: bool) -> Result<()> {
        self.require_cache()?.set_pinned(message_id, pinned)
    }

    pub fn move_message(&self, message_id: &str, target_folder_id: &str) -> Result<()> {
        self.require_cache()?
            .move_message(message_id, target_folder_id)
    }

    /// Commits a message deletion (move to Trash, or permanent delete if already in Trash)
    /// to the remote server FIRST (IMAP/JMAP/POP3), then updates the local encrypted cache
    /// and folder unread/total counts.
    ///
    /// Returns `Ok(true)` if moved to Trash, `Ok(false)` if permanently deleted.
    pub async fn delete_message(&self, message_id: &str) -> Result<bool> {
        let (_, moved_to_trash) = self.delete_messages(&[message_id.to_string()]).await?;
        Ok(moved_to_trash)
    }

    /// Commits a batch of message deletions (move to Trash, or permanent delete if already in Trash)
    /// in a single remote session per `(account, folder)` and a single local SQLite transaction.
    ///
    /// Returns `Ok((deleted_count, any_moved_to_trash))`.
    pub async fn delete_messages(&self, message_ids: &[String]) -> Result<(usize, bool)> {
        if message_ids.is_empty() {
            return Ok((0, false));
        }
        let cache = self.require_cache()?;
        let metas = cache.get_messages_meta_batch(message_ids)?;
        if metas.is_empty() {
            return Ok((0, false));
        }

        let mut groups: std::collections::BTreeMap<(String, String), Vec<(String, String)>> =
            std::collections::BTreeMap::new();
        for (mid, acct_id, fld_id, uid, _flags) in metas {
            groups
                .entry((acct_id, fld_id))
                .or_default()
                .push((mid, uid));
        }

        let cfg = self.config_snapshot();
        let mut total_deleted = 0usize;
        let mut any_moved_to_trash = false;

        for ((acct_id, fld_id), items) in groups {
            let group_mids: Vec<String> = items.iter().map(|(m, _)| m.clone()).collect();
            let group_uids: Vec<String> = items.iter().map(|(_, u)| u.clone()).collect();
            let folders = cache.list_folders(&acct_id)?;
            let trash_folder = folders
                .iter()
                .find(|f| f.role == FolderRole::Trash && f.selectable)
                .or_else(|| folders.iter().find(|f| f.role == FolderRole::Trash))
                .cloned();
            let in_trash = trash_folder
                .as_ref()
                .map(|t| t.id == fld_id)
                .unwrap_or(false);

            let Some(account) = cfg.find_account(&acct_id).cloned() else {
                // Local welcome/offline account
                if let Some(trash) = trash_folder {
                    if !in_trash {
                        cache.move_messages(&group_mids, &trash.id)?;
                        any_moved_to_trash = true;
                        total_deleted += group_mids.len();
                        continue;
                    }
                }
                cache.delete_messages_and_siblings(&group_mids, false, None)?;
                total_deleted += group_mids.len();
                continue;
            };

            match account.incoming_protocol {
                IncomingProtocol::Imap => {
                    let secret = self.resolve_account_secret(&account).await?;
                    let remote_folder = folders
                        .iter()
                        .find(|f| f.id == fld_id)
                        .map(|f| f.remote_path.clone())
                        .unwrap_or_else(|| "INBOX".to_string());
                    let trash_remote_path = if !in_trash {
                        trash_folder.as_ref().map(|t| t.remote_path.as_str())
                    } else {
                        None
                    };

                    let is_gmail = Self::is_gmail_account(&account, &folders);
                    let mut status_targets: Vec<(String, String)> = Vec::new();
                    status_targets.push((fld_id.clone(), remote_folder.clone()));
                    if let Some(ref tf) = trash_folder {
                        if tf.selectable && tf.remote_path != remote_folder {
                            status_targets.push((tf.id.clone(), tf.remote_path.clone()));
                        }
                    }
                    if is_gmail {
                        for f in &folders {
                            if !f.selectable {
                                continue;
                            }
                            let is_all_mail = f.role == FolderRole::Archive
                                || f.remote_path.to_ascii_lowercase().contains("all mail")
                                || f.remote_path.to_ascii_lowercase().contains("todos");
                            let is_inbox = f.role == FolderRole::Inbox;
                            if (is_all_mail || is_inbox)
                                && !status_targets.iter().any(|(_, rp)| rp == &f.remote_path)
                            {
                                status_targets.push((f.id.clone(), f.remote_path.clone()));
                            }
                        }
                    }
                    let remote_status_paths: Vec<String> =
                        status_targets.iter().map(|(_, rp)| rp.clone()).collect();

                    let updated_counts = imap::delete_or_trash_messages_and_check_status(
                        &account,
                        &secret,
                        &remote_folder,
                        &group_uids,
                        trash_remote_path,
                        &remote_status_paths,
                        cfg.security.strict_tls,
                    )
                    .await?;

                    cache.delete_messages_and_siblings(
                        &group_mids,
                        is_gmail && !in_trash,
                        trash_folder.as_ref().map(|t| t.id.as_str()),
                    )?;

                    for (remote_path, total, unseen) in updated_counts {
                        if let Some((fid, _)) =
                            status_targets.iter().find(|(_, rp)| rp == &remote_path)
                        {
                            let _ = cache.set_folder_counts(fid, total, unseen);
                        }
                    }
                    if trash_remote_path.is_some() {
                        any_moved_to_trash = true;
                    }
                }
                IncomingProtocol::Jmap => {
                    let secret = self.resolve_account_secret(&account).await?;
                    let trash_remote_id = if !in_trash {
                        trash_folder.as_ref().map(|t| t.remote_path.as_str())
                    } else {
                        None
                    };
                    jmap::delete_or_trash_messages(
                        &account,
                        &secret,
                        &group_uids,
                        trash_remote_id,
                        cfg.security.strict_tls,
                    )
                    .await?;
                    cache.delete_messages_and_siblings(&group_mids, false, None)?;
                    if trash_remote_id.is_some() {
                        any_moved_to_trash = true;
                    }
                }
                IncomingProtocol::Pop3 => {
                    if !in_trash {
                        if !account.pop3_leave_on_server {
                            let secret = self.resolve_account_secret(&account).await?;
                            let _ = pop3::delete_messages_by_uidls(
                                &account,
                                &secret,
                                &group_uids,
                                cfg.security.strict_tls,
                            )
                            .await?;
                        }
                        if let Some(trash) = trash_folder {
                            cache.move_messages(&group_mids, &trash.id)?;
                            any_moved_to_trash = true;
                            total_deleted += group_mids.len();
                            continue;
                        }
                    }
                    let secret = self.resolve_account_secret(&account).await?;
                    let _ = pop3::delete_messages_by_uidls(
                        &account,
                        &secret,
                        &group_uids,
                        cfg.security.strict_tls,
                    )
                    .await?;
                    cache.delete_messages_and_siblings(&group_mids, false, None)?;
                }
            }
            total_deleted += group_mids.len();
        }
        Ok((total_deleted, any_moved_to_trash))
    }

    /// Moves a batch of messages to `target_folder_id` on the remote server (IMAP `UID MOVE` /
    /// JMAP `Email/set`) and in the local encrypted cache in a single session per source folder.
    ///
    /// Returns the number of moved messages.
    pub async fn move_messages(
        &self,
        message_ids: &[String],
        target_folder_id: &str,
    ) -> Result<usize> {
        if message_ids.is_empty() || target_folder_id.is_empty() {
            return Ok(0);
        }
        let cache = self.require_cache()?;
        let metas = cache.get_messages_meta_batch(message_ids)?;
        if metas.is_empty() {
            return Ok(0);
        }

        let mut groups: std::collections::BTreeMap<(String, String), Vec<(String, String)>> =
            std::collections::BTreeMap::new();
        for (mid, acct_id, fld_id, uid, _flags) in metas {
            if fld_id == target_folder_id {
                continue;
            }
            groups
                .entry((acct_id, fld_id))
                .or_default()
                .push((mid, uid));
        }

        if groups.is_empty() {
            return Ok(0);
        }

        let cfg = self.config_snapshot();
        let mut total_moved = 0usize;

        for ((acct_id, fld_id), items) in groups {
            let group_mids: Vec<String> = items.iter().map(|(m, _)| m.clone()).collect();
            let group_uids: Vec<String> = items.iter().map(|(_, u)| u.clone()).collect();
            let folders = cache.list_folders(&acct_id)?;
            let Some(target_folder) = folders
                .iter()
                .find(|f| f.id == target_folder_id && f.selectable)
                .cloned()
            else {
                return Err(MailError::NotFound(format!(
                    "Target folder '{target_folder_id}' not found or not selectable"
                )));
            };

            let Some(account) = cfg.find_account(&acct_id).cloned() else {
                cache.move_messages(&group_mids, &target_folder.id)?;
                total_moved += group_mids.len();
                continue;
            };

            match account.incoming_protocol {
                IncomingProtocol::Imap => {
                    let secret = self.resolve_account_secret(&account).await?;
                    let remote_folder = folders
                        .iter()
                        .find(|f| f.id == fld_id)
                        .map(|f| f.remote_path.clone())
                        .unwrap_or_else(|| "INBOX".to_string());

                    let is_gmail = Self::is_gmail_account(&account, &folders);
                    let mut status_targets: Vec<(String, String)> = Vec::new();
                    status_targets.push((fld_id.clone(), remote_folder.clone()));
                    if target_folder.remote_path != remote_folder {
                        status_targets
                            .push((target_folder.id.clone(), target_folder.remote_path.clone()));
                    }
                    if is_gmail {
                        for f in &folders {
                            if !f.selectable {
                                continue;
                            }
                            let is_all_mail = f.role == FolderRole::Archive
                                || f.remote_path.to_ascii_lowercase().contains("all mail")
                                || f.remote_path.to_ascii_lowercase().contains("todos");
                            let is_inbox = f.role == FolderRole::Inbox;
                            if (is_all_mail || is_inbox)
                                && !status_targets.iter().any(|(_, rp)| rp == &f.remote_path)
                            {
                                status_targets.push((f.id.clone(), f.remote_path.clone()));
                            }
                        }
                    }
                    let remote_status_paths: Vec<String> =
                        status_targets.iter().map(|(_, rp)| rp.clone()).collect();

                    let updated_counts = imap::move_messages_and_check_status(
                        &account,
                        &secret,
                        &remote_folder,
                        &group_uids,
                        &target_folder.remote_path,
                        &remote_status_paths,
                        cfg.security.strict_tls,
                    )
                    .await?;

                    // Remove local copies from source (and Gmail non-target siblings if moving
                    // to Spam/Trash) so next folder view reflects authoritative remote UIDs.
                    if is_gmail
                        && matches!(target_folder.role, FolderRole::Junk | FolderRole::Trash)
                    {
                        cache.delete_messages_and_siblings(
                            &group_mids,
                            true,
                            Some(&target_folder.id),
                        )?;
                    } else {
                        cache.move_messages(&group_mids, &target_folder.id)?;
                    }

                    let batch_counts: Vec<(String, u32, u32)> = updated_counts
                        .into_iter()
                        .filter_map(|(remote_path, total, unseen)| {
                            status_targets
                                .iter()
                                .find(|(_, rp)| rp == &remote_path)
                                .map(|(fid, _)| (fid.clone(), total, unseen))
                        })
                        .collect();
                    let _ = cache.set_folder_counts_batch(&batch_counts);
                }
                IncomingProtocol::Jmap => {
                    let secret = self.resolve_account_secret(&account).await?;
                    jmap::move_messages(
                        &account,
                        &secret,
                        &group_uids,
                        &target_folder.remote_path,
                        cfg.security.strict_tls,
                    )
                    .await?;
                    cache.move_messages(&group_mids, &target_folder.id)?;
                }
                IncomingProtocol::Pop3 => {
                    cache.move_messages(&group_mids, &target_folder.id)?;
                }
            }

            total_moved += group_mids.len();
        }

        Ok(total_moved)
    }

    /// Marks one or more messages as Spam/Junk by moving them to the account's Junk/Spam folder
    /// (or back to Inbox if they are already in Spam/Junk).
    /// Returns `(moved_count, target_folder_name)`.
    pub async fn mark_messages_as_spam(&self, message_ids: &[String]) -> Result<(usize, String)> {
        if message_ids.is_empty() {
            return Ok((0, String::new()));
        }
        let cache = self.require_cache()?;
        let metas = cache.get_messages_meta_batch(message_ids)?;
        let Some((_, acct_id, src_fld_id, _, _)) = metas.first() else {
            return Ok((0, String::new()));
        };
        let folders = cache.list_folders(acct_id)?;
        let junk_folder = folders
            .iter()
            .find(|f| f.role == FolderRole::Junk && f.selectable)
            .or_else(|| folders.iter().find(|f| f.role == FolderRole::Junk))
            .cloned();

        let in_junk = junk_folder
            .as_ref()
            .map(|j| j.id == *src_fld_id)
            .unwrap_or(false);

        let target = if in_junk {
            folders
                .iter()
                .find(|f| f.role == FolderRole::Inbox && f.selectable)
                .cloned()
                .ok_or_else(|| MailError::NotFound("Inbox folder not found".to_string()))?
        } else {
            junk_folder.ok_or_else(|| {
                MailError::NotFound(
                    "No Spam / Junk folder found for this account".to_string(),
                )
            })?
        };

        let moved = self.move_messages(message_ids, &target.id).await?;
        Ok((moved, target.name))
    }

    /// Permanently empties the account's Trash folder on the remote server (IMAP/JMAP/POP3)
    /// and clears all locally cached Trash messages. Returns the number of removed messages.
    pub async fn empty_trash(&self, account_id: &str) -> Result<usize> {
        let cache = self.require_cache()?;
        let folders = cache.list_folders(account_id)?;
        let Some(trash_folder) = folders
            .iter()
            .find(|f| f.role == FolderRole::Trash && f.selectable)
            .or_else(|| folders.iter().find(|f| f.role == FolderRole::Trash))
            .cloned()
        else {
            return Ok(0);
        };

        let cfg = self.config_snapshot();
        let Some(account) = cfg.find_account(account_id).cloned() else {
            // Local welcome/offline account
            return cache.clear_folder_messages(&trash_folder.id);
        };

        let remote_removed = match account.incoming_protocol {
            IncomingProtocol::Imap => {
                let secret = self.resolve_account_secret(&account).await?;
                let mut status_targets: Vec<(String, String)> = Vec::new();
                status_targets.push((trash_folder.id.clone(), trash_folder.remote_path.clone()));
                if Self::is_gmail_account(&account, &folders) {
                    for f in &folders {
                        if !f.selectable {
                            continue;
                        }
                        let is_all_mail = f.role == FolderRole::Archive
                            || f.remote_path.to_ascii_lowercase().contains("all mail")
                            || f.remote_path.to_ascii_lowercase().contains("todos");
                        if is_all_mail && !status_targets.iter().any(|(_, rp)| rp == &f.remote_path)
                        {
                            status_targets.push((f.id.clone(), f.remote_path.clone()));
                        }
                    }
                }
                let remote_status_paths: Vec<String> =
                    status_targets.iter().map(|(_, rp)| rp.clone()).collect();

                let (removed, updated_counts) = imap::empty_folder_and_check_status(
                    &account,
                    &secret,
                    &trash_folder.remote_path,
                    &remote_status_paths,
                    cfg.security.strict_tls,
                )
                .await?;

                let local_removed = cache.clear_folder_messages(&trash_folder.id)?;
                for (remote_path, total, unseen) in updated_counts {
                    if let Some((fid, _)) =
                        status_targets.iter().find(|(_, rp)| rp == &remote_path)
                    {
                        let _ = cache.set_folder_counts(fid, total, unseen);
                    }
                }
                return Ok((removed as usize).max(local_removed));
            }
            IncomingProtocol::Jmap => {
                let secret = self.resolve_account_secret(&account).await?;
                jmap::empty_mailbox(
                    &account,
                    &secret,
                    &trash_folder.remote_path,
                    cfg.security.strict_tls,
                )
                .await?
            }
            IncomingProtocol::Pop3 => {
                let uidls = cache.list_folder_remote_uids(&trash_folder.id)?;
                if !uidls.is_empty() {
                    let secret = self.resolve_account_secret(&account).await?;
                    pop3::delete_messages_by_uidls(
                        &account,
                        &secret,
                        &uidls,
                        cfg.security.strict_tls,
                    )
                    .await?
                } else {
                    0
                }
            }
        };

        let local_removed = cache.clear_folder_messages(&trash_folder.id)?;
        let _ = cache.set_folder_counts(&trash_folder.id, 0, 0);
        Ok(remote_removed.max(local_removed))
    }

    /// Saves a cached attachment to `dest_dir` using a sanitized filename without
    /// silently overwriting existing files.
    pub fn save_attachment(&self, attachment_id: &str, dest_dir: &Path) -> Result<PathBuf> {
        if !dest_dir.is_dir() {
            return Err(MailError::Validation(
                "Attachment destination is not an existing directory".into(),
            ));
        }
        let cache = self.require_cache()?;
        let (meta, data) = cache
            .get_attachment_data(attachment_id)?
            .ok_or_else(|| MailError::NotFound("Attachment payload is not cached locally".into()))?;
        let safe_name = sanitize_attachment_filename(&meta.filename);
        let mut dest_path = dest_dir.join(&safe_name);
        if dest_path.exists() {
            let p = Path::new(&safe_name);
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("attachment");
            let ext = p.extension().and_then(|s| s.to_str());
            for n in 1..=9999u32 {
                let candidate = match ext {
                    Some(e) if !e.is_empty() => dest_dir.join(format!("{stem} ({n}).{e}")),
                    _ => dest_dir.join(format!("{stem} ({n})")),
                };
                if !candidate.exists() {
                    dest_path = candidate;
                    break;
                }
            }
        }
        std::fs::write(&dest_path, data)?;
        Ok(dest_path)
    }

    // --- Composer & Sending ---

    pub fn prepare_compose(
        &self,
        mode: ComposeMode,
        account_id: Option<&str>,
        original_message_id: Option<&str>,
    ) -> Result<DraftMessage> {
        let cfg = self.config_snapshot();
        let account = account_id
            .and_then(|id| cfg.find_account(id))
            .or_else(|| cfg.accounts.first())
            .cloned()
            .unwrap_or_else(|| AccountConfig {
                id: LOCAL_WELCOME_ACCOUNT_ID.to_string(),
                display_name: "TenebraeMail User".to_string(),
                email: "user@example.com".to_string(),
                username: "user@example.com".to_string(),
                incoming_protocol: IncomingProtocol::Imap,
                incoming_host: String::new(),
                incoming_port: 993,
                incoming_tls: crate::models::TlsMode::ImplicitTls,
                jmap_url: None,
                smtp_host: String::new(),
                smtp_port: 465,
                smtp_tls: crate::models::TlsMode::ImplicitTls,
                auth_method: crate::models::AuthMethod::Password,
                oauth_provider: None,
                oauth_client_id: None,
                oauth_auth_url: None,
                oauth_token_url: None,
                reply_to: None,
                signature_plain: String::new(),
                signature_html: String::new(),
                signature_above_quote: true,
                check_interval_secs: 300,
                pop3_leave_on_server: true,
                sync_sent_folder: true,
                enabled: true,
                notifications_enabled: true,
                aliases: Vec::new(),
            });

        let orig = match original_message_id {
            Some(id) => self.get_message_detail(id, false)?,
            None => None,
        };

        Ok(prepare_draft(
            mode,
            &account,
            orig.as_ref(),
            cfg.composer.default_html,
            cfg.composer.request_read_receipt_default,
        ))
    }

    pub fn inspect_draft_attachment(&self, path: &Path, is_inline: bool) -> Result<DraftAttachment> {
        draft_attachment_from_path(path, is_inline)
    }

    pub fn check_attachment_reminder(&self, draft: &DraftMessage) -> bool {
        self.config_snapshot().security.attachment_reminder && should_warn_missing_attachment(draft)
    }

    pub fn save_draft(&self, mut draft: DraftMessage) -> Result<DraftMessage> {
        if draft.id.trim().is_empty() {
            draft.id = uuid::Uuid::new_v4().to_string();
        }
        let cache = self.require_cache()?;
        // Preserve any already-known `remote_draft_uid` when the UI sends back a draft payload
        // that doesn't carry the server-assigned UID.
        if draft.remote_draft_uid.is_none() {
            if let Ok(Some(existing)) = cache.get_draft(&draft.id) {
                draft.remote_draft_uid = existing.remote_draft_uid;
            }
        }
        draft.updated_at = Utc::now();
        cache.save_draft(&draft)?;
        Ok(draft)
    }

    /// Saves a draft remotely to the account's `Drafts` folder (IMAP `APPEND (\Draft \Seen)` or
    /// JMAP `Email/set` with `$draft`), replacing any previous remote draft copy cleanly.
    pub async fn sync_draft_remote(&self, draft_id: &str) -> Result<Option<String>> {
        let cache = self.require_cache()?;
        let Some(mut draft) = cache.get_draft(draft_id)? else {
            return Ok(None);
        };
        if draft.account_id == LOCAL_WELCOME_ACCOUNT_ID || draft.account_id.is_empty() {
            return Ok(None);
        }
        let cfg = self.config_snapshot();
        let Some(account) = cfg.find_account(&draft.account_id).cloned() else {
            return Ok(None);
        };
        let folders = cache.ensure_default_folders(&account.id)?;
        let Some(drafts_folder) = folders
            .iter()
            .find(|f| f.role == FolderRole::Drafts && f.selectable)
            .or_else(|| folders.iter().find(|f| f.role == FolderRole::Drafts))
            .cloned()
        else {
            return Ok(None);
        };

        let strict_tls = cfg.security.strict_tls;
        match account.incoming_protocol {
            IncomingProtocol::Imap => {
                let secret = self.resolve_account_secret(&account).await?;
                let raw = build_rfc5322_draft_bytes(&draft, &account)?;
                let (new_uid, counts) = imap::save_remote_draft(
                    &account,
                    &secret,
                    &drafts_folder.remote_path,
                    &draft.id,
                    &raw,
                    draft.remote_draft_uid.as_deref(),
                    strict_tls,
                )
                .await?;
                if new_uid.is_some() {
                    draft.remote_draft_uid = new_uid.clone();
                    let _ = cache.save_draft(&draft);
                }
                let batch_counts: Vec<(String, u32, u32)> = counts
                    .into_iter()
                    .filter(|(rp, _, _)| rp == &drafts_folder.remote_path)
                    .map(|(_, total, unseen)| (drafts_folder.id.clone(), total, unseen))
                    .collect();
                let _ = cache.set_folder_counts_batch(&batch_counts);
                Ok(new_uid)
            }
            IncomingProtocol::Jmap => {
                let secret = self.resolve_account_secret(&account).await?;
                let new_id = jmap::save_remote_draft(
                    &account,
                    &secret,
                    &drafts_folder.remote_path,
                    &draft,
                    draft.remote_draft_uid.as_deref(),
                    strict_tls,
                )
                .await?;
                draft.remote_draft_uid = Some(new_id.clone());
                let _ = cache.save_draft(&draft);
                Ok(Some(new_id))
            }
            IncomingProtocol::Pop3 => Ok(None),
        }
    }

    /// Removes a draft both from the encrypted local store and from the account's remote Drafts folder.
    pub async fn delete_draft_and_remote(&self, draft_id: &str) -> Result<()> {
        let cache = self.require_cache()?;
        let existing = cache.get_draft(draft_id)?;
        cache.delete_draft(draft_id)?;

        let Some(draft) = existing else {
            return Ok(());
        };
        self.delete_remote_draft_copy(&draft).await
    }

    async fn delete_remote_draft_copy(&self, draft: &DraftMessage) -> Result<()> {
        if draft.account_id == LOCAL_WELCOME_ACCOUNT_ID || draft.account_id.is_empty() {
            return Ok(());
        }
        let cfg = self.config_snapshot();
        let Some(account) = cfg.find_account(&draft.account_id).cloned() else {
            return Ok(());
        };
        let cache = self.require_cache()?;
        let folders = cache.list_folders(&account.id)?;
        let Some(drafts_folder) = folders
            .iter()
            .find(|f| f.role == FolderRole::Drafts && f.selectable)
            .or_else(|| folders.iter().find(|f| f.role == FolderRole::Drafts))
            .cloned()
        else {
            return Ok(());
        };
        let strict_tls = cfg.security.strict_tls;
        match account.incoming_protocol {
            IncomingProtocol::Imap => {
                let secret = self.resolve_account_secret(&account).await?;
                let counts = imap::delete_remote_draft(
                    &account,
                    &secret,
                    &drafts_folder.remote_path,
                    &draft.id,
                    draft.remote_draft_uid.as_deref(),
                    strict_tls,
                )
                .await?;
                let batch_counts: Vec<(String, u32, u32)> = counts
                    .into_iter()
                    .filter(|(rp, _, _)| rp == &drafts_folder.remote_path)
                    .map(|(_, total, unseen)| (drafts_folder.id.clone(), total, unseen))
                    .collect();
                let _ = cache.set_folder_counts_batch(&batch_counts);
            }
            IncomingProtocol::Jmap => {
                if let Some(ref uid) = draft.remote_draft_uid {
                    let secret = self.resolve_account_secret(&account).await?;
                    let _ = jmap::delete_or_trash_message(
                        &account,
                        &secret,
                        uid,
                        None,
                        strict_tls,
                    )
                    .await;
                }
            }
            IncomingProtocol::Pop3 => {}
        }
        Ok(())
    }

    pub fn list_drafts(&self, account_id: Option<&str>) -> Result<Vec<DraftMessage>> {
        self.require_cache()?.list_drafts(account_id)
    }

    pub fn delete_draft(&self, draft_id: &str) -> Result<()> {
        self.require_cache()?.delete_draft(draft_id)
    }

    pub fn autocomplete_contacts(&self, prefix: &str, limit: usize) -> Result<Vec<Contact>> {
        self.require_cache()?.search_contacts(prefix, limit)
    }

    /// Validates that a draft has an account and valid recipients/headers/attachments before
    /// staging a delayed send (so validation errors surface immediately inside the composer).
    pub fn validate_draft_for_send(&self, draft: &DraftMessage) -> Result<()> {
        let cfg = self.config_snapshot();
        let account = cfg
            .find_account(&draft.account_id)
            .cloned()
            .ok_or_else(|| {
                MailError::Validation(
                    "Please configure a mail account before sending messages".to_string(),
                )
            })?;
        let _ = build_rfc5322_message(draft, &account)?;
        Ok(())
    }

    /// Validates, builds, and sends a composed draft over SMTP (or JMAP), archives a copy
    /// in the local encrypted Sent folder (and remote IMAP Sent if enabled), and removes the draft.
    pub async fn send_draft(&self, draft: &DraftMessage) -> Result<String> {
        let cfg = self.config_snapshot();
        let account = cfg
            .find_account(&draft.account_id)
            .cloned()
            .ok_or_else(|| {
                MailError::Validation(
                    "Please configure a mail account before sending messages".to_string(),
                )
            })?;
        let secret = self.resolve_account_secret(&account).await?;

        let built = build_rfc5322_message(draft, &account)?;

        if account.incoming_protocol == IncomingProtocol::Jmap
            && account.smtp_host.trim().is_empty()
        {
            let plain = if draft.is_html {
                crate::sanitize::html_to_plain_text(&draft.html_body)
            } else {
                draft.plain_body.clone()
            };
            jmap::send_email(
                &account,
                &secret,
                &built,
                &draft.subject,
                &plain,
                cfg.security.strict_tls,
            )
            .await?;
        } else {
            smtp::send_email(&account, &secret, &built, cfg.security.strict_tls).await?;
        }

        // Cache sent copy locally (encrypted) & record contacts.
        if let Ok(cache) = self.require_cache() {
            let folders = cache.ensure_default_folders(&account.id)?;
            if let Some(sent_folder) = folders.iter().find(|f| f.role == FolderRole::Sent) {
                let uid = format!("local-sent-{}", uuid::Uuid::new_v4());
                if let Ok(parsed) = parse_raw_email(
                    &account.id,
                    &sent_folder.id,
                    &uid,
                    &built.raw_rfc5322,
                    MessageFlags {
                        seen: true,
                        ..Default::default()
                    },
                    true,
                ) {
                    let _ = cache.upsert_message(
                        &parsed.envelope,
                        Some(&parsed.body),
                        &parsed.attachments,
                        cfg.cache.cache_attachments,
                        cfg.cache.max_single_attachment_mb * 1024 * 1024,
                    );
                }

                // Optionally append to remote IMAP Sent folder.
                if account.incoming_protocol == IncomingProtocol::Imap && account.sync_sent_folder {
                    let _ = imap::append_message(
                        &account,
                        &secret,
                        &sent_folder.remote_path,
                        &built.raw_rfc5322,
                        "(\\Seen)",
                        cfg.security.strict_tls,
                    )
                    .await;
                }
            }

            for r in &built.recipients {
                let _ = cache.record_contact(r.name.as_deref(), &r.address);
            }
            let stored_draft = cache.get_draft(&draft.id).ok().flatten();
            let _ = cache.delete_draft(&draft.id);
            if let Some(ref d) = stored_draft {
                let _ = self.delete_remote_draft_copy(d).await;
            }
        }

        Ok(built.message_id)
    }

    // --- Cache & Settings ---

    pub fn cache_stats(&self) -> Result<CacheStats> {
        self.require_cache()?.stats()
    }

    pub fn check_cache_disk_space(&self, requested_max_mb: u64) -> crate::cache::CacheDiskCheck {
        let cache_dir = {
            let cfg = self.config.read().unwrap_or_else(|e| e.into_inner());
            cfg.cache
                .custom_cache_dir
                .clone()
                .unwrap_or_else(|| self.paths.default_cache_dir.clone())
        };
        crate::cache::evaluate_cache_disk_space(&cache_dir, requested_max_mb)
    }

    pub fn set_cache_max_mb(&self, max_size_mb: u64) -> Result<CacheStats> {
        let clamped = CacheConfig::clamp_max_size_mb(max_size_mb);
        {
            let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
            cfg.cache.max_size_mb = clamped;
            cfg.save(&self.paths)?;
        }
        self.require_cache()?.set_max_size_mb(clamped)
    }

    pub fn compact_cache(&self) -> Result<CacheStats> {
        self.require_cache()?.compact()
    }

    pub fn clear_cache(&self) -> Result<CacheStats> {
        self.require_cache()?.clear_mail_cache()
    }

    pub fn update_security_config(&self, security: SecurityConfig) -> Result<()> {
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        cfg.security = security;
        cfg.save(&self.paths)
    }

    pub fn update_composer_config(&self, composer: ComposerConfig) -> Result<()> {
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        cfg.composer = composer;
        cfg.save(&self.paths)
    }

    pub fn update_shortcuts(&self, shortcuts: crate::config::ShortcutsConfig) -> Result<crate::config::ShortcutsConfig> {
        let clean = shortcuts.normalized();
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        cfg.shortcuts = clean.clone();
        cfg.save(&self.paths)?;
        Ok(clean)
    }

    pub fn reset_shortcuts(&self) -> Result<crate::config::ShortcutsConfig> {
        self.update_shortcuts(crate::config::ShortcutsConfig::default())
    }

    // --- Themes & Workspace Layouts ---

    pub fn list_themes(&self) -> Vec<ThemeDefinition> {
        theme::list_all_themes(&self.paths.themes_dir)
    }

    pub fn active_theme(&self) -> ThemeDefinition {
        let cfg = self.config_snapshot();
        theme::resolve_active_theme(&self.paths.themes_dir, &cfg.appearance)
    }

    pub fn update_appearance_config(
        &self,
        mut appearance: AppearanceConfig,
    ) -> Result<ThemeDefinition> {
        appearance.undo_delay_secs =
            AppearanceConfig::clamp_undo_delay_secs(appearance.undo_delay_secs);
        {
            let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
            cfg.appearance = appearance.clone();
            cfg.save(&self.paths)?;
        }
        Ok(theme::resolve_active_theme(
            &self.paths.themes_dir,
            &appearance,
        ))
    }

    pub fn set_theme(&self, theme_id: &str) -> Result<ThemeDefinition> {
        let mut appearance = self.config_snapshot().appearance;
        appearance.theme_id = theme_id.trim().to_string();
        self.update_appearance_config(appearance)
    }

    pub fn set_layout_mode(&self, layout_mode: LayoutMode) -> Result<AppearanceConfig> {
        let mut appearance = self.config_snapshot().appearance;
        appearance.layout_mode = layout_mode;
        self.update_appearance_config(appearance.clone())?;
        Ok(appearance)
    }

    pub fn set_reader_background(&self, bg: ReaderBackground) -> Result<AppearanceConfig> {
        let mut appearance = self.config_snapshot().appearance;
        appearance.reader_background = bg;
        self.update_appearance_config(appearance.clone())?;
        Ok(appearance)
    }

    pub fn update_window_state(&self, state: WindowStateConfig) -> Result<()> {
        let clamped = state.clamped();
        let mut cfg = self.config.write().unwrap_or_else(|e| e.into_inner());
        if cfg.window_state == clamped {
            return Ok(());
        }
        cfg.window_state = clamped;
        cfg.save(&self.paths)
    }

    fn seed_welcome_message(&self) -> Result<()> {
        let cache = self.require_cache()?;
        let folders = cache.ensure_default_folders(LOCAL_WELCOME_ACCOUNT_ID)?;
        let Some(inbox) = folders.into_iter().find(|f| f.role == FolderRole::Inbox) else {
            return Ok(());
        };
        if !cache
            .list_messages(LOCAL_WELCOME_ACCOUNT_ID, &inbox.id, 1, 0)?
            .is_empty()
        {
            return Ok(());
        }

        let msg_id = format!("{LOCAL_WELCOME_ACCOUNT_ID}:{}:welcome-1", inbox.id);
        let env = MessageEnvelope {
            id: msg_id,
            account_id: LOCAL_WELCOME_ACCOUNT_ID.to_string(),
            folder_id: inbox.id.clone(),
            remote_uid: "welcome-1".to_string(),
            message_id_header: Some("<welcome@tenebraemail.local>".to_string()),
            in_reply_to: None,
            references: Vec::new(),
            subject: "Welcome to TenebraeMail — Lightweight, Secure Rust Mail".to_string(),
            from: vec![EmailAddress::new(
                Some("TenebraeMail".to_string()),
                "welcome@tenebraemail.local",
            )],
            to: vec![EmailAddress::new(
                Some("You".to_string()),
                "user@localhost",
            )],
            cc: Vec::new(),
            reply_to: Vec::new(),
            date: Utc::now(),
            snippet: "Your local mail cache is encrypted with XChaCha20-Poly1305. Add an IMAP, POP3, or JMAP account to get started.".to_string(),
            flags: MessageFlags {
                seen: false,
                flagged: true,
                ..Default::default()
            },
            has_attachments: false,
            has_body_cached: true,
            size_bytes: 1850,
            is_pinned: true,
            security: SecurityMetadata {
                spf: Some("pass".to_string()),
                dkim: Some("pass".to_string()),
                dmarc: Some("pass".to_string()),
                tls_encrypted: true,
            },
        };

        let html = format!(
            "<h2>Welcome to TenebraeMail</h2>\
             <p>TenebraeMail is a lightweight, security-first email client written in <b>Rust</b> with native <b>KDE Frameworks 6 / Kirigami</b> integration for Linux and Windows.</p>\
             <ul>\
               <li><b>Protocols:</b> IMAP4rev1 (TLS/STARTTLS), POP3 (TLS/STLS), JMAP (RFC 8620/8621), and SMTP Submission.</li>\
               <li><b>Encrypted Local Cache:</b> All cached emails, attachments, drafts, and contacts are encrypted at rest using <code>XChaCha20-Poly1305</code> with user-configurable size limits and automatic LRU eviction.</li>\
               <li><b>Privacy &amp; Security:</b> Strict TLS 1.2/1.3 verification, OS Keyring credential storage (KWallet / Secret Service / Windows Credential Manager), HTML sanitization, tracking-parameter stripping, and remote image blocking by default.</li>\
               <li><b>Full Mail Composer:</b> Rich HTML &amp; Plain Text editing, formatting toolbar, CC/BCC/Reply-To, file attachments, inline images, signatures, priority, read receipts, draft auto-save, and missing-attachment detection.</li>\
             </ul>\
             <p><b>Configuration directory:</b> <code>{}</code></p>\
             <p>Click <b>Add Account</b> in the sidebar to connect your mailbox.</p>",
            self.paths.config_dir.display()
        );
        let text = crate::sanitize::html_to_plain_text(&html);
        let body = CachedBodyPayload {
            text_body: Some(text),
            raw_html_body: Some(html),
        };
        cache.upsert_message(&env, Some(&body), &[], true, 10 * 1024 * 1024)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, TlsMode};

    #[test]
    fn service_lifecycle_cache_resize_and_drafts() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_config_dir(tmp.path().join("tenebraemail"));
        let svc = MailService::open_at(paths, false).unwrap();

        // Welcome message seeded cleanly.
        let folders = svc.list_folders(LOCAL_WELCOME_ACCOUNT_ID).unwrap();
        let inbox = folders.iter().find(|f| f.role == FolderRole::Inbox).unwrap();
        let msgs = svc
            .list_messages(LOCAL_WELCOME_ACCOUNT_ID, &inbox.id, 20, 0)
            .unwrap();
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].subject.contains("Welcome to TenebraeMail"));

        // Resize user-configurable encrypted cache limit.
        let stats = svc.set_cache_max_mb(256).unwrap();
        assert_eq!(stats.max_size_mb, 256);
        assert_eq!(svc.config_snapshot().cache.max_size_mb, 256);

        // Add account & verify password is NEVER written to config.toml!
        let acct = AccountConfig {
            id: String::new(),
            display_name: "Test User".into(),
            email: "test@example.com".into(),
            username: "test@example.com".into(),
            incoming_protocol: IncomingProtocol::Imap,
            incoming_host: "imap.example.com".into(),
            incoming_port: 993,
            incoming_tls: TlsMode::ImplicitTls,
            jmap_url: None,
            smtp_host: "smtp.example.com".into(),
            smtp_port: 465,
            smtp_tls: TlsMode::ImplicitTls,
            auth_method: AuthMethod::Password,
            oauth_provider: None,
            oauth_client_id: None,
            oauth_auth_url: None,
            oauth_token_url: None,
            reply_to: None,
            signature_plain: "Cheers".into(),
            signature_html: String::new(),
            signature_above_quote: true,
            check_interval_secs: 300,
            pop3_leave_on_server: true,
            sync_sent_folder: true,
            enabled: true,
            notifications_enabled: true,
            aliases: Vec::new(),
        };
        let saved = svc
            .add_or_update_account(acct, Some("TOP_SECRET_PASSWORD_123"))
            .unwrap();
        let raw_cfg = std::fs::read_to_string(&svc.paths().config_file).unwrap();
        assert!(!raw_cfg.contains("TOP_SECRET_PASSWORD_123"));

        // Save and reload encrypted draft.
        let mut draft = svc
            .prepare_compose(ComposeMode::New, Some(&saved.id), None)
            .unwrap();
        draft.to = vec!["peer@example.com".into()];
        draft.subject = "Draft Subject".into();
        draft.html_body = "<p>Hello world</p>".into();
        let saved_draft = svc.save_draft(draft).unwrap();
        let all_drafts = svc.list_drafts(Some(&saved.id)).unwrap();
        assert_eq!(all_drafts.len(), 1);
        assert_eq!(all_drafts[0].id, saved_draft.id);

        // Theme & layout switching persisted in config.toml.
        let theme = svc.set_theme("tenebrae_obsidian").unwrap();
        assert_eq!(theme.id, "tenebrae_obsidian");
        assert!(theme.is_dark);

        let appearance = svc.set_layout_mode(LayoutMode::HorizontalSplit).unwrap();
        assert_eq!(appearance.layout_mode, LayoutMode::HorizontalSplit);
        assert_eq!(
            svc.config_snapshot().appearance.layout_mode,
            LayoutMode::HorizontalSplit
        );

        // OAuth2 token bundle stored in encrypted vault, never in config.toml.
        let bundle = OAuthTokenBundle {
            provider_id: "google".into(),
            access_token: "ya29.SUPER_SECRET_ACCESS_TOKEN".into(),
            refresh_token: Some("1//SUPER_SECRET_REFRESH".into()),
            expires_at_ts: Some(Utc::now().timestamp() + 3600),
            token_url: "https://oauth2.googleapis.com/token".into(),
            client_id: "cid-123".into(),
            client_secret: None,
            scope: Some("https://mail.google.com/".into()),
            email_hint: Some("test@gmail.com".into()),
        };
        svc.store_oauth_bundle(&saved.id, &bundle).unwrap();
        let cfg_text = std::fs::read_to_string(&svc.paths().config_file).unwrap();
        assert!(!cfg_text.contains("SUPER_SECRET_ACCESS_TOKEN"));
        assert!(!cfg_text.contains("SUPER_SECRET_REFRESH"));

        // Per-account and global notification preferences.
        assert!(svc.should_notify_for_account(&saved.id));
        svc.set_account_notifications_enabled(&saved.id, false)
            .unwrap();
        assert!(!svc.should_notify_for_account(&saved.id));
        assert!(svc.config_snapshot().appearance.notifications_enabled);

        svc.set_all_notifications_enabled(false).unwrap();
        assert!(!svc.config_snapshot().appearance.notifications_enabled);
        assert!(!svc.should_notify_for_account(&saved.id));

        // Re-enabling a single account re-enables global notifications too.
        svc.set_account_notifications_enabled(&saved.id, true)
            .unwrap();
        assert!(svc.config_snapshot().appearance.notifications_enabled);
        assert!(svc.should_notify_for_account(&saved.id));

        svc.set_all_notifications_enabled(true).unwrap();
        assert!(svc.should_notify_for_account(&saved.id));
    }

    #[test]
    fn recovers_gracefully_from_stale_cache_key_mismatch() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_config_dir(tmp.path().join("tenebraemail"));
        {
            let svc = MailService::open_at(paths.clone(), false).unwrap();
            assert!(!svc.list_folders(LOCAL_WELCOME_ACCOUNT_ID).unwrap().is_empty());
        }
        // Simulate OS keyring reset by removing vault.bin so a brand-new DEK is generated.
        std::fs::remove_file(&paths.vault_file).unwrap();
        let recovered = MailService::open_at(paths, false).unwrap();
        assert!(!recovered.is_locked());
        assert_eq!(recovered.cache_stats().unwrap().message_count, 1);
    }
}
