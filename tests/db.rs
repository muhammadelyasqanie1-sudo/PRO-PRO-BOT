use proprob::db::Db;

fn temp_db() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    (dir, db)
}

#[test]
fn users_referrals_ban_and_stats() {
    let (_dir, db) = temp_db();

    let (a, new, counted) = db.touch_user(1, "Ali", "ali", None);
    let a = a.expect("user");
    assert!(new && !counted && a.referrals == 0);

    let (b, new, counted) = db.touch_user(2, "Bob", "", Some(1));
    assert!(new && counted && b.expect("bob").referrer_id == Some(1));
    assert_eq!(db.get_user(1).unwrap().referrals, 1);

    let (_b, new, counted) = db.touch_user(2, "Bob", "", Some(1));
    assert!(!new && !counted);
    assert_eq!(db.get_user(1).unwrap().referrals, 1);

    let (_c, _, counted) = db.touch_user(3, "C", "c", Some(3));
    assert!(!counted);
    let (_d, _, counted) = db.touch_user(4, "D", "d", Some(999));
    assert!(!counted);

    db.set_lang(1, "dr");
    assert_eq!(db.get_user(1).unwrap().lang.as_deref(), Some("dr"));
    db.set_banned(2, true);
    db.set_active(3, false);
    assert_eq!(db.broadcast_targets(), vec![1, 4]);

    assert_eq!(db.find_user("@ALI").unwrap().id, 1);
    assert_eq!(db.find_user("2").unwrap().first_name, "Bob");
    assert!(db.find_user("nobody").is_none());

    let stats = db.stats();
    assert_eq!(stats.total, 4);
    assert_eq!(stats.banned, 1);
    assert_eq!(stats.active, 3);
    assert_eq!(stats.today, 4);
    assert_eq!(stats.referrals, 1);
    assert!(stats.langs.iter().any(|(lang, n)| lang == "dr" && *n == 1));
}

#[test]
fn admins_channels_settings_and_stock() {
    let (_dir, db) = temp_db();

    db.add_admin(7);
    assert!(db.is_admin(7));
    assert_eq!(db.list_admins(), vec![7]);
    assert_eq!(db.remove_admin(7), 1);
    assert!(!db.is_admin(7));

    db.add_channel(-100123, "News", "https://t.me/news");
    assert_eq!(db.list_channels()[0].title, "News");
    assert_eq!(db.remove_channel(-100123), 1);
    assert!(db.list_channels().is_empty());

    assert_eq!(db.get_setting("maintenance", ""), "");
    db.set_setting("maintenance", "1");
    db.set_setting("maintenance", "0");
    assert_eq!(db.get_setting("maintenance", ""), "0");

    assert!(db.add_phone_number("WhatsApp", "United States", "+12025550123"));
    assert!(!db.add_phone_number("WhatsApp", "United States", "+12025550123"));
    let stock = db.list_available_numbers(None, None, None);
    assert_eq!(stock.len(), 1);
    assert_eq!(stock[0].number, "+12025550123");

    assert!(db.list_active_services().is_empty());
    assert!(db.toggle_service_active("WhatsApp"));
    assert_eq!(db.list_active_services(), vec!["WhatsApp"]);
    assert!(!db.toggle_service_active("WhatsApp"));
    assert!(db.list_active_services().is_empty());

    let records = vec![
        serde_json::json!({"number": "+12025550124", "country": "Afghanistan", "range_name": "AFG AREEBA"}),
        serde_json::json!({"number": "+12025550124", "country": "Afghanistan", "range_name": "AFG AREEBA"}),
        serde_json::json!({"number": "+12025550123", "country": "United States", "range_name": "US range"}),
    ];
    let (added, duplicates) = db.add_pending_provider_numbers(&records);
    assert_eq!((added, duplicates), (1, 2));
    let pending = db.list_pending_provider_numbers(20);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].number, "+12025550124");
    assert_eq!(db.list_available_numbers(None, None, None).len(), 1);

    assert!(db.toggle_service_active("WhatsApp"));
    assert_eq!(
        db.review_provider_number(pending[0].id, "WhatsApp"),
        "approved"
    );
    assert_eq!(
        db.review_provider_number(pending[0].id, "WhatsApp"),
        "missing"
    );
    assert_eq!(
        db.list_available_numbers(None, None, Some(&db.list_active_services()))
            .len(),
        2
    );

    assert!(db.assign_phone_number(stock[0].id, 1));
    assert_eq!(db.assigned_users_for_number("+12025550123"), vec![1]);
}

