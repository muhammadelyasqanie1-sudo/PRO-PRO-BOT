use std::path::PathBuf;
use std::sync::{Arc, Barrier};
use std::thread;

use proprob::db::Db;

fn test_db() -> (tempfile::TempDir, Arc<Db>) {
    let dir = tempfile::tempdir().expect("temporary database directory");
    let path: PathBuf = dir.path().join("tenant-concurrency.sqlite");
    let db = Arc::new(Db::open(&path).expect("open test database"));
    (dir, db)
}

#[test]
fn only_one_concurrent_request_can_claim_a_shared_number() {
    let (_dir, db) = test_db();
    db.add_phone_numbers_bulk("WhatsApp", "United States", &["+15550001111".to_string()]);
    let bot_record_id = db
        .register_tenant_bot(
            70001,
            "Concurrency test",
            70002,
            "concurrency_test_bot",
            "test-encrypted-token",
        )
        .expect("register isolated tenant bot");
    let tenant_id = db.tenant_id_for_owner(70001).expect("tenant exists");
    let number_id = db
        .list_available_numbers(Some("WhatsApp"), Some("United States"), None)
        .first()
        .expect("one stock number")
        .id;

    let workers = 64;
    let barrier = Arc::new(Barrier::new(workers));
    let mut joins = Vec::with_capacity(workers);
    for user_id in 80_000..80_000 + workers as i64 {
        let db = Arc::clone(&db);
        let barrier = Arc::clone(&barrier);
        joins.push(thread::spawn(move || {
            barrier.wait();
            db.assign_phone_number_for_tenant(number_id, user_id, tenant_id)
        }));
    }

    let winners = joins
        .into_iter()
        .map(|join| join.join().expect("worker thread"))
        .filter(|won| *won)
        .count();
    assert_eq!(winners, 1, "a shared number must have exactly one winner");
    let assigned = db.get_phone_number(number_id).expect("number row");
    assert_eq!(assigned.status, "assigned");
    let winning_user = assigned.assigned_user_id.expect("assigned user");
    assert_eq!(db.tenant_active_order_count(tenant_id, winning_user), 1);
    let total_active_orders: i64 = (80_000..80_000 + workers as i64)
        .map(|user_id| db.tenant_active_order_count(tenant_id, user_id))
        .sum();
    assert_eq!(total_active_orders, 1);
    assert_eq!(db.tenant_bot_runtime_records().len(), 1);
    assert_eq!(
        db.tenant_bot_identity(bot_record_id).unwrap().2,
        "connected_pending_runtime"
    );
}

#[test]
fn revoking_a_tenant_bot_returns_its_active_numbers_and_erases_credential() {
    let (_dir, db) = test_db();
    db.add_phone_numbers_bulk("Telegram", "United Kingdom", &["+447700900123".to_string()]);
    let bot_record_id = db
        .register_tenant_bot(
            71001,
            "Revocation test",
            71002,
            "revocation_test_bot",
            "encrypted-secret",
        )
        .expect("register isolated tenant bot");
    let tenant_id = db.tenant_id_for_owner(71001).expect("tenant exists");
    let number_id = db
        .list_available_numbers(Some("Telegram"), Some("United Kingdom"), None)
        .first()
        .expect("one stock number")
        .id;
    assert!(db.assign_phone_number_for_tenant(number_id, 71003, tenant_id));

    assert_eq!(db.revoke_tenant_bot(bot_record_id), Some(71002));
    let number = db.get_phone_number(number_id).expect("number row");
    assert_eq!(number.status, "available");
    assert_eq!(number.assigned_user_id, None);
    assert!(db.tenant_bot_runtime_records().is_empty());
    assert_eq!(db.tenant_bot_identity(bot_record_id).unwrap().2, "revoked");
    assert_eq!(db.revoke_tenant_bot(bot_record_id), None);
}

