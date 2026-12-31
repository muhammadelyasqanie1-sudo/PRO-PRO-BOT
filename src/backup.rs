//! Authenticated encrypted SQLite snapshots with retention.
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::Utc;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};

use crate::db::Db;

pub const DEFAULT_INTERVAL_HOURS: i64 = 24;
pub const DEFAULT_KEEP: i64 = 7;
const FILE_PREFIX: &str = "bot-";
const ENVELOPE_MAGIC: &[u8; 4] = b"PPB1";
const NONCE_LEN: usize = 12;

fn key_from_hex(key_hex: &str) -> Result<[u8; 32], String> {
    hex::decode(key_hex.trim())
        .map_err(|_| "BOT_TOKEN_ENCRYPTION_KEY must be 64 hexadecimal characters.".to_string())?
        .try_into()
        .map_err(|_| "BOT_TOKEN_ENCRYPTION_KEY must decode to exactly 32 bytes.".to_string())
}

fn encrypt_bytes(key_hex: &str, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let key_bytes = key_from_hex(key_hex)?;
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| "Invalid backup encryption key.".to_string())?;
    let key = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce_bytes)
        .map_err(|_| "Unable to generate backup nonce.".to_string())?;
    let mut ciphertext = plaintext.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::from(ENVELOPE_MAGIC.as_slice()),
        &mut ciphertext,
    )
    .map_err(|_| "Unable to encrypt database backup.".to_string())?;
    let mut envelope = Vec::with_capacity(ENVELOPE_MAGIC.len() + NONCE_LEN + ciphertext.len());
    envelope.extend_from_slice(ENVELOPE_MAGIC);
    envelope.extend_from_slice(&nonce_bytes);
    envelope.extend_from_slice(&ciphertext);
    Ok(envelope)
}

fn decrypt_bytes(key_hex: &str, envelope: &[u8]) -> Result<Vec<u8>, String> {
    if envelope.len() < ENVELOPE_MAGIC.len() + NONCE_LEN + 16
        || !envelope.starts_with(ENVELOPE_MAGIC)
    {
        return Err("Invalid encrypted backup format.".into());
    }
    let key_bytes = key_from_hex(key_hex)?;
    let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
        .map_err(|_| "Invalid backup encryption key.".to_string())?;
    let key = LessSafeKey::new(unbound);
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&envelope[ENVELOPE_MAGIC.len()..ENVELOPE_MAGIC.len() + NONCE_LEN]);
    let mut ciphertext = envelope[ENVELOPE_MAGIC.len() + NONCE_LEN..].to_vec();
    let plaintext = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(ENVELOPE_MAGIC.as_slice()),
            &mut ciphertext,
        )
        .map_err(|_| "Backup authentication failed; check BOT_TOKEN_ENCRYPTION_KEY.".to_string())?;
    Ok(plaintext.to_vec())
}

#[cfg(unix)]
fn secure_dir(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("cannot secure backup directory: {e}"))
}

#[cfg(not(unix))]
fn secure_dir(_path: &Path) -> Result<(), String> {
    Ok(())
}

fn write_private_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("cannot create encrypted backup: {e}"))?;
    file.write_all(bytes)
        .map_err(|e| format!("cannot write encrypted backup: {e}"))?;
    file.sync_all()
        .map_err(|e| format!("cannot sync encrypted backup: {e}"))
}

/// Backups live next to the database, on the same mounted volume.
pub fn backup_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups")
}

pub fn interval_hours(db: &Db) -> i64 {
    db.get_setting("backup_interval_hours", "")
        .trim()
        .parse()
        .unwrap_or(DEFAULT_INTERVAL_HOURS)
        .clamp(1, 168)
}

pub fn keep_count(db: &Db) -> usize {
    db.get_setting("backup_keep", "")
        .trim()
        .parse::<i64>()
        .unwrap_or(DEFAULT_KEEP)
        .clamp(1, 60) as usize
}

/// Create an authenticated AES-256-GCM encrypted snapshot. The transient
/// plaintext SQLite file is kept in a private directory and removed on return.
pub fn create(dir: &Path, db: &Db, key_hex: &str) -> Result<PathBuf, String> {
    let _ = key_from_hex(key_hex)?;
    fs::create_dir_all(dir).map_err(|e| format!("cannot create backup directory: {e}"))?;
    secure_dir(dir)?;
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let plain_path = dir.join(format!("{FILE_PREFIX}{stamp}.plain.tmp"));
    let encrypted_path = dir.join(format!("{FILE_PREFIX}{stamp}.db.enc"));
    if plain_path.exists() || encrypted_path.exists() {
        return Err("A backup with this timestamp already exists.".into());
    }
    db.backup_to(&plain_path)?;
    let result = (|| {
        let plaintext = fs::read(&plain_path)
            .map_err(|e| format!("cannot read temporary database snapshot: {e}"))?;
        let envelope = encrypt_bytes(key_hex, &plaintext)?;
        write_private_new(&encrypted_path, &envelope)?;
        Ok(encrypted_path.clone())
    })();
    let _ = fs::remove_file(&plain_path);
    if result.is_err() {
        let _ = fs::remove_file(&encrypted_path);
    }
    result
}

/// Decrypt and authenticate a backup into a new file. Existing destinations
/// are never overwritten; callers should verify the restored DB before use.
pub fn restore(encrypted_path: &Path, destination: &Path, key_hex: &str) -> Result<(), String> {
    let envelope = fs::read(encrypted_path)
        .map_err(|e| format!("cannot read encrypted backup: {e}"))?;
    let plaintext = decrypt_bytes(key_hex, &envelope)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create restore directory: {e}"))?;
    }
    write_private_new(destination, &plaintext)
}

/// Encrypted snapshots, oldest first.
pub fn snapshots(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(FILE_PREFIX) && name.ends_with(".db.enc")
        })
        .map(|entry| {
            let modified = entry
                .metadata()
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            (entry.path(), modified)
        })
        .collect();
    files.sort_by_key(|(_, modified)| *modified);
    files
}

pub fn is_due(dir: &Path, interval: Duration) -> bool {
    match snapshots(dir).last() {
        None => true,
        Some((_, modified)) => SystemTime::now()
            .duration_since(*modified)
            .map(|age| age >= interval)
            .unwrap_or(true),
    }
}

pub fn rotate(dir: &Path, keep: usize) -> usize {
    let files = snapshots(dir);
    let keep = keep.max(1);
    if files.len() <= keep {
        return 0;
    }
    let mut removed = 0;
    for (path, _) in &files[..files.len() - keep] {
        if fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[test]
    fn encrypted_backup_round_trip_and_authentication() {
        let original = b"SQLite database snapshot bytes";
        let encrypted = encrypt_bytes(KEY, original).unwrap();
        assert_ne!(encrypted, original);
        assert_eq!(decrypt_bytes(KEY, &encrypted).unwrap(), original);

        let wrong = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
        assert!(decrypt_bytes(wrong, &encrypted).is_err());
        let mut tampered = encrypted;
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(decrypt_bytes(KEY, &tampered).is_err());
    }

    #[test]
    fn restore_creates_new_file_and_never_overwrites() {
        let dir = tempdir().unwrap();
        let source = dir.path().join("backup.db.enc");
        let destination = dir.path().join("restored.db");
        fs::write(&source, encrypt_bytes(KEY, b"database").unwrap()).unwrap();
        restore(&source, &destination, KEY).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), b"database");
        assert!(restore(&source, &destination, KEY).is_err());
    }
}