#[test]
fn assigned_numbers_return_to_stock() {
    let (_dir, db) = temp_db();

    assert_eq!(db.number_ttl_minutes(), 20);
    db.set_number_ttl_minutes(5);
    assert_eq!(db.number_ttl_minutes(), 5);
    db.set_number_ttl_minutes(-10);
    assert_eq!(db.number_ttl_minutes(), 0);
    db.set_number_ttl_minutes(99_999);
    assert_eq!(db.number_ttl_minutes(), 1440);
    db.set_number_ttl_minutes(20);

    assert!(db.add_phone_number("WhatsApp", "United States", "+12025550123"));
    let id = db.list_available_numbers(None, None, None)[0].id;
    assert_eq!(db.release_expired_numbers(0), 0, "TTL 0 must keep numbers");

    assert!(db.assign_phone_number(id, 42));
    assert_eq!(db.assigned_count(), 1);
    assert!(db.list_available_numbers(None, None, None).is_empty());
    let held = db.assigned_sessions(42, 5);
    assert_eq!(held.len(), 1);
    assert!(
        held[0].assigned_at.is_some(),
        "assignment timestamp missing"
    );

    // Nobody else can release a number they do not hold.
    assert!(!db.release_number(id, 7));
    assert!(db.release_number(id, 42));
    assert_eq!(db.assigned_count(), 0);
    assert_eq!(db.list_available_numbers(None, None, None).len(), 1);
    assert!(db.assigned_sessions(42, 5).is_empty());

    // The sweep releases everything assigned before its cutoff, and keeps
    // anything newer.
    assert!(db.assign_phone_number(id, 99));
    assert_eq!(db.release_assigned_before("1970-01-01T00:00:00+00:00"), 0);
    assert_eq!(db.release_assigned_before("9999-12-31T23:59:59+00:00"), 1);
    assert_eq!(db.list_available_numbers(None, None, None).len(), 1);
}

#[test]
fn admin_actions_land_in_the_audit_log() {
    let (_dir, db) = temp_db();
    assert!(db.recent_audit(10).is_empty());

    db.log_action(1, "adm:num_del", "5");
    db.log_action(2, "state:num_add_number", "");
    let entries = db.recent_audit(10);
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].action, "state:num_add_number", "newest first");
    assert_eq!(entries[0].actor_id, 2);
    assert_eq!(entries[1].detail, "5");

    for n in 0..5 {
        db.log_action(1, "adm:maint", &n.to_string());
    }
    assert_eq!(db.prune_audit(2), 5);
    let kept = db.recent_audit(10);
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].detail, "4", "pruning kept the wrong rows");

    db.log_action(1, &"x".repeat(500), &"y".repeat(500));
    let long = db.recent_audit(1).remove(0);
    assert_eq!(long.action.chars().count(), 80);
    assert_eq!(long.detail.chars().count(), 200);
}

