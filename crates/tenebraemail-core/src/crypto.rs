use crate::config::{write_private_file, APP_NAME};
use crate::error::{MailError, Result};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use zeroize::Zeroizing;

pub const CIPHER_NAME: &str = "XChaCha20-Poly1305 (256-bit)";
const KEY_LEN: usize = 32;
const NONCE_LEN: usize = 24;
const SALT_LEN: usize = 16;
const MAGIC_VER: u8 = 1;
const KEYRING_DEK_ACCOUNT: &str = "local-cache-master-dek-v1";

/// Authenticated encryption engine using XChaCha20-Poly1305 with per-record random nonces
/// and Associated Authenticated Data (AAD) binding.
#[derive(Clone)]
pub struct VaultCipher {
    key: Zeroizing<[u8; KEY_LEN]>,
    cipher: XChaCha20Poly1305,
}

impl VaultCipher {
    pub fn from_raw_key(raw: [u8; KEY_LEN]) -> Self {
        let key = Zeroizing::new(raw);
        let cipher = XChaCha20Poly1305::new(key.as_ref().into());
        Self { key, cipher }
    }

    pub fn generate_random() -> Self {
        let mut raw = [0u8; KEY_LEN];
        OsRng.fill_bytes(&mut raw);
        Self::from_raw_key(raw)
    }

    pub fn raw_key(&self) -> &[u8; KEY_LEN] {
        &self.key
    }

    /// Encrypts `plaintext` bound to `aad`.
    /// Output format: `[version: 1B][nonce: 24B][ciphertext + 16B Poly1305 tag]`
    pub fn encrypt(&self, plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = XNonce::from_slice(&nonce_bytes);

        let ciphertext = self
            .cipher
            .encrypt(nonce, Payload { msg: plaintext, aad })
            .map_err(|_| MailError::Crypto("AEAD encryption failed".to_string()))?;

        let mut out = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        out.push(MAGIC_VER);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Decrypts a blob produced by [`Self::encrypt`], verifying the Poly1305 tag and `aad`.
    pub fn decrypt(&self, blob: &[u8], aad: &[u8]) -> Result<Vec<u8>> {
        if blob.len() < 1 + NONCE_LEN + 16 {
            return Err(MailError::Crypto("Encrypted payload truncated".to_string()));
        }
        if blob[0] != MAGIC_VER {
            return Err(MailError::Crypto(format!(
                "Unsupported cipher envelope version: {}",
                blob[0]
            )));
        }
        let nonce = XNonce::from_slice(&blob[1..1 + NONCE_LEN]);
        let ciphertext = &blob[1 + NONCE_LEN..];
        self.cipher
            .decrypt(nonce, Payload { msg: ciphertext, aad })
            .map_err(|_| {
                MailError::Crypto("AEAD authentication failed (wrong key or tampered data)".into())
            })
    }

    /// Encrypts a UTF-8 string.
    pub fn encrypt_str(&self, plaintext: &str, aad: &[u8]) -> Result<Vec<u8>> {
        self.encrypt(plaintext.as_bytes(), aad)
    }

    /// Decrypts a UTF-8 string.
    pub fn decrypt_str(&self, blob: &[u8], aad: &[u8]) -> Result<String> {
        let bytes = self.decrypt(blob, aad)?;
        String::from_utf8(bytes)
            .map_err(|e| MailError::Crypto(format!("Decrypted text is not valid UTF-8: {e}")))
    }

    /// Keyed domain-separated SHA-256 hash used for deterministic lookup indexes
    /// (e.g. `message_id_hash`, `email_hash`) without leaking plaintext values.
    pub fn blind_index(&self, domain: &str, value: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.key.as_ref());
        hasher.update(b"|");
        hasher.update(domain.as_bytes());
        hasher.update(b"|");
        hasher.update(value.trim().to_ascii_lowercase().as_bytes());
        hex::encode(hasher.finalize())
    }
}

