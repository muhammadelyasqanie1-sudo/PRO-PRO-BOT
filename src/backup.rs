//! Consistent SQLite snapshots with retention, so a bad deploy, a corrupted
//! WAL or a wiped volume does not take every user, number and OTP with it.
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::Utc;

use crate::db::Db;

pub const DEFAULT_INTERVAL_HOURS: i64 = 24;
pub const DEFAULT_KEEP: i64 = 7;
const FILE_PREFIX: &str = "bot-";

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

/// Restrict a path so only the process user can read it. Best effort: a
/// failure here must not stop backups from running.
#[cfg(unix)]
fn restrict(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(mode);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(not(unix))]
fn restrict(_path: &Path, _mode: u32) {}

/// Snapshot the live database into `dir` and return the new file. `VACUUM
/// INTO` writes a self-contained copy, including rows still only in the WAL.
pub fn create(dir: &Path, db: &Db) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    restrict(dir, 0o700);
    let path = dir.join(format!(
        "{FILE_PREFIX}{}.db",
        Utc::now().format("%Y%m%d-%H%M%S")
    ));
    if path.exists() {
        return Err(format!("{} already exists", path.display()));
    }
    db.backup_to(&path)?;
    restrict(&path, 0o600);
    Ok(path)
}

/// Snapshot files in `dir`, oldest first.
pub fn snapshots(dir: &Path) -> Vec<(PathBuf, SystemTime)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(PathBuf, SystemTime)> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(FILE_PREFIX))
        .filter(|entry| {
            entry
                .path()
                .extension()
                .map(|ext| ext == "db")
                .unwrap_or(false)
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

/// True when the newest snapshot is missing or older than `interval`.
pub fn is_due(dir: &Path, interval: Duration) -> bool {
    match snapshots(dir).last() {
        None => true,
        Some((_, modified)) => SystemTime::now()
            .duration_since(*modified)
            .map(|age| age >= interval)
            .unwrap_or(true),
    }
}

/// Delete all but the newest `keep` snapshots and report how many went.
pub fn rotate(dir: &Path, keep: usize) -> usize {
    let files = snapshots(dir);
    let keep = keep.max(1);
    if files.len() <= keep {
        return 0;
    }
    let mut removed = 0;
    for (path, _) in &files[..files.len() - keep] {
        if std::fs::remove_file(path).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshots_are_private_to_the_process_user() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Db::open(&dir.path().join("live.db")).expect("open db");
        let snapshots_dir = dir.path().join("backups");
        let path = create(&snapshots_dir, &db).expect("snapshot");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = std::fs::metadata(&snapshots_dir)
                .expect("dir metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700, "backup dir has mode {dir_mode:o}");
            let file_mode = std::fs::metadata(&path)
                .expect("file metadata")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(file_mode, 0o600, "backup file has mode {file_mode:o}");
        }
        // The snapshot must still be a usable database copy.
        assert!(path.exists());
        assert!(snapshots(&snapshots_dir).len() == 1);
    }
}