#[test]
fn chat_sessions_round_trip() {
    let (_dir, db) = temp_db();

    assert!(db.load_user_session(9).is_none());
    db.save_user_session(9, r#"{"state":"num_add_number"}"#);
    assert_eq!(
        db.load_user_session(9).as_deref(),
        Some(r#"{"state":"num_add_number"}"#)
    );
    db.save_user_session(9, r#"{"state":"broadcast"}"#);
    assert_eq!(
        db.load_user_session(9).as_deref(),
        Some(r#"{"state":"broadcast"}"#),
        "saving again must replace the stored session"
    );
    assert!(db.load_user_session(10).is_none());

    db.delete_user_session(9);
    assert!(db.load_user_session(9).is_none());
}

#[test]
fn points_api_keys_and_otp_dedup() {
    let (_dir, db) = temp_db();
    db.touch_user(1, "Ali", "ali", None);
    db.touch_user(2, "Bob", "", Some(1));
    db.set_banned(2, false);

    assert_eq!(db.get_user(1).unwrap().points, 10);
    assert!(db.adjust_points(1, 5, "test_bonus", Some(1)));
    assert_eq!(db.get_user(1).unwrap().points, 15);
    assert!(db.transfer_points(1, 2, 3));
    assert_eq!(db.get_user(1).unwrap().points, 12);
    assert_eq!(db.get_user(2).unwrap().points, 3);
    assert!(!db.transfer_points(1, 2, 99));

    assert!(db.add_api_key("primary", "public-test-key-value"));
    assert!(!db.add_api_key("duplicate", "public-test-key-value"));
    let keys = db.list_active_api_keys();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "primary");
    assert_eq!(db.toggle_api_key(keys[0].id), 1);
    assert!(db.list_active_api_keys().is_empty());
    assert_eq!(db.toggle_api_key(keys[0].id), 1);
    assert_eq!(db.delete_api_key(keys[0].id), 1);

    db.ensure_owner_points(99, 1000);
    db.ensure_owner_points(99, 1000);
    assert_eq!(db.get_user(99).unwrap().points, 1000);

    assert!(db.save_otp_once(
        "provider-msg-1",
        "+12025550123",
        "Your code is 123456",
        "2026-10-19T12:00:00Z"
    ));
    assert!(!db.save_otp_once(
        "provider-msg-1",
        "+12025550123",
        "Your code is 123456",
        "2026-10-19T12:00:00Z"
    ));
}

#[test]
fn broadcast_job_resumes_where_it_stopped() {
    let (_dir, db) = temp_db();
    for id in 1..=4 {
        db.touch_user(id, &format!("U{id}"), "", None);
    }
    db.set_active(3, false);

    assert!(db.broadcast_job().is_none());
    assert_eq!(db.broadcast_targets_after(0), vec![1, 2, 4]);

    let mut job = proprob::db::BroadcastJob::new(10, 20, 30);
    job.sent = 1;
    job.cursor = 2;
    db.save_broadcast_job(&job);

    let stored = db.broadcast_job().expect("job saved");
    assert!(!stored.paused());
    assert_eq!(
        (stored.src_chat, stored.src_msg, stored.admin_chat),
        (10, 20, 30)
    );
    assert_eq!(stored.cursor, 2);
    assert_eq!(db.broadcast_targets_after(stored.cursor), vec![4]);

    let mut paused = stored.clone();
    paused.status = Db::BROADCAST_PAUSED.to_string();
    paused.sent = 3;
    db.save_broadcast_job(&paused);
    let stored = db.broadcast_job().expect("job still saved");
    assert!(stored.paused());
    assert_eq!(stored.sent, 3);

    assert_eq!(db.clear_broadcast_job(), 1);
    assert!(db.broadcast_job().is_none());
    assert!(db.clear_broadcast_job() == 0);
}

#[test]
fn schema_version_is_recorded_and_survives_reopens() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("t.db");
    let db = Db::open(&path).expect("open db");
    assert_eq!(db.schema_version(), Db::SCHEMA_VERSION);

    // Reopening an up-to-date database keeps exactly one version row.
    drop(db);
    let db = Db::open(&path).expect("reopen db");
    assert_eq!(db.schema_version(), Db::SCHEMA_VERSION);

    // A database that predates the version table is stamped on open.
    db.raw_exec("DELETE FROM schema_version");
    assert_eq!(db.schema_version(), 0);
    drop(db);
    let db = Db::open(&path).expect("reopen legacy db");
    assert_eq!(db.schema_version(), Db::SCHEMA_VERSION);
}

#[test]
fn failed_legacy_migration_rolls_back_without_stamping_schema_version() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("legacy-failing.sqlite");
    {
        let conn = rusqlite::Connection::open(&path).expect("legacy database");
        conn.execute_batch(
            "CREATE TABLE users (
                id INTEGER PRIMARY KEY,
                first_name TEXT NOT NULL DEFAULT '',
                username TEXT NOT NULL DEFAULT '',
                lang TEXT,
                referrer_id INTEGER,
                referrals INTEGER NOT NULL DEFAULT 0,
                is_banned INTEGER NOT NULL DEFAULT 0,
                is_active INTEGER NOT NULL DEFAULT 1,
                joined_at TEXT NOT NULL,
                last_seen TEXT NOT NULL
            );
            CREATE TABLE phone_numbers (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                service TEXT NOT NULL,
                country TEXT NOT NULL,
                number TEXT NOT NULL UNIQUE,
                status TEXT NOT NULL DEFAULT 'available',
                assigned_user_id INTEGER,
                assigned_at TEXT,
                created_at TEXT NOT NULL
            );
            INSERT INTO phone_numbers(service,country,number,status,created_at)
            VALUES('Any Service','Test','+12025550123','available','2026-01-01T00:00:00Z');
            CREATE TRIGGER abort_legacy_service_normalization
            BEFORE UPDATE OF service ON phone_numbers
            WHEN lower(OLD.service) = 'any service'
            BEGIN
                SELECT RAISE(ABORT, 'forced migration failure');
            END;",
        )
        .expect("create legacy schema and deliberate migration failure");
    }

    let error = match Db::open(&path) {
        Err(error) => error,
        Ok(_) => panic!("migration must fail closed"),
    };
    assert!(error.contains("normalize legacy service names"), "{error}");

    let conn = rusqlite::Connection::open(&path).expect("reopen unchanged legacy database");
    fn has_column(conn: &rusqlite::Connection, table: &str, column: &str) -> bool {
        let mut statement = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .expect("table info");
        let rows = statement
            .query_map([], |row| row.get::<_, String>(1))
            .expect("columns");
        for row in rows {
            if row.expect("column name") == column {
                return true;
            }
        }
        false
    }
    assert!(!has_column(&conn, "users", "points"));
    assert!(!has_column(&conn, "phone_numbers", "assigned_tenant_id"));
    let schema_version_exists: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_version')",
            [],
            |row| row.get(0),
        )
        .expect("schema metadata probe");
    assert!(
        !schema_version_exists,
        "a failed migration must roll back schema_version table creation too"
    );
    let number: String = conn
        .query_row("SELECT number FROM phone_numbers", [], |row| row.get(0))
        .expect("legacy number must remain");
    assert_eq!(number, "+12025550123");
}