/// Derives a 256-bit key-encryption-key (KEK) from a user master password using Argon2id.
pub fn derive_kek_from_password(password: &str, salt: &[u8; SALT_LEN]) -> Result<VaultCipher> {
    // OWASP-aligned interactive desktop parameters: 64 MiB memory, 3 iterations, 1 lane.
    let params = Params::new(64 * 1024, 3, 1, Some(KEY_LEN))
        .map_err(|e| MailError::Crypto(format!("Argon2 params error: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut derived = [0u8; KEY_LEN];
    argon2
        .hash_password_into(password.as_bytes(), salt, &mut derived)
        .map_err(|e| MailError::Crypto(format!("Argon2id KDF failed: {e}")))?;
    Ok(VaultCipher::from_raw_key(derived))
}

/// On-disk vault metadata file (`vault.bin`) used for:
/// 1) Master-password wrapping of the Data Encryption Key (DEK)
/// 2) Encrypted local credential store fallback when OS keyring is unavailable
#[derive(Debug, Clone, Serialize, Deserialize)]
struct VaultFile {
    version: u8,
    /// When true, `wrapped_dek_b64` is encrypted with Argon2id(master_password, salt).
    master_password_wrapped: bool,
    salt_b64: String,
    /// DEK encrypted with KEK (when master_password_wrapped == true) or with a local
    /// machine/fallback key when OS keyring is unavailable.
    wrapped_dek_b64: Option<String>,
    /// Optional fallback encrypted account credentials map (encrypted with the DEK).
    encrypted_secrets_b64: Option<String>,
}

/// Which backend is protecting the master DEK and account credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyringBackend {
    OsKeyring(String),
    MasterPasswordVault,
    LocalRestrictedFile,
}

impl KeyringBackend {
    pub fn display_name(&self) -> String {
        match self {
            Self::OsKeyring(name) => name.clone(),
            Self::MasterPasswordVault => "Argon2id Master Password Vault".to_string(),
            Self::LocalRestrictedFile => "Local Restricted Key Vault (0600)".to_string(),
        }
    }
}

/// Manages the local cache encryption key (DEK) and account secrets securely across
/// Linux (KWallet / Secret Service), Windows (Credential Manager), and headless/test setups.
pub struct SecretManager {
    vault_path: PathBuf,
    service_name: String,
    backend: KeyringBackend,
    cipher: Option<VaultCipher>,
    use_os_keyring: bool,
    vault_lock: Mutex<()>,
}

impl SecretManager {
    /// Initialize the secret manager.
    /// If `allow_os_keyring` is true, attempts OS keyring (KWallet/Secret Service on Linux,
    /// Windows Credential Manager on Windows) first before falling back to local vault.
    pub fn init(vault_path: PathBuf, allow_os_keyring: bool) -> Result<Self> {
        let service_name = APP_NAME.to_string();

        // Check if an existing vault requires a master password to unlock.
        if vault_path.exists() {
            if let Ok(vf) = read_vault_file(&vault_path) {
                if vf.master_password_wrapped {
                    return Ok(Self {
                        vault_path,
                        service_name,
                        backend: KeyringBackend::MasterPasswordVault,
                        cipher: None, // Locked until unlock_with_master_password()
                        use_os_keyring: allow_os_keyring,
                        vault_lock: Mutex::new(()),
                    });
                }
            }
        }

        // Try OS keyring for the DEK first.
        if allow_os_keyring {
            // Retry up to 3 times to guard against transient D-Bus / DH session glitches
            // on KDE ksecretd / Secret Service. NEVER overwrite the keyring on Err(_)!
            let mut get_result = try_keyring_get_dek(&service_name);
            for _ in 0..2 {
                if get_result.is_ok() {
                    break;
                }
                get_result = try_keyring_get_dek(&service_name);
            }

            match get_result {
                Ok(Some(dek)) => {
                    return Ok(Self {
                        vault_path,
                        service_name,
                        backend: KeyringBackend::OsKeyring(os_keyring_label()),
                        cipher: Some(VaultCipher::from_raw_key(dek)),
                        use_os_keyring: true,
                        vault_lock: Mutex::new(()),
                    });
                }
                Ok(None) => {
                    // Explicitly NoEntry: reuse an existing local DEK if one exists, otherwise
                    // generate a fresh DEK, store it in OS keyring, and verify read-back.
                    let candidate = load_existing_local_dek(&vault_path)
                        .unwrap_or_else(VaultCipher::generate_random);
                    if try_keyring_set_dek(&service_name, candidate.raw_key()).is_ok()
                        && matches!(try_keyring_get_dek(&service_name), Ok(Some(rb)) if rb == *candidate.raw_key())
                    {
                        return Ok(Self {
                            vault_path,
                            service_name,
                            backend: KeyringBackend::OsKeyring(os_keyring_label()),
                            cipher: Some(candidate),
                            use_os_keyring: true,
                            vault_lock: Mutex::new(()),
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        "OS keyring lookup failed ({e}); falling back to restricted local vault without overwriting keyring"
                    );
                }
            }
        }

        // Fallback: restricted-permission local vault file (`0600` on Unix).
        let cipher = load_or_create_local_dek(&vault_path)?;
        Ok(Self {
            vault_path,
            service_name,
            backend: KeyringBackend::LocalRestrictedFile,
            cipher: Some(cipher),
            use_os_keyring: false,
            vault_lock: Mutex::new(()),
        })
    }

    pub fn is_locked(&self) -> bool {
        self.cipher.is_none()
    }

    pub fn backend(&self) -> &KeyringBackend {
        &self.backend
    }

    pub fn cipher(&self) -> Result<&VaultCipher> {
        self.cipher.as_ref().ok_or(MailError::VaultLocked)
    }

    /// Unlocks a master-password-protected vault using Argon2id.
    pub fn unlock_with_master_password(&mut self, password: &str) -> Result<()> {
        let vf = read_vault_file(&self.vault_path)?;
        if !vf.master_password_wrapped {
            return Ok(());
        }
        let salt_vec = B64
            .decode(&vf.salt_b64)
            .map_err(|e| MailError::Crypto(format!("Invalid vault salt: {e}")))?;
        let salt: [u8; SALT_LEN] = salt_vec
            .try_into()
            .map_err(|_| MailError::Crypto("Invalid vault salt length".into()))?;
        let wrapped_b64 = vf
            .wrapped_dek_b64
            .ok_or_else(|| MailError::Crypto("Vault missing wrapped DEK".into()))?;
        let wrapped = B64
            .decode(wrapped_b64)
            .map_err(|e| MailError::Crypto(format!("Invalid wrapped DEK: {e}")))?;

        let kek = derive_kek_from_password(password, &salt)?;
        let dek_vec = kek
            .decrypt(&wrapped, b"tenebraemail:dek:v1")
            .map_err(|_| MailError::InvalidMasterPassword)?;
        let dek: [u8; KEY_LEN] = dek_vec
            .try_into()
            .map_err(|_| MailError::Crypto("Invalid unwrapped DEK length".into()))?;
        self.cipher = Some(VaultCipher::from_raw_key(dek));
        Ok(())
    }

    /// Protects the existing DEK with an Argon2id-derived master password KEK.
    pub fn enable_master_password(&mut self, new_password: &str) -> Result<()> {
        if new_password.len() < 8 {
            return Err(MailError::Validation(
                "Master password must be at least 8 characters long".to_string(),
            ));
        }
        let dek = *self.cipher()?.raw_key();
        let mut salt = [0u8; SALT_LEN];
        OsRng.fill_bytes(&mut salt);
        let kek = derive_kek_from_password(new_password, &salt)?;
        let wrapped = kek.encrypt(&dek, b"tenebraemail:dek:v1")?;

        let existing_secrets = read_vault_file(&self.vault_path)
            .ok()
            .and_then(|v| v.encrypted_secrets_b64);

        let vf = VaultFile {
            version: MAGIC_VER,
            master_password_wrapped: true,
            salt_b64: B64.encode(salt),
            wrapped_dek_b64: Some(B64.encode(wrapped)),
            encrypted_secrets_b64: existing_secrets,
        };
        write_vault_file(&self.vault_path, &vf)?;

        // Remove raw DEK from OS keyring so master password is truly enforced.
        if self.use_os_keyring {
            let _ = try_keyring_delete_dek(&self.service_name);
        }
        self.backend = KeyringBackend::MasterPasswordVault;
        Ok(())
    }

    /// Stores an account secret (password or OAuth2 token) securely.
    pub fn set_account_secret(&self, account_id: &str, secret: &str) -> Result<()> {
        let key_name = format!("account:{account_id}");
        if self.use_os_keyring && self.backend != KeyringBackend::MasterPasswordVault {
            if let Ok(entry) = keyring::Entry::new(&self.service_name, &key_name) {
                if entry.set_password(secret).is_ok() {
                    return Ok(());
                }
            }
        }
        // Fallback: store encrypted inside `vault.bin` using the DEK (serialized).
        let _guard = self.vault_lock.lock().unwrap_or_else(|e| e.into_inner());
        let cipher = self.cipher()?;
        let mut map = self.load_fallback_secrets(cipher)?;
        map.insert(key_name, secret.to_string());
        self.save_fallback_secrets(cipher, &map)
    }

    /// Retrieves an account secret securely.
    pub fn get_account_secret(&self, account_id: &str) -> Result<Option<Zeroizing<String>>> {
        let key_name = format!("account:{account_id}");
        if self.use_os_keyring && self.backend != KeyringBackend::MasterPasswordVault {
            if let Ok(entry) = keyring::Entry::new(&self.service_name, &key_name) {
                if let Ok(pw) = entry.get_password() {
                    return Ok(Some(Zeroizing::new(pw)));
                }
            }
        }
        let _guard = self.vault_lock.lock().unwrap_or_else(|e| e.into_inner());
        let cipher = self.cipher()?;
        let map = self.load_fallback_secrets(cipher)?;
        Ok(map.get(&key_name).map(|s| Zeroizing::new(s.clone())))
    }

    /// Deletes an account secret from both OS keyring and fallback vault.
    pub fn delete_account_secret(&self, account_id: &str) -> Result<()> {
        let key_name = format!("account:{account_id}");
        if self.use_os_keyring {
            if let Ok(entry) = keyring::Entry::new(&self.service_name, &key_name) {
                let _ = entry.delete_credential();
            }
        }
        let _guard = self.vault_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(cipher) = self.cipher() {
            let mut map = self.load_fallback_secrets(cipher)?;
            if map.remove(&key_name).is_some() {
                self.save_fallback_secrets(cipher, &map)?;
            }
        }
        Ok(())
    }

    fn load_fallback_secrets(&self, cipher: &VaultCipher) -> Result<HashMap<String, String>> {
        if !self.vault_path.exists() {
            return Ok(HashMap::new());
        }
        let vf = read_vault_file(&self.vault_path)?;
        let Some(enc_b64) = vf.encrypted_secrets_b64 else {
            return Ok(HashMap::new());
        };
        let blob = B64
            .decode(enc_b64)
            .map_err(|e| MailError::Crypto(format!("Corrupted secret store: {e}")))?;
        let plain = cipher.decrypt(&blob, b"tenebraemail:secrets:v1")?;
        let map: HashMap<String, String> = serde_json::from_slice(&plain)?;
        Ok(map)
    }

    fn save_fallback_secrets(
        &self,
        cipher: &VaultCipher,
        map: &HashMap<String, String>,
    ) -> Result<()> {
        let plain = Zeroizing::new(serde_json::to_vec(map)?);
        let enc = cipher.encrypt(&plain, b"tenebraemail:secrets:v1")?;

        let mut vf = read_vault_file(&self.vault_path).unwrap_or_else(|_| VaultFile {
            version: MAGIC_VER,
            master_password_wrapped: false,
            salt_b64: B64.encode([0u8; SALT_LEN]),
            wrapped_dek_b64: None,
            encrypted_secrets_b64: None,
        });
        vf.encrypted_secrets_b64 = Some(B64.encode(enc));
        write_vault_file(&self.vault_path, &vf)
    }
}

fn os_keyring_label() -> String {
    #[cfg(target_os = "linux")]
    {
        "OS Keyring (KDE KWallet / Secret Service)".to_string()
    }
    #[cfg(target_os = "windows")]
    {
        "Windows Credential Manager".to_string()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        "System Keyring".to_string()
    }
}

fn try_keyring_get_dek(service: &str) -> Result<Option<[u8; KEY_LEN]>> {
    let entry = keyring::Entry::new(service, KEYRING_DEK_ACCOUNT)
        .map_err(|e| MailError::Keyring(e.to_string()))?;
    match entry.get_password() {
        Ok(encoded) => {
            let bytes = B64
                .decode(encoded.trim())
                .map_err(|e| MailError::Keyring(format!("Invalid DEK in keyring: {e}")))?;
            let arr: [u8; KEY_LEN] = bytes
                .try_into()
                .map_err(|_| MailError::Keyring("Unexpected DEK length in keyring".into()))?;
            Ok(Some(arr))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(MailError::Keyring(e.to_string())),
    }
}

fn try_keyring_set_dek(service: &str, dek: &[u8; KEY_LEN]) -> Result<()> {
    let entry = keyring::Entry::new(service, KEYRING_DEK_ACCOUNT)
        .map_err(|e| MailError::Keyring(e.to_string()))?;
    entry
        .set_password(&B64.encode(dek))
        .map_err(|e| MailError::Keyring(e.to_string()))
}

fn try_keyring_delete_dek(service: &str) -> Result<()> {
    let entry = keyring::Entry::new(service, KEYRING_DEK_ACCOUNT)
        .map_err(|e| MailError::Keyring(e.to_string()))?;
    entry
        .delete_credential()
        .map_err(|e| MailError::Keyring(e.to_string()))
}

fn load_existing_local_dek(vault_path: &Path) -> Option<VaultCipher> {
    if !vault_path.exists() {
        return None;
    }
    let vf = read_vault_file(vault_path).ok()?;
    if vf.master_password_wrapped {
        return None;
    }
    let b64 = vf.wrapped_dek_b64?;
    let bytes = B64.decode(b64).ok()?;
    let arr: [u8; KEY_LEN] = bytes.try_into().ok()?;
    Some(VaultCipher::from_raw_key(arr))
}

fn load_or_create_local_dek(vault_path: &Path) -> Result<VaultCipher> {
    if let Some(existing) = load_existing_local_dek(vault_path) {
        return Ok(existing);
    }

    let cipher = VaultCipher::generate_random();
    let mut salt = [0u8; SALT_LEN];
    OsRng.fill_bytes(&mut salt);
    let vf = VaultFile {
        version: MAGIC_VER,
        master_password_wrapped: false,
        salt_b64: B64.encode(salt),
        wrapped_dek_b64: Some(B64.encode(cipher.raw_key())),
        encrypted_secrets_b64: None,
    };
    write_vault_file(vault_path, &vf)?;
    Ok(cipher)
}

fn read_vault_file(path: &Path) -> Result<VaultFile> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes)
        .map_err(|e| MailError::Crypto(format!("Failed to parse vault file: {e}")))
}

fn write_vault_file(path: &Path, vf: &VaultFile) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(vf)?;
    write_private_file(path, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aead_roundtrip_and_aad_tamper_detection() {
        let cipher = VaultCipher::generate_random();
        let aad = b"v1:acct1:msg:42";
        let ct = cipher.encrypt_str("Confidential email body", aad).unwrap();
        assert_ne!(ct, b"Confidential email body");
        let pt = cipher.decrypt_str(&ct, aad).unwrap();
        assert_eq!(pt, "Confidential email body");

        // Wrong AAD must fail authentication.
        assert!(cipher.decrypt_str(&ct, b"v1:acct1:msg:43").is_err());

        // Flipped bit must fail authentication.
        let mut tampered = ct.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(cipher.decrypt_str(&tampered, aad).is_err());
    }

    #[test]
    fn master_password_locking_and_unlocking() {
        let tmp = tempfile::tempdir().unwrap();
        let vault_path = tmp.path().join("vault.bin");
        let mut mgr = SecretManager::init(vault_path.clone(), false).unwrap();
        mgr.set_account_secret("acct1", "super-secret-pass").unwrap();
        let original_key = *mgr.cipher().unwrap().raw_key();

        mgr.enable_master_password("CorrectHorseBatteryStaple!")
            .unwrap();

        // Reloading must start locked.
        let mut mgr2 = SecretManager::init(vault_path, false).unwrap();
        assert!(mgr2.is_locked());
        assert!(mgr2.unlock_with_master_password("wrong-password").is_err());

        mgr2.unlock_with_master_password("CorrectHorseBatteryStaple!")
            .unwrap();
        assert!(!mgr2.is_locked());
        assert_eq!(*mgr2.cipher().unwrap().raw_key(), original_key);
        let pw = mgr2.get_account_secret("acct1").unwrap().unwrap();
        assert_eq!(&*pw, "super-secret-pass");
    }
}
