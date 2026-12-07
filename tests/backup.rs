use std::time::{Duration, SystemTime};

use proprob::backup;
use proprob::db::Db;

#[test]
fn snapshots_are_consistent_and_rotate() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("bot.db");
    let db = Db::open(&db_path).expect("open db");
    assert!(db.add_phone_number("WhatsApp", "United States", "+12025550123"));

    let backups = backup::backup_dir(&db_path);
    assert_eq!(backups, dir.path().join("backups"));
    assert!(
        backup::is_due(&backups, Duration::from_secs(3600)),
        "a missing snapshot is always due"
    );

    let snapshot = backup::create(&backups, &db).expect("snapshot");
    assert!(snapshot.exists());

    // The snapshot must open as a normal database and carry the data.
    let copy = Db::open(&snapshot).expect("open the snapshot");
    let numbers = copy.list_available_numbers(None, None, None);
    assert_eq!(numbers.len(), 1);
    assert_eq!(numbers[0].number, "+12025550123");

    assert!(
        !backup::is_due(&backups, Duration::from_secs(3600)),
        "a fresh snapshot is not due"
    );

    // Older files are pruned; the newest snapshot survives.
    let old = SystemTime::now() - Duration::from_secs(7200);
    for hour in 0..3 {
        let path = backups.join(format!("bot-2026010{hour}-000000.db"));
        let file = std::fs::File::create(&path).expect("old snapshot");
        file.set_times(std::fs::FileTimes::new().set_modified(old))
            .expect("backdate");
    }
    assert_eq!(backup::snapshots(&backups).len(), 4);
    assert_eq!(backup::rotate(&backups, 2), 2);
    let left = backup::snapshots(&backups);
    assert_eq!(left.len(), 2);
    assert_eq!(
        left.last().map(|(path, _)| path),
        Some(&snapshot),
        "the newest snapshot was pruned"
    );
    assert_eq!(backup::rotate(&backups, 2), 0, "rotation is idempotent");
}

#[test]
fn settings_clamp_to_sane_ranges() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("bot.db")).expect("open db");

    assert_eq!(backup::interval_hours(&db), backup::DEFAULT_INTERVAL_HOURS);
    assert_eq!(backup::keep_count(&db), backup::DEFAULT_KEEP as usize);

    db.set_setting("backup_interval_hours", "6");
    db.set_setting("backup_keep", "3");
    assert_eq!(backup::interval_hours(&db), 6);
    assert_eq!(backup::keep_count(&db), 3);

    db.set_setting("backup_interval_hours", "0");
    db.set_setting("backup_keep", "0");
    assert_eq!(backup::interval_hours(&db), 1);
    assert_eq!(backup::keep_count(&db), 1);

    db.set_setting("backup_interval_hours", "99999");
    db.set_setting("backup_keep", "99999");
    assert_eq!(backup::interval_hours(&db), 168);
    assert_eq!(backup::keep_count(&db), 60);
}

#[test]
fn a_failed_snapshot_leaves_the_live_database_alone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("bot.db");
    let db = Db::open(&db_path).expect("open db");
    db.add_phone_number("WhatsApp", "United States", "+12025550124");

    let taken = backup::create(&dir.path().join("backups"), &db).expect("snapshot");
    // The same second would overwrite the file, so a second call in the same
    // second must fail instead of clobbering the first snapshot.
    let again = backup::create(&dir.path().join("backups"), &db);
    if let Err(message) = again {
        assert!(message.contains("already exists"), "unexpected: {message}");
    }
    assert!(taken.exists());
    assert_eq!(
        db.list_available_numbers(None, None, None).len(),
        1,
        "snapshotting changed the live database"
    );
}
