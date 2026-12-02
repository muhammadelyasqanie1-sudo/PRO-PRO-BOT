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