#[test]
fn customer_full_menu_tree_is_tenant_owned_and_persisted() {
    let (_dir, db) = test_db();
    db.register_tenant_bot(72001, "Menu test", 72002, "menu_test_bot", "encrypted")
        .expect("register tenant bot");
    let menu = serde_json::json!({
        "welcome_text": "Welcome to my service",
        "menus": [
            {
                "id": "main",
                "title_en": "Main menu",
                "title_dr": "منوی اصلی",
                "buttons": [
                    {"id":"get","label_en":"Get number","label_dr":"دریافت شماره","action":"get_numbers","value":"","enabled":true},
                    {"id":"more","label_en":"More","label_dr":"بیشتر","action":"submenu","value":"help_menu","enabled":true},
                    {"id":"website","label_en":"Website","label_dr":"وب‌سایت","action":"url","value":"https://example.com","enabled":false}
                ]
            },
            {
                "id": "help_menu",
                "title_en": "Help",
                "title_dr": "راهنما",
                "buttons": [
                    {"id":"instructions","label_en":"Instructions","label_dr":"رهنمود","action":"text","value":"Contact support for help","enabled":true},
                    {"id":"orders","label_en":"My orders","label_dr":"سفارش‌های من","action":"orders","value":"","enabled":true}
                ]
            }
        ]
    });
    let saved = db
        .save_tenant_menu(72001, &menu)
        .expect("save complete menu tree");
    assert_eq!(saved["welcome_text"], "Welcome to my service");
    assert_eq!(saved["menus"].as_array().unwrap().len(), 2);
    assert_eq!(saved["menus"][0]["buttons"][1]["action"], "submenu");
    assert_eq!(
        saved["menus"][1]["buttons"][0]["value"],
        "Contact support for help"
    );
    assert_eq!(db.tenant_menu_for_owner(72001), saved);
    assert_eq!(db.tenant_menu_for_owner(72002)["menus"][0]["id"], "main");

    let unsafe_menu = serde_json::json!({
        "welcome_text": "Bad",
        "menus": [{
            "id":"main","title_en":"Main","title_dr":"",
            "buttons":[{"id":"bad","label_en":"Run arbitrary callback","label_dr":"","action":"callback","value":"admin:delete_all","enabled":true}]
        }]
    });
    assert!(db.save_tenant_menu(72001, &unsafe_menu).is_err());
}

#[test]
fn tenant_otp_route_is_isolated_and_disabled_bots_are_not_routable() {
    let (_dir, db) = test_db();
    db.add_phone_numbers_bulk("WhatsApp", "Testland", &["+15550002222".to_string()]);
    let bot_record_id = db
        .register_tenant_bot(
            73001,
            "OTP route test",
            73002,
            "otp_route_test_bot",
            "encrypted-token",
        )
        .expect("register tenant bot");
    let tenant_id = db.tenant_id_for_owner(73001).expect("tenant exists");
    db.save_tenant_channel(73001, bot_record_id, -10073003, "OTP test channel", "")
        .expect("save verified test channel");
    let number_id = db
        .list_available_numbers(Some("WhatsApp"), Some("Testland"), None)
        .first()
        .expect("one stock number")
        .id;
    assert!(db.assign_phone_number_for_tenant(number_id, 73004, tenant_id));

    let route = db
        .tenant_otp_route("+15550002222")
        .expect("active tenant route");
    assert_eq!(route.telegram_user_id, 73004);
    assert_eq!(route.telegram_bot_id, 73002);
    assert_eq!(route.channel_id, Some(-10073003));

    db.add_phone_numbers_bulk("WhatsApp", "Testland", &["+15550003333".to_string()]);
    let second_number_id = db
        .list_available_numbers(Some("WhatsApp"), Some("Testland"), None)
        .first()
        .expect("second stock number")
        .id;
    db.set_tenant_bot_status(bot_record_id, "disabled");
    assert!(db.tenant_otp_route("+15550002222").is_none());
    assert!(db.has_tenant_number_assignment("+15550002222"));
    assert!(!db.assign_phone_number_for_tenant(second_number_id, 73005, tenant_id));
    assert!(db
        .tenant_bot_secret_for_owner(73001, bot_record_id)
        .is_none());

    let (restored_tenant, restored_bot, encrypted) = db
        .enable_tenant_bot(bot_record_id)
        .expect("disabled bot can be restored");
    assert_eq!(restored_tenant, tenant_id);
    assert_eq!(restored_bot, 73002);
    assert_eq!(encrypted, "encrypted-token");
    assert_eq!(
        db.tenant_bot_identity(bot_record_id).unwrap().2,
        "connected_pending_runtime"
    );
}
