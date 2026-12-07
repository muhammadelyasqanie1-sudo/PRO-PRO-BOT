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
        .register_tenant_bot(70001, "Concurrency test", 70002, "concurrency_test_bot", "test-encrypted-token")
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
    assert_eq!(db.tenant_bot_identity(bot_record_id).unwrap().2, "connected_pending_runtime");
}

#[test]
fn revoking_a_tenant_bot_returns_its_active_numbers_and_erases_credential() {
    let (_dir, db) = test_db();
    db.add_phone_numbers_bulk("Telegram", "United Kingdom", &["+447700900123".to_string()]);
    let bot_record_id = db
        .register_tenant_bot(71001, "Revocation test", 71002, "revocation_test_bot", "encrypted-secret")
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
    assert_eq!(number.assigned_tenant_id, None);
    assert!(db.tenant_bot_runtime_records().is_empty());
    assert_eq!(db.tenant_bot_identity(bot_record_id).unwrap().2, "revoked");
    assert_eq!(db.revoke_tenant_bot(bot_record_id), None);
}

#[test]
fn customer_menu_labels_are_tenant_owned_and_persisted() {
    let (_dir, db) = test_db();
    db.register_tenant_bot(72001, "Menu test", 72002, "menu_test_bot", "encrypted")
        .expect("register tenant bot");
    assert!(db.save_tenant_menu(
        72001,
        "Hello from my service",
        "📲 Request a number",
        "🆘 Customer help",
    ));
    let menu = db.tenant_menu_for_owner(72001);
    assert_eq!(menu["welcome_text"], "Hello from my service");
    assert_eq!(menu["get_number_label"], "📲 Request a number");
    assert_eq!(menu["help_label"], "🆘 Customer help");
    assert_eq!(db.tenant_menu_for_owner(72002)["get_number_label"], "📱 Get a number");
}
