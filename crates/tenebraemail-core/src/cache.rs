use crate::config::{create_private_dir, CacheConfig};
use crate::crypto::{VaultCipher, CIPHER_NAME};
use crate::error::{MailError, Result};
use crate::models::{
    AttachmentData, AttachmentMeta, CacheStats, Contact, DraftMessage, Folder, FolderRole,
    MessageEnvelope, MessageFlags, SyncReport,
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Encrypted body bundle stored per message inside SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedBodyPayload {
    pub text_body: Option<String>,
    pub raw_html_body: Option<String>,
}

/// Local encrypted SQLite cache for emails, bodies, attachments, drafts, and contacts.
///
/// Security properties:
/// - All sensitive user content (subjects, senders, snippets, bodies, attachment names & bytes,
///   drafts, contacts) is encrypted with XChaCha20-Poly1305 before reaching SQLite.
/// - Every record binds its encryption to a unique AAD (`v1:<account>:<kind>:<id>`).
/// - `PRAGMA secure_delete = ON` zeroes freed SQLite pages.
/// - Enforces user-configurable `max_size_mb` with automatic LRU eviction.
pub struct EncryptedCache {
    db_path: PathBuf,
    conn: Mutex<Connection>,
    /// Dedicated SQLite WAL read-only connection so UI queries (`list_folders`, `list_messages`,
    /// `get_message`, etc.) run concurrently without ever blocking behind background sync writes.
    read_conn: Mutex<Connection>,
    cipher: VaultCipher,
    max_bytes: Mutex<u64>,
}

impl EncryptedCache {
    pub fn open(cache_dir: &Path, cipher: VaultCipher, max_size_mb: u64) -> Result<Self> {
        create_private_dir(cache_dir)?;
        let db_path = cache_dir.join("mail_cache.db");
        let conn = Connection::open(&db_path)?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o600));
        }

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA secure_delete = ON;
             PRAGMA auto_vacuum = INCREMENTAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -16384;
             PRAGMA journal_size_limit = 33554432;
             PRAGMA mmap_size = 67108864;",
        )?;

        let read_conn = Connection::open_with_flags(
            &db_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        read_conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA query_only = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -8192;
             PRAGMA mmap_size = 67108864;",
        )?;

        let cache = Self {
            db_path,
            conn: Mutex::new(conn),
            read_conn: Mutex::new(read_conn),
            cipher,
            max_bytes: Mutex::new(CacheConfig::clamp_max_size_mb(max_size_mb) * 1024 * 1024),
        };
        cache.init_schema()?;
        cache.verify_key_canary()?;
        Ok(cache)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS cache_meta (
                key TEXT PRIMARY KEY,
                value BLOB NOT NULL
            );

            CREATE TABLE IF NOT EXISTS folders (
                id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                role TEXT NOT NULL,
                unread_count INTEGER NOT NULL DEFAULT 0,
                total_count INTEGER NOT NULL DEFAULT 0,
                uid_validity INTEGER,
                enc_meta BLOB NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_folders_account ON folders(account_id);

            CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                folder_id TEXT NOT NULL,
                remote_uid TEXT NOT NULL,
                message_id_hash TEXT,
                date_ts INTEGER NOT NULL,
                flags INTEGER NOT NULL DEFAULT 0,
                has_attachments INTEGER NOT NULL DEFAULT 0,
                has_body_cached INTEGER NOT NULL DEFAULT 0,
                is_pinned INTEGER NOT NULL DEFAULT 0,
                raw_size_bytes INTEGER NOT NULL DEFAULT 0,
                enc_size_bytes INTEGER NOT NULL DEFAULT 0,
                cached_at INTEGER NOT NULL,
                last_accessed_at INTEGER NOT NULL,
                enc_envelope BLOB NOT NULL,
                enc_body BLOB
            );
            CREATE INDEX IF NOT EXISTS idx_messages_folder_date ON messages(account_id, folder_id, date_ts DESC);
            CREATE INDEX IF NOT EXISTS idx_messages_account_date ON messages(account_id, date_ts DESC);
            CREATE INDEX IF NOT EXISTS idx_messages_folder_flags ON messages(folder_id, flags);
            CREATE INDEX IF NOT EXISTS idx_messages_account_msgid ON messages(account_id, message_id_hash) WHERE message_id_hash IS NOT NULL;
            CREATE INDEX IF NOT EXISTS idx_messages_lru ON messages(is_pinned ASC, last_accessed_at ASC);
            CREATE UNIQUE INDEX IF NOT EXISTS idx_messages_remote ON messages(account_id, folder_id, remote_uid);

            CREATE TABLE IF NOT EXISTS attachments (
                id TEXT PRIMARY KEY,
                message_id TEXT NOT NULL,
                account_id TEXT NOT NULL,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                enc_size_bytes INTEGER NOT NULL DEFAULT 0,
                is_inline INTEGER NOT NULL DEFAULT 0,
                content_id TEXT,
                cached_at INTEGER NOT NULL,
                last_accessed_at INTEGER NOT NULL,
                enc_meta BLOB NOT NULL,
                enc_data BLOB,
                FOREIGN KEY(message_id) REFERENCES messages(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS idx_attachments_msg ON attachments(message_id);
            CREATE INDEX IF NOT EXISTS idx_attachments_account ON attachments(account_id);
            CREATE INDEX IF NOT EXISTS idx_attachments_lru ON attachments(last_accessed_at ASC);

            CREATE TABLE IF NOT EXISTS drafts (
                id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                enc_draft BLOB NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_drafts_account ON drafts(account_id, updated_at DESC);

            CREATE TABLE IF NOT EXISTS contacts (
                id TEXT PRIMARY KEY,
                email_hash TEXT NOT NULL UNIQUE,
                use_count INTEGER NOT NULL DEFAULT 1,
                last_used_at INTEGER NOT NULL,
                enc_contact BLOB NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_contacts_usage ON contacts(use_count DESC, last_used_at DESC);

            CREATE TABLE IF NOT EXISTS pop3_seen_uids (
                account_id TEXT NOT NULL,
                uidl_hash TEXT NOT NULL,
                fetched_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, uidl_hash)
            );

            CREATE TABLE IF NOT EXISTS notified_messages (
                account_id TEXT NOT NULL,
                dedup_key TEXT NOT NULL,
                notified_at INTEGER NOT NULL,
                PRIMARY KEY(account_id, dedup_key)
            );
            CREATE INDEX IF NOT EXISTS idx_notified_account ON notified_messages(account_id);",
        )?;

        // One-time upgrade seed: mark any pre-existing cached messages as already notified so
        // upgrading from earlier versions never triggers a duplicate notification burst.
        let seeded: Option<Vec<u8>> = conn
            .query_row(
                "SELECT value FROM cache_meta WHERE key = 'notified_messages_seeded_v1'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        if seeded.is_none() {
            let now = Utc::now().timestamp();
            conn.execute(
                "INSERT OR IGNORE INTO notified_messages (account_id, dedup_key, notified_at)
                 SELECT account_id, COALESCE(message_id_hash, id), ?1 FROM messages",
                params![now],
            )?;
            let mut acct_stmt =
                conn.prepare("SELECT DISTINCT account_id FROM messages")?;
            let existing_accts: Vec<String> = acct_stmt
                .query_map([], |row| row.get(0))?
                .filter_map(|r| r.ok())
                .collect();
            for acct_id in existing_accts {
                let init_key = format!("account_initial_sync_done:{acct_id}");
                conn.execute(
                    "INSERT OR IGNORE INTO cache_meta (key, value) VALUES (?1, ?2)",
                    params![init_key, b"1".as_slice()],
                )?;
            }
            conn.execute(
                "INSERT OR IGNORE INTO cache_meta (key, value) VALUES ('notified_messages_seeded_v1', ?1)",
                params![b"1".as_slice()],
            )?;
        }
        Ok(())
    }

    fn verify_key_canary(&self) -> Result<()> {
        let conn = self.lock_conn()?;
        let canary: Option<Vec<u8>> = conn
            .query_row(
                "SELECT value FROM cache_meta WHERE key = 'key_canary'",
                [],
                |row| row.get(0),
            )
            .optional()?;

        match canary {
            Some(blob) => {
                let pt = self
                    .cipher
                    .decrypt(&blob, b"tenebraemail:canary:v1")
                    .map_err(|_| {
                        MailError::Crypto(
                            "Local cache encryption key does not match existing cache database"
                                .to_string(),
                        )
                    })?;
                if pt != b"TENEBRAEMAIL_OK_V1" {
                    return Err(MailError::Crypto("Cache canary verification failed".into()));
                }
            }
            None => {
                let enc = self
                    .cipher
                    .encrypt(b"TENEBRAEMAIL_OK_V1", b"tenebraemail:canary:v1")?;
                conn.execute(
                    "INSERT INTO cache_meta (key, value) VALUES ('key_canary', ?1)",
                    params![enc],
                )?;
            }
        }
        Ok(())
    }

    fn lock_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.conn
            .lock()
            .map_err(|_| MailError::Cache("Cache database mutex poisoned".into()))
    }

    fn lock_read_conn(&self) -> Result<std::sync::MutexGuard<'_, Connection>> {
        self.read_conn
            .lock()
            .map_err(|_| MailError::Cache("Cache reader database mutex poisoned".into()))
    }

    /// Updates the user-configured maximum cache size (in MiB) and immediately enforces it.
    pub fn set_max_size_mb(&self, max_size_mb: u64) -> Result<CacheStats> {
        let clamped = CacheConfig::clamp_max_size_mb(max_size_mb);
        {
            let mut guard = self
                .max_bytes
                .lock()
                .map_err(|_| MailError::Cache("Max size mutex poisoned".into()))?;
            *guard = clamped * 1024 * 1024;
        }
        self.enforce_size_limit()?;
        self.stats()
    }

    pub fn max_bytes(&self) -> u64 {
        *self.max_bytes.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stores or updates a folder record (encrypted metadata).
    pub fn upsert_folder(&self, folder: &Folder) -> Result<()> {
        let aad = format!("v1:{}:folder:{}", folder.account_id, folder.id);
        let enc = self
            .cipher
            .encrypt(&serde_json::to_vec(folder)?, aad.as_bytes())?;
        let now = Utc::now().timestamp();
        let role_str = serde_json::to_string(&folder.role)?;

        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO folders (id, account_id, role, unread_count, total_count, uid_validity, enc_meta, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT(id) DO UPDATE SET
                role = excluded.role,
                uid_validity = COALESCE(excluded.uid_validity, folders.uid_validity),
                enc_meta = excluded.enc_meta,
                updated_at = excluded.updated_at",
            params![
                folder.id,
                folder.account_id,
                role_str,
                folder.unread_count,
                folder.total_count,
                folder.uid_validity,
                enc,
                now
            ],
        )?;
        Ok(())
    }

    /// Upserts authoritative remote folders (IMAP/JMAP) and removes stale placeholder folders
    /// for `account_id` that no longer exist on the server in a single SQLite transaction.
    pub fn sync_remote_folder_list(&self, account_id: &str, remote_folders: &[Folder]) -> Result<()> {
        if remote_folders.is_empty() {
            return Ok(());
        }
        // Pre-encrypt folder metadata outside the write lock.
        let now = Utc::now().timestamp();
        let mut prepared = Vec::with_capacity(remote_folders.len());
        let mut remote_ids = std::collections::HashSet::with_capacity(remote_folders.len());
        for folder in remote_folders {
            let aad = format!("v1:{}:folder:{}", folder.account_id, folder.id);
            let enc = self
                .cipher
                .encrypt(&serde_json::to_vec(folder)?, aad.as_bytes())?;
            let role_str = serde_json::to_string(&folder.role)?;
            remote_ids.insert(folder.id.as_str());
            prepared.push((folder, role_str, enc));
        }

        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO folders (id, account_id, role, unread_count, total_count, uid_validity, enc_meta, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(id) DO UPDATE SET
                    role = excluded.role,
                    uid_validity = COALESCE(excluded.uid_validity, folders.uid_validity),
                    enc_meta = excluded.enc_meta,
                    updated_at = excluded.updated_at",
            )?;
            for (folder, role_str, enc) in &prepared {
                stmt.execute(params![
                    folder.id,
                    folder.account_id,
                    role_str,
                    folder.unread_count,
                    folder.total_count,
                    folder.uid_validity,
                    enc,
                    now
                ])?;
            }
        }
        let existing_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM folders WHERE account_id = ?1")?;
            let rows = stmt.query_map(params![account_id], |r| r.get::<_, String>(0))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        for fid in existing_ids {
            if !remote_ids.contains(fid.as_str()) {
                let _ = tx.execute(
                    "DELETE FROM folders WHERE id = ?1 AND account_id = ?2",
                    params![fid, account_id],
                );
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_folders(&self, account_id: &str) -> Result<Vec<Folder>> {
        let conn = self.lock_read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, enc_meta, unread_count, total_count FROM folders WHERE account_id = ?1",
        )?;
        let rows = stmt.query_map(params![account_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, u32>(2)?,
                row.get::<_, u32>(3)?,
            ))
        })?;

        let mut folders = Vec::new();
        for row in rows {
            let (id, enc, unread, total) = row?;
            let aad = format!("v1:{account_id}:folder:{id}");
            let pt = self.cipher.decrypt(&enc, aad.as_bytes())?;
            let mut folder: Folder = serde_json::from_slice(&pt)?;
            folder.unread_count = unread;
            folder.total_count = total;
            folders.push(folder);
        }
        Ok(crate::models::organize_folder_hierarchy(account_id, folders))
    }

    pub fn ensure_default_folders(&self, account_id: &str) -> Result<Vec<Folder>> {
        let existing = self.list_folders(account_id)?;
        if !existing.is_empty() {
            return Ok(existing);
        }
        let defaults = [
            ("INBOX", "Inbox", FolderRole::Inbox),
            ("Drafts", "Drafts", FolderRole::Drafts),
            ("Sent", "Sent", FolderRole::Sent),
            ("Archive", "Archive", FolderRole::Archive),
            ("Junk", "Junk", FolderRole::Junk),
            ("Trash", "Trash", FolderRole::Trash),
        ];
        for (remote, name, role) in defaults {
            let folder = Folder {
                id: format!("{account_id}:{remote}"),
                account_id: account_id.to_string(),
                name: name.to_string(),
                remote_path: remote.to_string(),
                full_path: name.to_string(),
                parent_path: None,
                depth: 0,
                selectable: true,
                has_children: false,
                role,
                unread_count: 0,
                total_count: 0,
                uid_validity: None,
                has_new_messages: false,
            };
            self.upsert_folder(&folder)?;
        }
        self.list_folders(account_id)
    }

    /// Stores or updates a message envelope, optional body, and optional attachments,
    /// then enforces the user's cache size limit via LRU eviction.
    pub fn upsert_message(
        &self,
        envelope: &MessageEnvelope,
        body: Option<&CachedBodyPayload>,
        attachments: &[AttachmentData],
        cache_attachment_blobs: bool,
        max_single_attachment_bytes: u64,
    ) -> Result<()> {
        let now = Utc::now().timestamp();
        let env_aad = format!("v1:{}:env:{}", envelope.account_id, envelope.id);
        let enc_env = self
            .cipher
            .encrypt(&serde_json::to_vec(envelope)?, env_aad.as_bytes())?;

        let (enc_body, has_body) = match body {
            Some(payload) => {
                let body_aad = format!("v1:{}:body:{}", envelope.account_id, envelope.id);
                let ct = self
                    .cipher
                    .encrypt(&serde_json::to_vec(payload)?, body_aad.as_bytes())?;
                (Some(ct), true)
            }
            None => (None, envelope.has_body_cached),
        };

        let msg_enc_size = (enc_env.len() + enc_body.as_ref().map_or(0, Vec::len)) as i64;
        let msg_id_hash = envelope
            .message_id_header
            .as_deref()
            .map(|h| self.cipher.blind_index("msgid", h));

        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;

            tx.execute(
                "INSERT INTO messages (
                    id, account_id, folder_id, remote_uid, message_id_hash, date_ts,
                    flags, has_attachments, has_body_cached, is_pinned,
                    raw_size_bytes, enc_size_bytes, cached_at, last_accessed_at,
                    enc_envelope, enc_body
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                ON CONFLICT(id) DO UPDATE SET
                    folder_id = excluded.folder_id,
                    flags = excluded.flags,
                    has_attachments = excluded.has_attachments,
                    has_body_cached = CASE WHEN excluded.enc_body IS NOT NULL THEN 1 ELSE messages.has_body_cached END,
                    enc_envelope = excluded.enc_envelope,
                    enc_body = COALESCE(excluded.enc_body, messages.enc_body),
                    enc_size_bytes = CASE
                        WHEN excluded.enc_body IS NOT NULL THEN excluded.enc_size_bytes
                        ELSE length(excluded.enc_envelope) + COALESCE(length(messages.enc_body), 0)
                    END,
                    last_accessed_at = excluded.last_accessed_at",
                params![
                    envelope.id,
                    envelope.account_id,
                    envelope.folder_id,
                    envelope.remote_uid,
                    msg_id_hash,
                    envelope.date.timestamp(),
                    envelope.flags.to_bitmask(),
                    envelope.has_attachments as i32,
                    has_body as i32,
                    envelope.is_pinned as i32,
                    envelope.size_bytes as i64,
                    msg_enc_size,
                    now,
                    now,
                    enc_env,
                    enc_body,
                ],
            )?;

            for att in attachments {
                let meta_aad = format!("v1:{}:attmeta:{}", envelope.account_id, att.meta.id);
                let mut meta_copy = att.meta.clone();
                let store_blob = cache_attachment_blobs
                    && (att.data.len() as u64) <= max_single_attachment_bytes;
                meta_copy.is_cached = store_blob;
                let enc_meta = self
                    .cipher
                    .encrypt(&serde_json::to_vec(&meta_copy)?, meta_aad.as_bytes())?;
                let enc_data = if store_blob {
                    let data_aad = format!("v1:{}:attdata:{}", envelope.account_id, att.meta.id);
                    Some(self.cipher.encrypt(&att.data, data_aad.as_bytes())?)
                } else {
                    None
                };
                let att_enc_size =
                    (enc_meta.len() + enc_data.as_ref().map_or(0, Vec::len)) as i64;
                tx.execute(
                    "INSERT INTO attachments (
                        id, message_id, account_id, size_bytes, enc_size_bytes,
                        is_inline, content_id, cached_at, last_accessed_at,
                        enc_meta, enc_data
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                    ON CONFLICT(id) DO UPDATE SET
                        enc_meta = excluded.enc_meta,
                        enc_data = COALESCE(excluded.enc_data, attachments.enc_data),
                        enc_size_bytes = excluded.enc_size_bytes,
                        last_accessed_at = excluded.last_accessed_at",
                    params![
                        att.meta.id,
                        envelope.id,
                        envelope.account_id,
                        att.meta.size_bytes as i64,
                        att_enc_size,
                        att.meta.is_inline as i32,
                        att.meta.content_id,
                        now,
                        now,
                        enc_meta,
                        enc_data,
                    ],
                )?;
            }

            // Recompute folder counts.
            recompute_folder_counts_tx(&tx, &envelope.folder_id)?;
            tx.commit()?;
        }

        // Index sender/recipients in encrypted contact store for composer autocomplete.
        for addr in envelope.from.iter().chain(envelope.to.iter()) {
            let _ = self.record_contact(addr.name.as_deref(), &addr.address);
        }

        self.enforce_size_limit()?;
        Ok(())
    }

    /// Batch-upserts synced messages, attachments, and contacts in ONE SQLite transaction
    /// (pre-encrypting all payloads outside the write lock) and enforces the cache size limit
    /// once at the end. Eliminates write-lock churn during background mail sync.
    ///
    /// Returns the number of newly inserted messages (excluding updates to already-cached rows).
    pub fn upsert_messages_batch(
        &self,
        items: &[crate::mime::ParsedEmail],
        cache_attachment_blobs: bool,
        max_single_attachment_bytes: u64,
    ) -> Result<usize> {
        let acct = items
            .first()
            .map(|i| i.envelope.account_id.as_str())
            .unwrap_or("");
        let report = self.upsert_synced_messages(
            acct,
            items,
            cache_attachment_blobs,
            max_single_attachment_bytes,
            false,
        )?;
        Ok(report.newly_cached_count)
    }

    /// Batch-upserts synced messages for `account_id` in ONE SQLite transaction and—when
    /// `evaluate_notifications` is true—computes a `SyncReport` tracking genuinely new,
    /// unread, notifiable messages (sent at most once per unique message across restarts
    /// and cache evictions, excluding Spam/Junk, Trash, Sent, and Drafts).
    pub fn upsert_synced_messages(
        &self,
        account_id: &str,
        items: &[crate::mime::ParsedEmail],
        cache_attachment_blobs: bool,
        max_single_attachment_bytes: u64,
        evaluate_notifications: bool,
    ) -> Result<SyncReport> {
        if items.is_empty() {
            if evaluate_notifications && !account_id.is_empty() {
                let conn = self.lock_conn()?;
                let init_key = format!("account_initial_sync_done:{account_id}");
                conn.execute(
                    "INSERT OR IGNORE INTO cache_meta (key, value) VALUES (?1, ?2)",
                    params![init_key, b"1".as_slice()],
                )?;
            }
            return Ok(SyncReport::default());
        }
        let now_dt = Utc::now();
        let now = now_dt.timestamp();

        struct EncAtt {
            id: String,
            size_bytes: i64,
            enc_size_bytes: i64,
            is_inline: i32,
            content_id: Option<String>,
            enc_meta: Vec<u8>,
            enc_data: Option<Vec<u8>>,
        }
        struct EncMsg<'a> {
            env: &'a MessageEnvelope,
            msg_id_hash: Option<String>,
            enc_env: Vec<u8>,
            enc_body: Option<Vec<u8>>,
            has_body: bool,
            msg_enc_size: i64,
            atts: Vec<EncAtt>,
        }

        // Pre-encrypt everything BEFORE acquiring the write lock.
        let mut prepared = Vec::with_capacity(items.len());
        let mut unique_contacts: std::collections::HashMap<String, Option<String>> =
            std::collections::HashMap::new();

        for item in items {
            let envelope = &item.envelope;
            let env_aad = format!("v1:{}:env:{}", envelope.account_id, envelope.id);
            let enc_env = self
                .cipher
                .encrypt(&serde_json::to_vec(envelope)?, env_aad.as_bytes())?;
            let body_aad = format!("v1:{}:body:{}", envelope.account_id, envelope.id);
            let enc_body = Some(
                self.cipher
                    .encrypt(&serde_json::to_vec(&item.body)?, body_aad.as_bytes())?,
            );
            let msg_enc_size = (enc_env.len() + enc_body.as_ref().map_or(0, Vec::len)) as i64;
            let msg_id_hash = envelope
                .message_id_header
                .as_deref()
                .map(|h| self.cipher.blind_index("msgid", h));

            let mut atts = Vec::with_capacity(item.attachments.len());
            for att in &item.attachments {
                let meta_aad = format!("v1:{}:attmeta:{}", envelope.account_id, att.meta.id);
                let mut meta_copy = att.meta.clone();
                let store_blob = cache_attachment_blobs
                    && (att.data.len() as u64) <= max_single_attachment_bytes;
                meta_copy.is_cached = store_blob;
                let enc_meta = self
                    .cipher
                    .encrypt(&serde_json::to_vec(&meta_copy)?, meta_aad.as_bytes())?;
                let enc_data = if store_blob {
                    let data_aad = format!("v1:{}:attdata:{}", envelope.account_id, att.meta.id);
                    Some(self.cipher.encrypt(&att.data, data_aad.as_bytes())?)
                } else {
                    None
                };
                let att_enc_size =
                    (enc_meta.len() + enc_data.as_ref().map_or(0, Vec::len)) as i64;
                atts.push(EncAtt {
                    id: att.meta.id.clone(),
                    size_bytes: att.meta.size_bytes as i64,
                    enc_size_bytes: att_enc_size,
                    is_inline: att.meta.is_inline as i32,
                    content_id: att.meta.content_id.clone(),
                    enc_meta,
                    enc_data,
                });
            }

            for addr in envelope.from.iter().chain(envelope.to.iter()) {
                let clean = addr.address.trim().to_ascii_lowercase();
                if !clean.is_empty() && clean.contains('@') {
                    let entry = unique_contacts.entry(clean).or_insert(None);
                    if entry.is_none() {
                        *entry = addr
                            .name
                            .as_deref()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty());
                    }
                }
            }

            prepared.push(EncMsg {
                env: envelope,
                msg_id_hash,
                enc_env,
                enc_body,
                has_body: true,
                msg_enc_size,
                atts,
            });
        }

        let mut touched_folders: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut report = SyncReport::default();

        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;

            // Load folder roles & notification eligibility for this account so Spam/Trash/Sent/Drafts
            // are strictly excluded from notifications and Inbox/Custom take priority over Archive.
            let mut folder_info: std::collections::HashMap<String, (FolderRole, bool)> =
                std::collections::HashMap::new();
            if !account_id.is_empty() {
                let mut fstmt =
                    tx.prepare("SELECT id, enc_meta FROM folders WHERE account_id = ?1")?;
                let rows = fstmt.query_map(params![account_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
                })?;
                for row in rows {
                    if let Ok((fid, enc_meta)) = row {
                        let aad = format!("v1:{account_id}:folder:{fid}");
                        if let Ok(pt) = self.cipher.decrypt(&enc_meta, aad.as_bytes()) {
                            if let Ok(folder) = serde_json::from_slice::<Folder>(&pt) {
                                folder_info.insert(fid, (folder.role, folder.allows_notifications()));
                            }
                        }
                    }
                }
            }

            let init_key = format!("account_initial_sync_done:{account_id}");
            let is_initial_sync = if evaluate_notifications && !account_id.is_empty() {
                let already_initialized = tx
                    .query_row(
                        "SELECT 1 FROM cache_meta WHERE key = ?1",
                        params![&init_key],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if already_initialized {
                    false
                } else {
                    let has_existing_msg = tx
                        .query_row(
                            "SELECT 1 FROM messages WHERE account_id = ?1 LIMIT 1",
                            params![account_id],
                            |_| Ok(()),
                        )
                        .optional()?
                        .is_some();
                    !has_existing_msg
                }
            } else {
                false
            };

            // Process Inbox and Custom folders before Archive/All Mail/Junk/Trash so cross-folder
            // copies (e.g. Gmail Inbox + [Gmail]/All Mail) attribute new-mail highlights to Inbox.
            let mut order: Vec<usize> = (0..prepared.len()).collect();
            order.sort_by_key(|&idx| {
                let role = folder_info
                    .get(&prepared[idx].env.folder_id)
                    .map(|(r, _)| *r)
                    .unwrap_or(FolderRole::Custom);
                match role {
                    FolderRole::Inbox => 0u8,
                    FolderRole::Custom => 1,
                    FolderRole::Important | FolderRole::Starred => 2,
                    FolderRole::Archive => 3,
                    FolderRole::Sent | FolderRole::Drafts => 4,
                    FolderRole::Junk | FolderRole::Trash => 5,
                }
            });

            let mut folders_with_new_set: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            let mut newly_notified_this_sync: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            let mut latest_notifiable_ts: Option<i64> = None;

            {
                let mut msg_exists_stmt =
                    tx.prepare("SELECT 1 FROM messages WHERE id = ?1")?;
                let mut notif_exists_stmt = tx.prepare(
                    "SELECT 1 FROM notified_messages WHERE account_id = ?1 AND dedup_key = ?2",
                )?;
                let mut notif_insert_stmt = tx.prepare(
                    "INSERT OR IGNORE INTO notified_messages (account_id, dedup_key, notified_at)
                     VALUES (?1, ?2, ?3)",
                )?;
                let mut msg_stmt = tx.prepare(
                    "INSERT INTO messages (
                        id, account_id, folder_id, remote_uid, message_id_hash, date_ts,
                        flags, has_attachments, has_body_cached, is_pinned,
                        raw_size_bytes, enc_size_bytes, cached_at, last_accessed_at,
                        enc_envelope, enc_body
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
                    ON CONFLICT(id) DO UPDATE SET
                        folder_id = excluded.folder_id,
                        flags = excluded.flags,
                        has_attachments = excluded.has_attachments,
                        has_body_cached = CASE WHEN excluded.enc_body IS NOT NULL THEN 1 ELSE messages.has_body_cached END,
                        enc_envelope = excluded.enc_envelope,
                        enc_body = COALESCE(excluded.enc_body, messages.enc_body),
                        enc_size_bytes = CASE
                            WHEN excluded.enc_body IS NOT NULL THEN excluded.enc_size_bytes
                            ELSE length(excluded.enc_envelope) + COALESCE(length(messages.enc_body), 0)
                        END,
                        last_accessed_at = excluded.last_accessed_at",
                )?;
                let mut att_stmt = tx.prepare(
                    "INSERT INTO attachments (
                        id, message_id, account_id, size_bytes, enc_size_bytes,
                        is_inline, content_id, cached_at, last_accessed_at,
                        enc_meta, enc_data
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                    ON CONFLICT(id) DO UPDATE SET
                        enc_meta = excluded.enc_meta,
                        enc_data = COALESCE(excluded.enc_data, attachments.enc_data),
                        enc_size_bytes = excluded.enc_size_bytes,
                        last_accessed_at = excluded.last_accessed_at",
                )?;

                for idx in order {
                    let p = &prepared[idx];
                    let existed_in_messages = msg_exists_stmt
                        .query_row(params![&p.env.id], |_| Ok(()))
                        .optional()?
                        .is_some();

                    msg_stmt.execute(params![
                        p.env.id,
                        p.env.account_id,
                        p.env.folder_id,
                        p.env.remote_uid,
                        p.msg_id_hash,
                        p.env.date.timestamp(),
                        p.env.flags.to_bitmask(),
                        p.env.has_attachments as i32,
                        p.has_body as i32,
                        p.env.is_pinned as i32,
                        p.env.size_bytes as i64,
                        p.msg_enc_size,
                        now,
                        now,
                        p.enc_env,
                        p.enc_body,
                    ])?;
                    for att in &p.atts {
                        att_stmt.execute(params![
                            att.id,
                            p.env.id,
                            p.env.account_id,
                            att.size_bytes,
                            att.enc_size_bytes,
                            att.is_inline,
                            att.content_id,
                            now,
                            now,
                            att.enc_meta,
                            att.enc_data,
                        ])?;
                    }
                    touched_folders.insert(p.env.folder_id.clone());

                    if !existed_in_messages {
                        report.newly_cached_count += 1;
                    }

                    let dedup_key = p.msg_id_hash.as_deref().unwrap_or(&p.env.id);
                    let (folder_role, allows_notif) = folder_info
                        .get(&p.env.folder_id)
                        .copied()
                        .unwrap_or((FolderRole::Custom, true));
                    let already_notified = notif_exists_stmt
                        .query_row(params![&p.env.account_id, dedup_key], |_| Ok(()))
                        .optional()?
                        .is_some();

                    if evaluate_notifications
                        && !is_initial_sync
                        && !existed_in_messages
                        && !p.env.flags.seen
                        && allows_notif
                    {
                        if !already_notified {
                            report.new_notifiable_count += 1;
                            newly_notified_this_sync.insert(dedup_key.to_string());
                            if folders_with_new_set.insert(p.env.folder_id.clone()) {
                                report.folders_with_new_mail.push(p.env.folder_id.clone());
                            }
                            let ts = p.env.date.timestamp();
                            if latest_notifiable_ts.map_or(true, |prev| ts >= prev) {
                                latest_notifiable_ts = Some(ts);
                                report.latest_notifiable_sender = p.env.from.first().map(|a| {
                                    a.name
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                        .unwrap_or(a.address.as_str())
                                        .to_string()
                                });
                                let subj = p.env.subject.trim();
                                report.latest_notifiable_subject = Some(if subj.is_empty() {
                                    "(No subject)".to_string()
                                } else {
                                    subj.to_string()
                                });
                            }
                        } else if newly_notified_this_sync.contains(dedup_key)
                            && folder_role != FolderRole::Archive
                        {
                            // Same brand-new email also landed in a second non-Archive folder
                            // (e.g. a custom label/filter) in this sync — highlight that folder
                            // too without double-counting the notification.
                            if folders_with_new_set.insert(p.env.folder_id.clone()) {
                                report.folders_with_new_mail.push(p.env.folder_id.clone());
                            }
                        }
                    }

                    // Mark as seen by the notification tracker so it will never notify again
                    // on subsequent syncs, app restarts, or after cache eviction.
                    notif_insert_stmt.execute(params![&p.env.account_id, dedup_key, now])?;
                }
            }

            if evaluate_notifications && !account_id.is_empty() {
                tx.execute(
                    "INSERT OR IGNORE INTO cache_meta (key, value) VALUES (?1, ?2)",
                    params![&init_key, b"1".as_slice()],
                )?;
            }

            for fid in &touched_folders {
                recompute_folder_counts_tx(&tx, fid)?;
            }

            // Record unique contacts in the same transaction.
            for (clean_email, name_opt) in unique_contacts {
                let hash = self.cipher.blind_index("contact", &clean_email);
                let existing: Option<(String, u32, Vec<u8>)> = tx
                    .query_row(
                        "SELECT id, use_count, enc_contact FROM contacts WHERE email_hash = ?1",
                        params![hash],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;
                let contact = match existing {
                    Some((id, count, enc)) => {
                        let aad = format!("v1:global:contact:{id}");
                        if let Ok(pt) = self.cipher.decrypt(&enc, aad.as_bytes()) {
                            if let Ok(mut c) = serde_json::from_slice::<Contact>(&pt) {
                                if c.name.is_none() {
                                    c.name = name_opt;
                                }
                                c.use_count = count.saturating_add(1);
                                c.last_used_at = now_dt;
                                c
                            } else {
                                continue;
                            }
                        } else {
                            continue;
                        }
                    }
                    None => Contact {
                        id: uuid::Uuid::new_v4().to_string(),
                        name: name_opt,
                        email: clean_email,
                        use_count: 1,
                        last_used_at: now_dt,
                    },
                };
                let aad = format!("v1:global:contact:{}", contact.id);
                let enc = self
                    .cipher
                    .encrypt(&serde_json::to_vec(&contact)?, aad.as_bytes())?;
                tx.execute(
                    "INSERT INTO contacts (id, email_hash, use_count, last_used_at, enc_contact)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(email_hash) DO UPDATE SET
                        use_count = excluded.use_count,
                        last_used_at = excluded.last_used_at,
                        enc_contact = excluded.enc_contact",
                    params![contact.id, hash, contact.use_count, now, enc],
                )?;
            }

            tx.commit()?;
        }

        self.enforce_size_limit()?;
        Ok(report)
    }

    pub fn list_messages(
        &self,
        account_id: &str,
        folder_id: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<MessageEnvelope>> {
        let conn = self.lock_read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, flags, has_body_cached, is_pinned, enc_envelope
             FROM messages
             WHERE account_id = ?1 AND folder_id = ?2
             ORDER BY date_ts DESC
             LIMIT ?3 OFFSET ?4",
        )?;
        let rows = stmt.query_map(params![account_id, folder_id, limit, offset], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, u32>(1)?,
                row.get::<_, i32>(2)? != 0,
                row.get::<_, i32>(3)? != 0,
                row.get::<_, Vec<u8>>(4)?,
            ))
        })?;

        let mut list = Vec::new();
        for row in rows {
            let (id, flags_bits, has_body, is_pinned, enc) = row?;
            let aad = format!("v1:{account_id}:env:{id}");
            let pt = self.cipher.decrypt(&enc, aad.as_bytes())?;
            let mut env: MessageEnvelope = serde_json::from_slice(&pt)?;
            env.flags = MessageFlags::from_bitmask(flags_bits);
            env.has_body_cached = has_body;
            env.is_pinned = is_pinned;
            list.push(env);
        }
        Ok(list)
    }

    /// Loads and decrypts a single message envelope, body, and attachment metadata,
    /// updating `last_accessed_at` for LRU tracking.
    pub fn get_message(
        &self,
        message_id: &str,
    ) -> Result<Option<(MessageEnvelope, Option<CachedBodyPayload>, Vec<AttachmentMeta>)>> {
        let now = Utc::now().timestamp();
        let (env, body, attachments) = {
            let conn = self.lock_read_conn()?;

            let row: Option<(String, u32, i32, i32, Vec<u8>, Option<Vec<u8>>)> = conn
                .query_row(
                    "SELECT account_id, flags, has_body_cached, is_pinned, enc_envelope, enc_body
                     FROM messages WHERE id = ?1",
                    params![message_id],
                    |r| {
                        Ok((
                            r.get(0)?,
                            r.get(1)?,
                            r.get(2)?,
                            r.get(3)?,
                            r.get(4)?,
                            r.get(5)?,
                        ))
                    },
                )
                .optional()?;

            let Some((account_id, flags_bits, has_body, is_pinned, enc_env, enc_body)) = row else {
                return Ok(None);
            };

            let env_aad = format!("v1:{account_id}:env:{message_id}");
            let mut env: MessageEnvelope =
                serde_json::from_slice(&self.cipher.decrypt(&enc_env, env_aad.as_bytes())?)?;
            env.flags = MessageFlags::from_bitmask(flags_bits);
            env.has_body_cached = has_body != 0;
            env.is_pinned = is_pinned != 0;

            let body = match enc_body {
                Some(blob) => {
                    let body_aad = format!("v1:{account_id}:body:{message_id}");
                    let pt = self.cipher.decrypt(&blob, body_aad.as_bytes())?;
                    Some(serde_json::from_slice(&pt)?)
                }
                None => None,
            };

            let mut att_stmt = conn.prepare(
                "SELECT id, enc_meta, enc_data IS NOT NULL FROM attachments WHERE message_id = ?1",
            )?;
            let att_rows = att_stmt.query_map(params![message_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, i32>(2)? != 0,
                ))
            })?;
            let mut attachments = Vec::new();
            for ar in att_rows {
                let (att_id, enc_meta, is_cached) = ar?;
                let meta_aad = format!("v1:{account_id}:attmeta:{att_id}");
                let mut meta: AttachmentMeta =
                    serde_json::from_slice(&self.cipher.decrypt(&enc_meta, meta_aad.as_bytes())?)?;
                meta.is_cached = is_cached;
                attachments.push(meta);
            }
            (env, body, attachments)
        };

        // Best-effort LRU timestamp update: never block reading if a background sync is writing.
        if let Ok(wconn) = self.conn.try_lock() {
            let _ = wconn.execute(
                "UPDATE messages SET last_accessed_at = ?1 WHERE id = ?2",
                params![now, message_id],
            );
        }

        Ok(Some((env, body, attachments)))
    }

    /// Decrypts only the envelope (skipping body and attachment blobs) for fast UI lookups.
    pub fn get_message_envelope(&self, message_id: &str) -> Result<Option<MessageEnvelope>> {
        let conn = self.lock_read_conn()?;
        let row: Option<(String, u32, i32, i32, Vec<u8>)> = conn
            .query_row(
                "SELECT account_id, flags, has_body_cached, is_pinned, enc_envelope
                 FROM messages WHERE id = ?1",
                params![message_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((account_id, flags_bits, has_body, is_pinned, enc_env)) = row else {
            return Ok(None);
        };
        let env_aad = format!("v1:{account_id}:env:{message_id}");
        let mut env: MessageEnvelope =
            serde_json::from_slice(&self.cipher.decrypt(&enc_env, env_aad.as_bytes())?)?;
        env.flags = MessageFlags::from_bitmask(flags_bits);
        env.has_body_cached = has_body != 0;
        env.is_pinned = is_pinned != 0;
        Ok(Some(env))
    }

    /// Ultra-fast, zero-decryption metadata lookup for a batch of message IDs:
    /// returns `(message_id, account_id, folder_id, remote_uid, flags)` in one SQLite lock.
    pub fn get_messages_meta_batch(
        &self,
        message_ids: &[String],
    ) -> Result<Vec<(String, String, String, String, MessageFlags)>> {
        if message_ids.is_empty() {
            return Ok(Vec::new());
        }
        let conn = self.lock_read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, account_id, folder_id, remote_uid, flags FROM messages WHERE id = ?1",
        )?;
        let mut out = Vec::with_capacity(message_ids.len());
        for mid in message_ids {
            if let Some(row) = stmt
                .query_row(params![mid], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        MessageFlags::from_bitmask(r.get::<_, u32>(4)?),
                    ))
                })
                .optional()?
            {
                out.push(row);
            }
        }
        Ok(out)
    }

    /// Decrypts and returns a cached attachment's binary bytes.
    pub fn get_attachment_data(&self, attachment_id: &str) -> Result<Option<(AttachmentMeta, Vec<u8>)>> {
        let now = Utc::now().timestamp();
        let (account_id, enc_meta, blob) = {
            let conn = self.lock_read_conn()?;
            let row: Option<(String, Vec<u8>, Option<Vec<u8>>)> = conn
                .query_row(
                    "SELECT account_id, enc_meta, enc_data FROM attachments WHERE id = ?1",
                    params![attachment_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let Some((account_id, enc_meta, enc_data)) = row else {
                return Ok(None);
            };
            let Some(blob) = enc_data else {
                return Ok(None);
            };
            (account_id, enc_meta, blob)
        };
        if let Ok(wconn) = self.conn.try_lock() {
            let _ = wconn.execute(
                "UPDATE attachments SET last_accessed_at = ?1 WHERE id = ?2",
                params![now, attachment_id],
            );
        }
        let meta_aad = format!("v1:{account_id}:attmeta:{attachment_id}");
        let data_aad = format!("v1:{account_id}:attdata:{attachment_id}");
        let meta: AttachmentMeta =
            serde_json::from_slice(&self.cipher.decrypt(&enc_meta, meta_aad.as_bytes())?)?;
        let data = self.cipher.decrypt(&blob, data_aad.as_bytes())?;
        Ok(Some((meta, data)))
    }

    /// Sets authoritative server-reported `(total_count, unread_count)` for a folder
    /// (e.g. from IMAP `STATUS (MESSAGES UNSEEN)` on Gmail's `[Gmail]/All Mail`).
    pub fn set_folder_counts(
        &self,
        folder_id: &str,
        total_count: u32,
        unread_count: u32,
    ) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE folders SET total_count = ?1, unread_count = ?2 WHERE id = ?3",
            params![total_count, unread_count, folder_id],
        )?;
        Ok(())
    }

    /// Applies authoritative server `(total_count, unread_count)` updates across many folders
    /// in a single SQLite transaction.
    pub fn set_folder_counts_batch(&self, counts: &[(String, u32, u32)]) -> Result<()> {
        if counts.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "UPDATE folders SET total_count = ?1, unread_count = ?2 WHERE id = ?3",
            )?;
            for (folder_id, total_count, unread_count) in counts {
                stmt.execute(params![total_count, unread_count, folder_id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn update_flags(&self, message_id: &str, flags: MessageFlags) -> Result<()> {
        self.update_flags_batch(&[message_id.to_string()], |_| flags)
    }

    /// Updates flags for one or more messages in a single SQLite transaction, propagating to
    /// Gmail label siblings and updating folder unread counts via exact deltas (preserving
    /// authoritative server counts on large folders where only a window of messages is cached).
    pub fn update_flags_batch(
        &self,
        message_ids: &[String],
        mutator: impl Fn(MessageFlags) -> MessageFlags,
    ) -> Result<()> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let mut unread_deltas: std::collections::HashMap<String, i64> =
            std::collections::HashMap::new();
        let mut processed_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        for message_id in message_ids {
            if !processed_ids.insert(message_id.clone()) {
                continue;
            }
            let info: Option<(String, String, u32, Option<String>)> = tx
                .query_row(
                    "SELECT account_id, folder_id, flags, message_id_hash FROM messages WHERE id = ?1",
                    params![message_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;

            let Some((account_id, folder_id, old_bits, msg_id_hash)) = info else {
                continue;
            };
            let old_flags = MessageFlags::from_bitmask(old_bits);
            let new_flags = mutator(old_flags);
            let new_bits = new_flags.to_bitmask();

            if old_bits != new_bits {
                tx.execute(
                    "UPDATE messages SET flags = ?1 WHERE id = ?2",
                    params![new_bits, message_id],
                )?;
                let delta = match (old_flags.seen, new_flags.seen) {
                    (false, true) => -1,
                    (true, false) => 1,
                    _ => 0,
                };
                if delta != 0 {
                    *unread_deltas.entry(folder_id).or_insert(0) += delta;
                }
            }

            // Propagate flags to sibling copies sharing the same RFC 5322 Message-ID in other
            // folders of the same account (crucial for Gmail labels like Inbox + [Gmail]/All Mail).
            if let Some(hash) = msg_id_hash {
                let siblings: Vec<(String, String, u32)> = {
                    let mut stmt = tx.prepare(
                        "SELECT id, folder_id, flags FROM messages
                         WHERE account_id = ?1 AND message_id_hash = ?2 AND id != ?3",
                    )?;
                    let rows = stmt.query_map(params![account_id, hash, message_id], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })?;
                    rows.collect::<std::result::Result<Vec<_>, _>>()?
                };
                for (sid, sfid, s_old_bits) in siblings {
                    processed_ids.insert(sid.clone());
                    let s_old = MessageFlags::from_bitmask(s_old_bits);
                    if s_old_bits != new_bits {
                        tx.execute(
                            "UPDATE messages SET flags = ?1 WHERE id = ?2",
                            params![new_bits, sid],
                        )?;
                        let s_delta = match (s_old.seen, new_flags.seen) {
                            (false, true) => -1,
                            (true, false) => 1,
                            _ => 0,
                        };
                        if s_delta != 0 {
                            *unread_deltas.entry(sfid).or_insert(0) += s_delta;
                        }
                    }
                }
            }
        }

        for (fid, unread_delta) in unread_deltas {
            adjust_folder_counts_tx(&tx, &fid, 0, unread_delta)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_pinned(&self, message_id: &str, pinned: bool) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute(
            "UPDATE messages SET is_pinned = ?1 WHERE id = ?2",
            params![pinned as i32, message_id],
        )?;
        Ok(())
    }

    pub fn move_message(&self, message_id: &str, target_folder_id: &str) -> Result<()> {
        self.move_messages(&[message_id.to_string()], target_folder_id)
    }

    pub fn move_messages(&self, message_ids: &[String], target_folder_id: &str) -> Result<()> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let mut deltas: std::collections::HashMap<String, (i64, i64)> =
            std::collections::HashMap::new();

        for message_id in message_ids {
            let row: Option<(String, u32)> = tx
                .query_row(
                    "SELECT folder_id, flags FROM messages WHERE id = ?1",
                    params![message_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((old_folder, flags_bits)) = row else {
                continue;
            };
            if old_folder == target_folder_id {
                continue;
            }
            let unread = if !MessageFlags::from_bitmask(flags_bits).seen {
                1
            } else {
                0
            };
            tx.execute(
                "UPDATE messages SET folder_id = ?1 WHERE id = ?2",
                params![target_folder_id, message_id],
            )?;
            let old_entry = deltas.entry(old_folder).or_insert((0, 0));
            old_entry.0 -= 1;
            old_entry.1 -= unread;
            let new_entry = deltas.entry(target_folder_id.to_string()).or_insert((0, 0));
            new_entry.0 += 1;
            new_entry.1 += unread;
        }

        for (fid, (t_delta, u_delta)) in deltas {
            adjust_folder_counts_tx(&tx, &fid, t_delta, u_delta)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_message(&self, message_id: &str) -> Result<()> {
        self.delete_messages_and_siblings(&[message_id.to_string()], false, None)
    }

    /// Deletes a cached message and optionally any sibling copies sharing the same
    /// `message_id_hash` in other non-Trash folders (e.g. Gmail's `[Gmail]/All Mail`
    /// and label folders when a message is moved to `[Gmail]/Trash`).
    pub fn delete_message_and_siblings(
        &self,
        message_id: &str,
        remove_non_trash_siblings: bool,
        trash_folder_id: Option<&str>,
    ) -> Result<()> {
        self.delete_messages_and_siblings(
            &[message_id.to_string()],
            remove_non_trash_siblings,
            trash_folder_id,
        )
    }

    /// Deletes a batch of cached messages (and optional Gmail non-Trash siblings) in a
    /// single SQLite transaction, adjusting folder total/unread counts by exact deltas.
    pub fn delete_messages_and_siblings(
        &self,
        message_ids: &[String],
        remove_non_trash_siblings: bool,
        trash_folder_id: Option<&str>,
    ) -> Result<()> {
        if message_ids.is_empty() {
            return Ok(());
        }
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        // folder_id -> (total_delta, unread_delta)
        let mut deltas: std::collections::HashMap<String, (i64, i64)> =
            std::collections::HashMap::new();
        let mut deleted_set: std::collections::HashSet<String> =
            std::collections::HashSet::new();

        for message_id in message_ids {
            if !deleted_set.insert(message_id.clone()) {
                continue;
            }
            let target: Option<(String, String, u32, Option<String>)> = tx
                .query_row(
                    "SELECT account_id, folder_id, flags, message_id_hash FROM messages WHERE id = ?1",
                    params![message_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;

            if let Some((account_id, folder_id, flags_bits, msg_hash)) = target {
                let unread = if !MessageFlags::from_bitmask(flags_bits).seen {
                    1
                } else {
                    0
                };
                tx.execute("DELETE FROM messages WHERE id = ?1", params![message_id])?;
                let e = deltas.entry(folder_id).or_insert((0, 0));
                e.0 -= 1;
                e.1 -= unread;

                if remove_non_trash_siblings {
                    if let Some(hash) = msg_hash {
                        let mut siblings: Vec<(String, String, u32)> = Vec::new();
                        {
                            let mut stmt = tx.prepare(
                                "SELECT id, folder_id, flags FROM messages
                                 WHERE account_id = ?1 AND message_id_hash = ?2 AND id != ?3",
                            )?;
                            let rows = stmt.query_map(
                                params![account_id, hash, message_id],
                                |r| {
                                    Ok((
                                        r.get::<_, String>(0)?,
                                        r.get::<_, String>(1)?,
                                        r.get::<_, u32>(2)?,
                                    ))
                                },
                            )?;
                            for row in rows {
                                let (sid, sfid, sbits) = row?;
                                if trash_folder_id != Some(sfid.as_str()) {
                                    siblings.push((sid, sfid, sbits));
                                }
                            }
                        }
                        for (sid, sfid, sbits) in siblings {
                            if deleted_set.insert(sid.clone()) {
                                let sunread = if !MessageFlags::from_bitmask(sbits).seen {
                                    1
                                } else {
                                    0
                                };
                                tx.execute("DELETE FROM messages WHERE id = ?1", params![sid])?;
                                let se = deltas.entry(sfid).or_insert((0, 0));
                                se.0 -= 1;
                                se.1 -= sunread;
                            }
                        }
                    }
                }
            }
        }

        for (fid, (t_delta, u_delta)) in deltas {
            adjust_folder_counts_tx(&tx, &fid, t_delta, u_delta)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Removes all cached messages belonging to `folder_id` and resets its counts to 0.
    pub fn clear_folder_messages(&self, folder_id: &str) -> Result<usize> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        let removed = tx.execute(
            "DELETE FROM messages WHERE folder_id = ?1",
            params![folder_id],
        )?;
        recompute_folder_counts_tx(&tx, folder_id)?;
        tx.commit()?;
        Ok(removed)
    }

    /// Lists all `remote_uid` values currently cached in `folder_id`.
    pub fn list_folder_remote_uids(&self, folder_id: &str) -> Result<Vec<String>> {
        let conn = self.lock_read_conn()?;
        let mut stmt = conn.prepare("SELECT remote_uid FROM messages WHERE folder_id = ?1")?;
        let rows = stmt.query_map(params![folder_id], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn delete_account_data(&self, account_id: &str) -> Result<()> {
        let mut conn = self.lock_conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM attachments WHERE account_id = ?1",
            params![account_id],
        )?;
        tx.execute(
            "DELETE FROM messages WHERE account_id = ?1",
            params![account_id],
        )?;
        tx.execute(
            "DELETE FROM folders WHERE account_id = ?1",
            params![account_id],
        )?;
        tx.execute(
            "DELETE FROM drafts WHERE account_id = ?1",
            params![account_id],
        )?;
        tx.execute(
            "DELETE FROM pop3_seen_uids WHERE account_id = ?1",
            params![account_id],
        )?;
        tx.execute(
            "DELETE FROM notified_messages WHERE account_id = ?1",
            params![account_id],
        )?;
        let init_key = format!("account_initial_sync_done:{account_id}");
        tx.execute(
            "DELETE FROM cache_meta WHERE key = ?1",
            params![init_key],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Searches decrypted envelopes (and optionally cached bodies) in memory so no plaintext
    /// search index ever touches disk. Releases the SQLite read lock before CPU-intensive
    /// decryption so UI reads remain responsive during search.
    pub fn search_messages(
        &self,
        account_id: Option<&str>,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MessageEnvelope>> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }

        // Pass 1: Read only lightweight encrypted envelopes under a brief read lock.
        let env_rows: Vec<(String, String, u32, bool, bool, Vec<u8>)> = {
            let conn = self.lock_read_conn()?;
            let mut sql = String::from(
                "SELECT id, account_id, flags, has_body_cached, is_pinned, enc_envelope
                 FROM messages ",
            );
            if account_id.is_some() {
                sql.push_str("WHERE account_id = ?1 ");
            }
            sql.push_str("ORDER BY date_ts DESC LIMIT 2000");

            let mut stmt = conn.prepare(&sql)?;
            if let Some(acct) = account_id {
                let rows = stmt.query_map(params![acct], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, u32>(2)?,
                        r.get::<_, i32>(3)? != 0,
                        r.get::<_, i32>(4)? != 0,
                        r.get::<_, Vec<u8>>(5)?,
                    ))
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            } else {
                let rows = stmt.query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, u32>(2)?,
                        r.get::<_, i32>(3)? != 0,
                        r.get::<_, i32>(4)? != 0,
                        r.get::<_, Vec<u8>>(5)?,
                    ))
                })?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            }
        };

        let mut matches = Vec::new();
        let mut body_candidates: Vec<MessageEnvelope> = Vec::new();

        for (id, acct, flags_bits, has_body, is_pinned, enc_env) in env_rows {
            let env_aad = format!("v1:{acct}:env:{id}");
            let Ok(pt) = self.cipher.decrypt(&enc_env, env_aad.as_bytes()) else {
                continue;
            };
            let Ok(mut env) = serde_json::from_slice::<MessageEnvelope>(&pt) else {
                continue;
            };
            env.flags = MessageFlags::from_bitmask(flags_bits);
            env.has_body_cached = has_body;
            env.is_pinned = is_pinned;

            let hit_env = env.subject.to_ascii_lowercase().contains(&needle)
                || env.snippet.to_ascii_lowercase().contains(&needle)
                || env.from.iter().any(|a| {
                    a.address.to_ascii_lowercase().contains(&needle)
                        || a.name
                            .as_deref()
                            .map(|n| n.to_ascii_lowercase().contains(&needle))
                            .unwrap_or(false)
                })
                || env
                    .to
                    .iter()
                    .any(|a| a.address.to_ascii_lowercase().contains(&needle));

            if hit_env {
                matches.push(env);
                if matches.len() >= limit {
                    return Ok(matches);
                }
            } else if has_body {
                body_candidates.push(env);
            }
        }

        // Pass 2: Check cached bodies in small chunks (brief lock per chunk) only if still under limit.
        for chunk in body_candidates.chunks(64) {
            if matches.len() >= limit {
                break;
            }
            let blobs: Vec<(usize, Vec<u8>)> = {
                let conn = self.lock_read_conn()?;
                let mut stmt = conn.prepare("SELECT enc_body FROM messages WHERE id = ?1")?;
                let mut out = Vec::new();
                for (idx, env) in chunk.iter().enumerate() {
                    if let Ok(Some(blob)) = stmt.query_row(params![env.id], |r| {
                        r.get::<_, Option<Vec<u8>>>(0)
                    }) {
                        out.push((idx, blob));
                    }
                }
                out
            };

            for (idx, blob) in blobs {
                let env = &chunk[idx];
                let body_aad = format!("v1:{}:body:{}", env.account_id, env.id);
                if let Ok(bpt) = self.cipher.decrypt(&blob, body_aad.as_bytes()) {
                    if let Ok(payload) = serde_json::from_slice::<CachedBodyPayload>(&bpt) {
                        if payload
                            .text_body
                            .as_deref()
                            .map(|t| t.to_ascii_lowercase().contains(&needle))
                            .unwrap_or(false)
                        {
                            matches.push(env.clone());
                            if matches.len() >= limit {
                                break;
                            }
                        }
                    }
                }
            }
        }
        Ok(matches)
    }

    // --- Drafts (encrypted) ---

    pub fn save_draft(&self, draft: &DraftMessage) -> Result<()> {
        let aad = format!("v1:{}:draft:{}", draft.account_id, draft.id);
        let enc = self
            .cipher
            .encrypt(&serde_json::to_vec(draft)?, aad.as_bytes())?;
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT INTO drafts (id, account_id, updated_at, enc_draft)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
                account_id = excluded.account_id,
                updated_at = excluded.updated_at,
                enc_draft = excluded.enc_draft",
            params![draft.id, draft.account_id, draft.updated_at.timestamp(), enc],
        )?;
        Ok(())
    }

    pub fn list_drafts(&self, account_id: Option<&str>) -> Result<Vec<DraftMessage>> {
        let conn = self.lock_read_conn()?;
        let mut drafts = Vec::new();
        if let Some(acct) = account_id {
            let mut stmt = conn.prepare(
                "SELECT id, account_id, enc_draft FROM drafts WHERE account_id = ?1 ORDER BY updated_at DESC",
            )?;
            let rows = stmt.query_map(params![acct], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, a, enc) = row?;
                let aad = format!("v1:{a}:draft:{id}");
                let pt = self.cipher.decrypt(&enc, aad.as_bytes())?;
                drafts.push(serde_json::from_slice(&pt)?);
            }
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, account_id, enc_draft FROM drafts ORDER BY updated_at DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            })?;
            for row in rows {
                let (id, a, enc) = row?;
                let aad = format!("v1:{a}:draft:{id}");
                let pt = self.cipher.decrypt(&enc, aad.as_bytes())?;
                drafts.push(serde_json::from_slice(&pt)?);
            }
        }
        Ok(drafts)
    }

    pub fn delete_draft(&self, draft_id: &str) -> Result<()> {
        let conn = self.lock_conn()?;
        conn.execute("DELETE FROM drafts WHERE id = ?1", params![draft_id])?;
        Ok(())
    }

    pub fn get_draft(&self, draft_id: &str) -> Result<Option<DraftMessage>> {
        let conn = self.lock_read_conn()?;
        let row: Option<(String, Vec<u8>)> = conn
            .query_row(
                "SELECT account_id, enc_draft FROM drafts WHERE id = ?1",
                params![draft_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((acct, enc)) = row else {
            return Ok(None);
        };
        let aad = format!("v1:{acct}:draft:{draft_id}");
        let pt = self.cipher.decrypt(&enc, aad.as_bytes())?;
        Ok(Some(serde_json::from_slice(&pt)?))
    }

    // --- Contacts autocomplete (encrypted) ---

    pub fn record_contact(&self, name: Option<&str>, email: &str) -> Result<()> {
        let clean_email = email.trim().to_ascii_lowercase();
        if clean_email.is_empty() || !clean_email.contains('@') {
            return Ok(());
        }
        let hash = self.cipher.blind_index("contact", &clean_email);
        let now = Utc::now();
        let conn = self.lock_conn()?;

        let existing: Option<(String, u32, Vec<u8>)> = conn
            .query_row(
                "SELECT id, use_count, enc_contact FROM contacts WHERE email_hash = ?1",
                params![hash],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;

        let contact = match existing {
            Some((id, count, enc)) => {
                let aad = format!("v1:global:contact:{id}");
                let mut existing_c: Contact =
                    serde_json::from_slice(&self.cipher.decrypt(&enc, aad.as_bytes())?)?;
                if existing_c.name.is_none() {
                    existing_c.name = name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
                }
                existing_c.use_count = count.saturating_add(1);
                existing_c.last_used_at = now;
                existing_c
            }
            None => Contact {
                id: uuid::Uuid::new_v4().to_string(),
                name: name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
                email: clean_email,
                use_count: 1,
                last_used_at: now,
            },
        };

        let aad = format!("v1:global:contact:{}", contact.id);
        let enc = self
            .cipher
            .encrypt(&serde_json::to_vec(&contact)?, aad.as_bytes())?;
        conn.execute(
            "INSERT INTO contacts (id, email_hash, use_count, last_used_at, enc_contact)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(email_hash) DO UPDATE SET
                use_count = excluded.use_count,
                last_used_at = excluded.last_used_at,
                enc_contact = excluded.enc_contact",
            params![
                contact.id,
                hash,
                contact.use_count,
                now.timestamp(),
                enc
            ],
        )?;
        Ok(())
    }

    pub fn search_contacts(&self, prefix: &str, limit: usize) -> Result<Vec<Contact>> {
        let needle = prefix.trim().to_ascii_lowercase();
        let conn = self.lock_read_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, enc_contact FROM contacts ORDER BY use_count DESC, last_used_at DESC LIMIT 500",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, enc) = row?;
            let aad = format!("v1:global:contact:{id}");
            if let Ok(pt) = self.cipher.decrypt(&enc, aad.as_bytes()) {
                if let Ok(c) = serde_json::from_slice::<Contact>(&pt) {
                    if needle.is_empty()
                        || c.email.to_ascii_lowercase().contains(&needle)
                        || c.name
                            .as_deref()
                            .map(|n| n.to_ascii_lowercase().contains(&needle))
                            .unwrap_or(false)
                    {
                        out.push(c);
                        if out.len() >= limit {
                            break;
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    // --- POP3 UIDL tracking ---

    pub fn is_pop3_uidl_seen(&self, account_id: &str, uidl: &str) -> Result<bool> {
        let hash = self.cipher.blind_index("pop3uidl", uidl);
        let conn = self.lock_read_conn()?;
        let found: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM pop3_seen_uids WHERE account_id = ?1 AND uidl_hash = ?2",
                params![account_id, hash],
                |r| r.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    pub fn mark_pop3_uidl_seen(&self, account_id: &str, uidl: &str) -> Result<()> {
        let hash = self.cipher.blind_index("pop3uidl", uidl);
        let conn = self.lock_conn()?;
        conn.execute(
            "INSERT OR IGNORE INTO pop3_seen_uids (account_id, uidl_hash, fetched_at) VALUES (?1, ?2, ?3)",
            params![account_id, hash, Utc::now().timestamp()],
        )?;
        Ok(())
    }

    /// Returns the highest numeric IMAP UID cached in a folder (for incremental sync).
    pub fn highest_numeric_uid(&self, account_id: &str, folder_id: &str) -> Result<u32> {
        let conn = self.lock_read_conn()?;
        let max_uid: Option<i64> = conn.query_row(
            "SELECT MAX(CAST(remote_uid AS INTEGER))
             FROM messages
             WHERE account_id = ?1 AND folder_id = ?2
               AND length(remote_uid) > 0
               AND remote_uid NOT GLOB '*[^0-9]*'",
            params![account_id, folder_id],
            |r| r.get(0),
        )?;
        Ok(max_uid.and_then(|v| u32::try_from(v).ok()).unwrap_or(0))
    }

    /// Returns the lowest numeric IMAP UID cached in a folder (for loading older pages on scroll).
    pub fn lowest_numeric_uid(&self, account_id: &str, folder_id: &str) -> Result<Option<u32>> {
        let conn = self.lock_read_conn()?;
        let min_uid: Option<i64> = conn.query_row(
            "SELECT MIN(CAST(remote_uid AS INTEGER))
             FROM messages
             WHERE account_id = ?1 AND folder_id = ?2
               AND length(remote_uid) > 0
               AND remote_uid NOT GLOB '*[^0-9]*'
               AND CAST(remote_uid AS INTEGER) > 0",
            params![account_id, folder_id],
            |r| r.get(0),
        )?;
        Ok(min_uid.and_then(|v| u32::try_from(v).ok()).filter(|&v| v > 0))
    }

    /// Returns how many messages are currently cached locally in `folder_id`.
    pub fn count_folder_messages(&self, account_id: &str, folder_id: &str) -> Result<u32> {
        let conn = self.lock_read_conn()?;
        let count: u32 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE account_id = ?1 AND folder_id = ?2",
            params![account_id, folder_id],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    // --- Size Limit & LRU Eviction Engine ---

    /// Enforces the user-configured maximum cache size by evicting LRU items in tiers:
    /// 1. Cached binary attachment payloads (oldest accessed first)
    /// 2. Cached message bodies for non-pinned messages (oldest accessed first, keeping envelopes)
    /// 3. Oldest non-pinned message envelopes if still over budget
    pub fn enforce_size_limit(&self) -> Result<u64> {
        let budget = self.max_bytes();
        let mut evicted_bytes = 0u64;
        let mut conn = self.lock_conn()?;

        let current_usage = query_total_encrypted_bytes(&conn)?;
        if current_usage <= budget {
            return Ok(0);
        }

        let mut remaining_to_free = current_usage - budget;
        let tx = conn.transaction()?;

        // Tier 1: Evict attachment binary payloads (LRU) in bounded pages using stored enc_size_bytes
        while remaining_to_free > 0 {
            let candidates: Vec<(String, i64)> = {
                let mut stmt = tx.prepare(
                    "SELECT a.id, a.enc_size_bytes
                     FROM attachments a
                     JOIN messages m ON m.id = a.message_id
                     WHERE a.enc_data IS NOT NULL AND m.is_pinned = 0
                     ORDER BY a.last_accessed_at ASC
                     LIMIT 128",
                )?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            if candidates.is_empty() {
                break;
            }
            for (att_id, total_size) in candidates {
                if remaining_to_free == 0 {
                    break;
                }
                let meta_len: i64 = tx.query_row(
                    "SELECT length(enc_meta) FROM attachments WHERE id = ?1",
                    params![att_id],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "UPDATE attachments SET enc_data = NULL, enc_size_bytes = ?1 WHERE id = ?2",
                    params![meta_len, att_id],
                )?;
                let freed = (total_size - meta_len).max(0) as u64;
                evicted_bytes += freed;
                remaining_to_free = remaining_to_free.saturating_sub(freed);
            }
        }

        // Tier 2: Evict cached bodies of non-pinned messages (LRU) in bounded pages, preserving envelopes
        while remaining_to_free > 0 {
            let candidates: Vec<(String, i64)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, enc_size_bytes
                     FROM messages
                     WHERE enc_body IS NOT NULL AND is_pinned = 0
                     ORDER BY last_accessed_at ASC
                     LIMIT 128",
                )?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<std::result::Result<Vec<_>, _>>()?
            };
            if candidates.is_empty() {
                break;
            }
            for (msg_id, total_size) in candidates {
                if remaining_to_free == 0 {
                    break;
                }
                let env_len: i64 = tx.query_row(
                    "SELECT length(enc_envelope) FROM messages WHERE id = ?1",
                    params![msg_id],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "UPDATE messages SET enc_body = NULL, has_body_cached = 0, enc_size_bytes = ?1 WHERE id = ?2",
                    params![env_len, msg_id],
                )?;
                let freed = (total_size - env_len).max(0) as u64;
                evicted_bytes += freed;
                remaining_to_free = remaining_to_free.saturating_sub(freed);
            }
        }

        // Tier 3: Evict oldest non-pinned envelopes in bounded pages if budget is still exceeded
        if remaining_to_free > 0 {
            let mut touched_folders = std::collections::HashSet::new();
            while remaining_to_free > 0 {
                let candidates: Vec<(String, String, i64)> = {
                    let mut stmt = tx.prepare(
                        "SELECT id, folder_id, enc_size_bytes
                         FROM messages
                         WHERE is_pinned = 0
                         ORDER BY last_accessed_at ASC
                         LIMIT 128",
                    )?;
                    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                    rows.collect::<std::result::Result<Vec<_>, _>>()?
                };
                if candidates.is_empty() {
                    break;
                }
                for (msg_id, folder_id, size_b) in candidates {
                    if remaining_to_free == 0 {
                        break;
                    }
                    tx.execute("DELETE FROM messages WHERE id = ?1", params![msg_id])?;
                    touched_folders.insert(folder_id);
                    let freed = size_b.max(0) as u64;
                    evicted_bytes += freed;
                    remaining_to_free = remaining_to_free.saturating_sub(freed);
                }
            }
            for fid in touched_folders {
                recompute_folder_counts_tx(&tx, &fid)?;
            }
        }

        tx.commit()?;
        if evicted_bytes > 0 {
            let _ = conn.execute_batch("PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(PASSIVE);");
        }
        Ok(evicted_bytes)
    }

    /// Reclaims free SQLite pages securely on disk.
    pub fn compact(&self) -> Result<CacheStats> {
        {
            let conn = self.lock_conn()?;
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        }
        self.stats()
    }

    /// Clears all cached emails & attachments (preserving drafts and contacts).
    pub fn clear_mail_cache(&self) -> Result<CacheStats> {
        {
            let mut conn = self.lock_conn()?;
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM attachments", [])?;
            tx.execute("DELETE FROM messages", [])?;
            tx.execute(
                "UPDATE folders SET unread_count = 0, total_count = 0",
                [],
            )?;
            tx.commit()?;
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")?;
        }
        self.stats()
    }

    pub fn stats(&self) -> Result<CacheStats> {
        let conn = self.lock_read_conn()?;
        let used_bytes = query_total_encrypted_bytes(&conn)?;
        let message_count: u64 =
            conn.query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0))?;
        let cached_body_count: u64 = conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE has_body_cached = 1",
            [],
            |r| r.get(0),
        )?;
        let attachment_count: u64 = conn.query_row(
            "SELECT COUNT(*) FROM attachments WHERE enc_data IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        let mut db_file_bytes = std::fs::metadata(&self.db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        for suffix in ["-wal", "-shm"] {
            let mut side = self.db_path.as_os_str().to_os_string();
            side.push(suffix);
            if let Ok(m) = std::fs::metadata(&side) {
                db_file_bytes = db_file_bytes.saturating_add(m.len());
            }
        }
        let max_bytes = self.max_bytes();

        Ok(CacheStats {
            used_bytes,
            max_bytes,
            max_size_mb: max_bytes / (1024 * 1024),
            message_count,
            cached_body_count,
            attachment_count,
            db_file_bytes,
            cipher_name: CIPHER_NAME.to_string(),
        })
    }

    /// Helper for tests: directly override byte budget for fine-grained eviction tests.
    #[cfg(test)]
    pub(crate) fn set_max_bytes_for_test(&self, bytes: u64) -> Result<u64> {
        *self.max_bytes.lock().unwrap() = bytes;
        self.enforce_size_limit()
    }
}

impl Drop for EncryptedCache {
    fn drop(&mut self) {
        if let Ok(conn) = self.conn.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }
}

fn query_total_encrypted_bytes(conn: &Connection) -> Result<u64> {
    let msg_bytes: i64 = conn.query_row(
        "SELECT COALESCE(SUM(enc_size_bytes), 0) FROM messages",
        [],
        |r| r.get(0),
    )?;
    let att_bytes: i64 = conn.query_row(
        "SELECT COALESCE(SUM(enc_size_bytes), 0) FROM attachments",
        [],
        |r| r.get(0),
    )?;
    Ok((msg_bytes.max(0) + att_bytes.max(0)) as u64)
}

fn recompute_folder_counts_tx(tx: &rusqlite::Transaction<'_>, folder_id: &str) -> Result<()> {
    let total: u32 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE folder_id = ?1",
        params![folder_id],
        |r| r.get(0),
    )?;
    let unread: u32 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND (flags & 1) = 0",
        params![folder_id],
        |r| r.get(0),
    )?;
    tx.execute(
        "UPDATE folders SET total_count = ?1, unread_count = ?2 WHERE id = ?3",
        params![total, unread, folder_id],
    )?;
    Ok(())
}

/// Adjusts a folder's stored `(total_count, unread_count)` by exact deltas while preserving
/// authoritative server counts on large folders where only a subset of messages is cached locally.
fn adjust_folder_counts_tx(
    tx: &rusqlite::Transaction<'_>,
    folder_id: &str,
    total_delta: i64,
    unread_delta: i64,
) -> Result<()> {
    let local_total: u32 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE folder_id = ?1",
        params![folder_id],
        |r| r.get(0),
    )?;
    let local_unread: u32 = tx.query_row(
        "SELECT COUNT(*) FROM messages WHERE folder_id = ?1 AND (flags & 1) = 0",
        params![folder_id],
        |r| r.get(0),
    )?;
    let current: Option<(u32, u32)> = tx
        .query_row(
            "SELECT total_count, unread_count FROM folders WHERE id = ?1",
            params![folder_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (next_total, next_unread) = if let Some((cur_total, cur_unread)) = current {
        let t = (cur_total as i64 + total_delta).max(local_total as i64) as u32;
        let u = (cur_unread as i64 + unread_delta)
            .max(local_unread as i64)
            .min(t as i64) as u32;
        (t, u)
    } else {
        (local_total, local_unread)
    };
    tx.execute(
        "UPDATE folders SET total_count = ?1, unread_count = ?2 WHERE id = ?3",
        params![next_total, next_unread, folder_id],
    )?;
    Ok(())
}

pub fn format_timestamp(dt: &DateTime<Utc>) -> String {
    dt.to_rfc3339()
}

/// Result of checking free disk space for a requested cache size limit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheDiskCheck {
    pub cache_path: String,
    pub disk_info_available: bool,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub current_cache_bytes: u64,
    pub requested_max_bytes: u64,
    pub projected_free_bytes: u64,
    pub projected_free_percent: f64,
    pub min_recommended_free_bytes: u64,
    pub low_space_warning: bool,
    pub warning_message: Option<String>,
}

/// Queries `(total_bytes, available_bytes)` for the filesystem containing `path`
/// (walking up to the nearest existing ancestor if `path` does not exist yet).
pub fn query_filesystem_space(path: &Path) -> Option<(u64, u64)> {
    let mut probe = path;
    while !probe.exists() {
        probe = probe.parent()?;
    }

    #[cfg(unix)]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        let c_path = CString::new(probe.as_os_str().as_bytes()).ok()?;
        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
        if rc != 0 {
            return None;
        }
        let block_size = if stat.f_frsize > 0 {
            stat.f_frsize as u64
        } else {
            stat.f_bsize as u64
        };
        let total = (stat.f_blocks as u64).saturating_mul(block_size);
        let available = (stat.f_bavail as u64).saturating_mul(block_size);
        Some((total, available))
    }

    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(
                lp_directory_name: *const u16,
                lp_free_bytes_available_to_caller: *mut u64,
                lp_total_number_of_bytes: *mut u64,
                lp_total_number_of_free_bytes: *mut u64,
            ) -> i32;
        }
        let mut wide: Vec<u16> = probe.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut free_avail: u64 = 0;
        let mut total: u64 = 0;
        let mut total_free: u64 = 0;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free_avail,
                &mut total,
                &mut total_free,
            )
        };
        if ok == 0 {
            return None;
        }
        Some((total, free_avail))
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = probe;
        None
    }
}

/// Pure disk-space evaluation helper: warns if filling the cache to `requested_max_mb`
/// would leave strictly less than 10% of the filesystem free.
pub fn evaluate_disk_space_math(
    cache_path: &Path,
    disk_space: Option<(u64, u64)>,
    current_cache_bytes: u64,
    requested_max_mb: u64,
) -> CacheDiskCheck {
    let clamped_mb = crate::config::CacheConfig::clamp_max_size_mb(requested_max_mb);
    let requested_max_bytes = clamped_mb.saturating_mul(1024 * 1024);
    let path_str = cache_path.display().to_string();

    let Some((total_bytes, available_bytes)) = disk_space.filter(|(t, _)| *t > 0) else {
        return CacheDiskCheck {
            cache_path: path_str,
            disk_info_available: false,
            total_bytes: 0,
            available_bytes: 0,
            current_cache_bytes,
            requested_max_bytes,
            projected_free_bytes: 0,
            projected_free_percent: 0.0,
            min_recommended_free_bytes: 0,
            low_space_warning: false,
            warning_message: None,
        };
    };

    let additional_bytes = requested_max_bytes.saturating_sub(current_cache_bytes);
    let projected_free_bytes = available_bytes.saturating_sub(additional_bytes);
    let projected_free_percent = (projected_free_bytes as f64 / total_bytes as f64) * 100.0;
    let min_recommended_free_bytes = total_bytes / 10;
    let low_space_warning = (projected_free_bytes as u128) * 10 < (total_bytes as u128);

    let warning_message = if low_space_warning {
        if additional_bytes > available_bytes {
            Some(format!(
                "Warning: A {} cache limit exceeds the {} currently available on {}. Filling the cache would exhaust disk space (recommended minimum free space: 10%, {}).",
                format_human_bytes(requested_max_bytes),
                format_human_bytes(available_bytes),
                path_str,
                format_human_bytes(min_recommended_free_bytes),
            ))
        } else {
            Some(format!(
                "Warning: Setting the cache limit to {} would leave only {} ({:.1}%) free on {} if full, which is below the recommended 10% free space threshold ({}).",
                format_human_bytes(requested_max_bytes),
                format_human_bytes(projected_free_bytes),
                projected_free_percent,
                path_str,
                format_human_bytes(min_recommended_free_bytes),
            ))
        }
    } else {
        None
    };

    CacheDiskCheck {
        cache_path: path_str,
        disk_info_available: true,
        total_bytes,
        available_bytes,
        current_cache_bytes,
        requested_max_bytes,
        projected_free_bytes,
        projected_free_percent,
        min_recommended_free_bytes,
        low_space_warning,
        warning_message,
    }
}

/// Measures on-disk cache size and evaluates filesystem free space for `requested_max_mb`.
pub fn evaluate_cache_disk_space(cache_dir: &Path, requested_max_mb: u64) -> CacheDiskCheck {
    let mut on_disk = 0u64;
    for name in ["mail_cache.db", "mail_cache.db-wal", "mail_cache.db-shm"] {
        if let Ok(meta) = std::fs::metadata(cache_dir.join(name)) {
            on_disk = on_disk.saturating_add(meta.len());
        }
    }
    let space = query_filesystem_space(cache_dir);
    evaluate_disk_space_math(cache_dir, space, on_disk, requested_max_mb)
}

fn format_human_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{EmailAddress, SecurityMetadata};

    fn sample_envelope(id: &str, subject: &str, offset_secs: i64) -> MessageEnvelope {
        MessageEnvelope {
            id: id.to_string(),
            account_id: "acct1".to_string(),
            folder_id: "acct1:INBOX".to_string(),
            remote_uid: id.to_string(),
            message_id_header: Some(format!("<{id}@example.com>")),
            in_reply_to: None,
            references: vec![],
            subject: subject.to_string(),
            from: vec![EmailAddress::new(Some("Alice".into()), "alice@example.com")],
            to: vec![EmailAddress::new(Some("Bob".into()), "bob@example.com")],
            cc: vec![],
            reply_to: vec![],
            date: DateTime::from_timestamp(1_700_000_000 + offset_secs, 0).unwrap(),
            snippet: "Hello secret snippet".to_string(),
            flags: MessageFlags::default(),
            has_attachments: false,
            has_body_cached: true,
            size_bytes: 1024,
            is_pinned: false,
            security: SecurityMetadata::default(),
        }
    }

    #[test]
    fn encrypted_at_rest_and_lru_eviction() {
        let tmp = tempfile::tempdir().unwrap();
        let cipher = VaultCipher::generate_random();
        let cache = EncryptedCache::open(tmp.path(), cipher, 64).unwrap();
        cache.ensure_default_folders("acct1").unwrap();

        let secret_marker = "TOP_SECRET_TENEBRAE_CONTENT_998877";
        for i in 0..5 {
            let env = sample_envelope(&format!("m{i}"), &format!("Subject {i} {secret_marker}"), i * 10);
            let body = CachedBodyPayload {
                text_body: Some(format!("Body {i}: {}", "A".repeat(4096))),
                raw_html_body: None,
            };
            cache
                .upsert_message(&env, Some(&body), &[], true, 10 * 1024 * 1024)
                .unwrap();
        }

        // Verify plaintext NEVER appears in the SQLite file on disk!
        let raw_db_bytes = std::fs::read(tmp.path().join("mail_cache.db")).unwrap();
        assert!(
            !raw_db_bytes
                .windows(secret_marker.len())
                .any(|w| w == secret_marker.as_bytes()),
            "Plaintext subject leaked into SQLite database!"
        );

        // Search still finds decrypted content in memory.
        let found = cache.search_messages(Some("acct1"), "Subject 3", 10).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "m3");

        // Enforce tight byte budget -> oldest bodies should be evicted!
        let before = cache.stats().unwrap();
        assert!(before.used_bytes > 15_000);
        let freed = cache.set_max_bytes_for_test(8_000).unwrap();
        assert!(freed > 0);
        let after = cache.stats().unwrap();
        assert!(after.used_bytes <= 8_000);
    }

    #[test]
    fn marking_read_propagates_to_gmail_all_mail_sibling_and_updates_unread() {
        let tmp = tempfile::tempdir().unwrap();
        let cipher = VaultCipher::generate_random();
        let cache = EncryptedCache::open(tmp.path(), cipher, 64).unwrap();

        let inbox = Folder {
            id: "acct1:INBOX".into(),
            account_id: "acct1".into(),
            name: "Inbox".into(),
            remote_path: "INBOX".into(),
            full_path: "INBOX".into(),
            parent_path: None,
            depth: 0,
            selectable: true,
            has_children: false,
            role: FolderRole::Inbox,
            unread_count: 0,
            total_count: 0,
            uid_validity: None,
            has_new_messages: false,
        };
        let all_mail = Folder {
            id: "acct1:[Gmail]/All Mail".into(),
            account_id: "acct1".into(),
            name: "All Mail".into(),
            remote_path: "[Gmail]/All Mail".into(),
            full_path: "All Mail".into(),
            parent_path: None,
            depth: 0,
            selectable: true,
            has_children: false,
            role: FolderRole::Archive,
            unread_count: 0,
            total_count: 0,
            uid_validity: None,
            has_new_messages: false,
        };
        cache.upsert_folder(&inbox).unwrap();
        cache.upsert_folder(&all_mail).unwrap();

        // Same email (identical Message-ID header) cached in both Inbox and [Gmail]/All Mail.
        let mut env_inbox = sample_envelope("inbox-1", "Shared Gmail Message", 0);
        env_inbox.message_id_header = Some("<shared-gmail-msg@example.com>".into());
        let mut env_all = sample_envelope("all-1", "Shared Gmail Message", 0);
        env_all.folder_id = all_mail.id.clone();
        env_all.message_id_header = Some("<shared-gmail-msg@example.com>".into());

        cache.upsert_message(&env_inbox, None, &[], true, 1024).unwrap();
        cache.upsert_message(&env_all, None, &[], true, 1024).unwrap();

        let before_all = cache
            .list_folders("acct1")
            .unwrap()
            .into_iter()
            .find(|f| f.id == all_mail.id)
            .unwrap();
        assert_eq!(before_all.unread_count, 1);

        // Mark read in Inbox -> [Gmail]/All Mail copy and unread count must also update!
        cache
            .update_flags(
                "inbox-1",
                MessageFlags {
                    seen: true,
                    ..Default::default()
                },
            )
            .unwrap();

        let after_all = cache
            .list_folders("acct1")
            .unwrap()
            .into_iter()
            .find(|f| f.id == all_mail.id)
            .unwrap();
        assert_eq!(after_all.unread_count, 0);

        let (all_env, _, _) = cache.get_message("all-1").unwrap().unwrap();
        assert!(all_env.flags.seen);

        // Deleting from Inbox with Gmail sibling cleanup removes both Inbox and All Mail copies.
        cache
            .delete_message_and_siblings("inbox-1", true, Some("acct1:[Gmail]/Trash"))
            .unwrap();
        assert!(cache.get_message("inbox-1").unwrap().is_none());
        assert!(cache.get_message("all-1").unwrap().is_none());
        let after_del_all = cache
            .list_folders("acct1")
            .unwrap()
            .into_iter()
            .find(|f| f.id == all_mail.id)
            .unwrap();
        assert_eq!(after_del_all.total_count, 0);

        // Clearing a folder removes all messages in it and resets counts to 0.
        let trash = Folder {
            id: "acct1:[Gmail]/Trash".into(),
            account_id: "acct1".into(),
            name: "Trash".into(),
            remote_path: "[Gmail]/Trash".into(),
            full_path: "Trash".into(),
            parent_path: None,
            depth: 0,
            selectable: true,
            has_children: false,
            role: FolderRole::Trash,
            unread_count: 0,
            total_count: 0,
            uid_validity: None,
            has_new_messages: false,
        };
        cache.upsert_folder(&trash).unwrap();
        let mut t1 = sample_envelope("trash-1", "Trash Msg 1", 0);
        t1.folder_id = trash.id.clone();
        let mut t2 = sample_envelope("trash-2", "Trash Msg 2", 1);
        t2.folder_id = trash.id.clone();
        cache.upsert_message(&t1, None, &[], true, 1024).unwrap();
        cache.upsert_message(&t2, None, &[], true, 1024).unwrap();
        assert_eq!(cache.clear_folder_messages(&trash.id).unwrap(), 2);
        let trash_after = cache
            .list_folders("acct1")
            .unwrap()
            .into_iter()
            .find(|f| f.id == trash.id)
            .unwrap();
        assert_eq!(trash_after.total_count, 0);
        assert_eq!(trash_after.unread_count, 0);
    }

    #[test]
    fn cache_disk_space_warns_below_ten_percent_free() {
        let gib = 1024u64 * 1024 * 1024;
        let path = Path::new("/tmp/tenebraemail-test-cache");

        // 100 GiB total, 25 GiB free, 0.5 GiB currently used:
        // Choosing 10 GiB leaves ~15.5 GiB (15.5%) >= 10% -> no warning.
        let safe = evaluate_disk_space_math(path, Some((100 * gib, 25 * gib)), gib / 2, 10 * 1024);
        assert!(safe.disk_info_available);
        assert!(!safe.low_space_warning);
        assert!(safe.warning_message.is_none());

        // Choosing 20 GiB leaves ~5.5 GiB (5.5%) < 10% -> warning.
        let low = evaluate_disk_space_math(path, Some((100 * gib, 25 * gib)), gib / 2, 20 * 1024);
        assert!(low.low_space_warning);
        assert!(low.projected_free_percent < 10.0);
        assert!(low.warning_message.as_deref().unwrap().contains("below the recommended 10%"));

        // Choosing 40 GiB exceeds 25 GiB available -> warning about exhausting space.
        let overflow = evaluate_disk_space_math(path, Some((100 * gib, 25 * gib)), 0, 40 * 1024);
        assert!(overflow.low_space_warning);
        assert_eq!(overflow.projected_free_bytes, 0);
        assert!(overflow.warning_message.as_deref().unwrap().contains("exceeds"));

        // Verify live OS query works on a real temp directory.
        let tmp = tempfile::tempdir().unwrap();
        let live = evaluate_cache_disk_space(tmp.path(), 512);
        assert!(live.disk_info_available);
        assert!(live.total_bytes > 0);
    }

    #[test]
    fn batch_delete_and_flags_preserve_server_counts_on_partially_cached_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let cipher = VaultCipher::generate_random();
        let cache = EncryptedCache::open(tmp.path(), cipher, 64).unwrap();
        cache.ensure_default_folders("acct1").unwrap();

        // Cache 3 unread + 1 read message locally, then set authoritative server counts
        // simulating a large mailbox where only a window of messages is cached locally.
        for i in 0..4 {
            let mut env = sample_envelope(&format!("msg-{i}"), &format!("Msg {i}"), i * 10);
            env.flags.seen = i == 3;
            cache.upsert_message(&env, None, &[], true, 1024).unwrap();
        }
        cache.set_folder_counts("acct1:INBOX", 500, 120).unwrap();

        // Zero-decryption batch metadata lookup returns all requested items accurately.
        let meta = cache
            .get_messages_meta_batch(&["msg-0".into(), "msg-1".into(), "msg-3".into()])
            .unwrap();
        assert_eq!(meta.len(), 3);
        assert!(!meta[0].4.seen);
        assert!(meta[2].4.seen);

        // Batch delete 2 unread + 1 read message -> total drops by 3 (497), unread drops by 2 (118).
        cache
            .delete_messages_and_siblings(
                &["msg-0".into(), "msg-1".into(), "msg-3".into()],
                false,
                None,
            )
            .unwrap();
        let after_del = cache
            .list_folders("acct1")
            .unwrap()
            .into_iter()
            .find(|f| f.id == "acct1:INBOX")
            .unwrap();
        assert_eq!(after_del.total_count, 497);
        assert_eq!(after_del.unread_count, 118);

        // Marking the remaining cached unread message read decrements unread by 1 (117).
        cache
            .update_flags_batch(&["msg-2".into()], |mut f| {
                f.seen = true;
                f
            })
            .unwrap();
        let after_read = cache
            .list_folders("acct1")
            .unwrap()
            .into_iter()
            .find(|f| f.id == "acct1:INBOX")
            .unwrap();
        assert_eq!(after_read.total_count, 497);
        assert_eq!(after_read.unread_count, 117);
    }

    #[test]
    fn wal_reader_reads_concurrently_while_writer_holds_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let cipher = VaultCipher::generate_random();
        let cache = EncryptedCache::open(tmp.path(), cipher, 64).unwrap();
        cache.ensure_default_folders("acct1").unwrap();

        let batch: Vec<crate::mime::ParsedEmail> = (0..10)
            .map(|i| crate::mime::ParsedEmail {
                envelope: sample_envelope(&format!("b-{i}"), &format!("Batch {i}"), i * 5),
                body: CachedBodyPayload {
                    text_body: Some(format!("Body text {i}")),
                    raw_html_body: None,
                },
                attachments: Vec::new(),
            })
            .collect();
        assert_eq!(
            cache.upsert_messages_batch(&batch, true, 1024 * 1024).unwrap(),
            10
        );

        // Hold the exclusive writer mutex (simulating an in-progress background sync write)
        // and verify UI read operations still succeed without deadlocking or blocking!
        let _writer_guard = cache.conn.lock().unwrap();
        let folders = cache.list_folders("acct1").unwrap();
        assert!(!folders.is_empty());
        let msgs = cache.list_messages("acct1", "acct1:INBOX", 50, 0).unwrap();
        assert_eq!(msgs.len(), 10);
        let detail = cache.get_message("b-0").unwrap();
        assert!(detail.is_some());
        drop(_writer_guard);

        // Verify lowest_numeric_uid and count_folder_messages for scroll pagination.
        assert_eq!(cache.count_folder_messages("acct1", "acct1:INBOX").unwrap(), 10);
        let mut uid_env1 = sample_envelope("u-500", "Older", -100);
        uid_env1.remote_uid = "500".into();
        let mut uid_env2 = sample_envelope("u-120", "Oldest", -200);
        uid_env2.remote_uid = "120".into();
        cache.upsert_message(&uid_env1, None, &[], false, 1024).unwrap();
        cache.upsert_message(&uid_env2, None, &[], false, 1024).unwrap();
        assert_eq!(cache.lowest_numeric_uid("acct1", "acct1:INBOX").unwrap(), Some(120));
        assert_eq!(cache.highest_numeric_uid("acct1", "acct1:INBOX").unwrap(), 500);
        assert_eq!(cache.count_folder_messages("acct1", "acct1:INBOX").unwrap(), 12);
    }

    #[test]
    fn notifications_fire_once_exclude_spam_trash_and_deduplicate_gmail() {
        let tmp = tempfile::tempdir().unwrap();
        let cipher = VaultCipher::generate_random();
        let cache = EncryptedCache::open(tmp.path(), cipher, 64).unwrap();
        cache.ensure_default_folders("acct1").unwrap();

        let mk_parsed = |id: &str, folder_id: &str, msg_id_hdr: Option<&str>, seen: bool, subj: &str| {
            let mut env = sample_envelope(id, subj, 0);
            env.folder_id = folder_id.into();
            env.message_id_header = msg_id_hdr.map(str::to_string);
            env.flags.seen = seen;
            crate::mime::ParsedEmail {
                envelope: env,
                body: CachedBodyPayload {
                    text_body: Some(format!("Body for {subj}")),
                    raw_html_body: None,
                },
                attachments: Vec::new(),
            }
        };

        // 1. Initial baseline sync of historical unread mail should not spam desktop notifications.
        let initial = vec![mk_parsed(
            "init-1",
            "acct1:INBOX",
            Some("<init-1@example.com>"),
            false,
            "Old Welcome",
        )];
        let rep0 = cache
            .upsert_synced_messages("acct1", &initial, true, 1024 * 1024, true)
            .unwrap();
        assert_eq!(rep0.newly_cached_count, 1);
        assert_eq!(rep0.new_notifiable_count, 0);
        assert!(rep0.folders_with_new_mail.is_empty());

        // 2. Subsequent sync brings:
        //    - same old message (JMAP-style re-fetch)
        //    - 1 new unread email in Inbox + duplicate copy in Archive (Gmail All Mail)
        //    - 1 new unread email in Junk (Spam)
        //    - 1 new unread email in Trash
        //    - 1 new ALREADY-READ email in Inbox
        //    Only the 1 new unread Inbox email should notify, and only Inbox gets highlighted!
        let sync1 = vec![
            mk_parsed("init-1", "acct1:INBOX", Some("<init-1@example.com>"), false, "Old Welcome"),
            mk_parsed("arch-dup", "acct1:Archive", Some("<fresh-1@example.com>"), false, "Fresh Invoice"),
            mk_parsed("inbox-new", "acct1:INBOX", Some("<fresh-1@example.com>"), false, "Fresh Invoice"),
            mk_parsed("spam-new", "acct1:Junk", Some("<spam-1@example.com>"), false, "Buy Now!"),
            mk_parsed("trash-new", "acct1:Trash", Some("<trash-1@example.com>"), false, "Deleted Promo"),
            mk_parsed("read-new", "acct1:INBOX", Some("<read-1@example.com>"), true, "Read on Phone"),
        ];
        let rep1 = cache
            .upsert_synced_messages("acct1", &sync1, true, 1024 * 1024, true)
            .unwrap();
        assert_eq!(rep1.newly_cached_count, 5);
        assert_eq!(rep1.new_notifiable_count, 1);
        assert_eq!(rep1.folders_with_new_mail, vec!["acct1:INBOX".to_string()]);
        assert_eq!(rep1.latest_notifiable_subject.as_deref(), Some("Fresh Invoice"));

        // 3. Re-syncing the exact same batch emits ZERO notifications!
        let rep2 = cache
            .upsert_synced_messages("acct1", &sync1, true, 1024 * 1024, true)
            .unwrap();
        assert_eq!(rep2.newly_cached_count, 0);
        assert_eq!(rep2.new_notifiable_count, 0);
        assert!(rep2.folders_with_new_mail.is_empty());

        // 4. Clearing the mail cache and re-syncing still remembers previously notified messages!
        cache.clear_mail_cache().unwrap();
        let rep3 = cache
            .upsert_synced_messages("acct1", &sync1, true, 1024 * 1024, true)
            .unwrap();
        assert_eq!(rep3.newly_cached_count, 6);
        assert_eq!(rep3.new_notifiable_count, 0);
        assert!(rep3.folders_with_new_mail.is_empty());

        // 5. A genuinely brand-new unread message arrives later -> notifies once!
        let sync2 = vec![mk_parsed(
            "inbox-new-2",
            "acct1:INBOX",
            Some("<fresh-2@example.com>"),
            false,
            "Second New Email",
        )];
        let rep4 = cache
            .upsert_synced_messages("acct1", &sync2, true, 1024 * 1024, true)
            .unwrap();
        assert_eq!(rep4.newly_cached_count, 1);
        assert_eq!(rep4.new_notifiable_count, 1);
        assert_eq!(rep4.folders_with_new_mail, vec!["acct1:INBOX".to_string()]);
    }
}