#[test]
fn refuses_to_open_a_database_from_a_newer_schema_version() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("future-schema.sqlite");
    {
        let db = Db::open(&path).expect("open current database");
        db.raw_exec(
            "INSERT OR REPLACE INTO schema_version(version,applied_at) VALUES(999,'future')",
        );
    }
    let error = match Db::open(&path) {
        Err(error) => error,
        Ok(_) => panic!("older binary must not open a newer schema"),
    };
    assert!(error.contains("newer than this binary supports"), "{error}");
}

#[test]
fn available_prefix_counts_are_grouped_and_never_return_phone_numbers() {
    let (_dir, db) = temp_db();
    assert!(db.add_phone_number("WhatsApp", "United States", "+1 (202) 555-0123"));
    assert!(db.add_phone_number("WhatsApp", "United States", "+1 (202) 555-0124"));
    assert!(db.add_phone_number("WhatsApp", "Canada", "+1 (204) 555-0123"));
    assert!(db.add_phone_number("Telegram", "United States", "+1 (202) 555-0125"));
    assert!(db.add_phone_number("Inactive", "United States", "+1 (202) 555-0199"));

    let active = vec!["WhatsApp".to_string(), "Telegram".to_string()];
    let counts = db.available_prefix_counts("120", &active);
    assert_eq!(
        counts,
        vec![
            ("Telegram".to_string(), "United States".to_string(), 1),
            ("WhatsApp".to_string(), "Canada".to_string(), 1),
            ("WhatsApp".to_string(), "United States".to_string(), 2),
        ]
    );

    // A number that is assigned must disappear from the available count.
    let candidate = db
        .list_available_numbers(Some("WhatsApp"), Some("United States"), None)
        .into_iter()
        .next()
        .expect("matching stock");
    assert!(db.assign_phone_number(candidate.id, 77));
    let refreshed = db.available_prefix_counts("120", &active);
    assert_eq!(
        refreshed
            .iter()
            .find(|(service, country, _)| service == "WhatsApp" && country == "United States")
            .map(|(_, _, count)| *count),
        Some(1)
    );

    assert!(db.available_prefix_counts("12", &active).is_empty());
    assert!(db.available_prefix_counts("120", &[]).is_empty());
    assert!(
        db.available_prefix_counts("120", &["Inactive".to_string()])
            .iter()
            .all(|(service, _, _)| service == "Inactive")
    );
}

#[test]
fn concurrent_daily_reward_claims_grant_exactly_one_reward() {
    let (_dir, db) = temp_db();
    db.touch_user(700, "Daily", "", None);
    let db = std::sync::Arc::new(db);
    let mut workers = Vec::new();
    for _ in 0..16 {
        let db = db.clone();
        workers.push(std::thread::spawn(move || db.claim_daily_points(700, 15)));
    }
    let results: Vec<(bool, i64)> = workers
        .into_iter()
        .map(|worker| worker.join().expect("daily claim worker"))
        .collect();

    assert_eq!(
        results.iter().filter(|(claimed, _)| *claimed).count(),
        1,
        "only one concurrent claim may win"
    );
    assert_eq!(db.get_user(700).expect("user").points, 15);
    assert_eq!(
        db.points_history(700, 20)
            .iter()
            .filter(|entry| entry.reason == "daily_bonus")
            .count(),
        1,
        "the ledger must contain one daily reward"
    );

    db.set_banned(700, true);
    let (claimed, balance) = db.claim_daily_points(700, 15);
    assert!(!claimed);
    assert_eq!(balance, 15);
}

