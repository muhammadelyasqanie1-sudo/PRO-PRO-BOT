use proprob::db::Db;

#[test]
fn tenant_bots_and_channels_are_owner_scoped() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = Db::open(&dir.path().join("tenants.sqlite")).expect("database opens");

    let bot_a = db
        .register_tenant_bot(101, "Customer A", 9001, "customer_a_bot", "encrypted-a")
        .expect("register bot A");
    let bot_b = db
        .register_tenant_bot(202, "Customer B", 9002, "customer_b_bot", "encrypted-b")
        .expect("register bot B");

    assert_ne!(db.tenant_id_for_owner(101), db.tenant_id_for_owner(202));
    assert_eq!(db.tenant_bots_for_owner(101).len(), 1);
    assert_eq!(db.tenant_bots_for_owner(202).len(), 1);
    assert!(db.tenant_bot_secret_for_owner(202, bot_a).is_none());
    assert!(db.tenant_bot_secret_for_owner(101, bot_b).is_none());
    assert_eq!(
        db.tenant_bot_secret_for_owner(101, bot_a)
            .expect("owner can retrieve encrypted credential")
            .0,
        9001
    );

    assert!(db
        .register_tenant_bot(
            202,
            "Customer B",
            9001,
            "customer_a_bot",
            "encrypted-other-owner"
        )
        .is_err());

    assert!(db
        .save_tenant_channel(202, bot_a, -1000000000001, "Not allowed", "")
        .is_err());
    db.save_tenant_channel(101, bot_a, -1000000000001, "Customer A OTP", "")
        .expect("owner can attach channel");

    let list_a = db.tenant_bots_for_owner(101);
    let list_b = db.tenant_bots_for_owner(202);
    assert_eq!(
        list_a[0].get("channel_title").and_then(|v| v.as_str()),
        Some("Customer A OTP")
    );
    assert_eq!(list_b[0].get("channel_id").and_then(|v| v.as_i64()), None);

    // One shared number cannot be assigned to two tenants at the same time.
    assert!(db.add_phone_number("Demo", "US", "+12025550123"));
    let number = db
        .list_available_numbers(Some("Demo"), Some("US"), None)
        .into_iter()
        .next()
        .expect("shared inventory number");
    let tenant_a = db.tenant_id_for_owner(101).expect("tenant A");
    let tenant_b = db.tenant_id_for_owner(202).expect("tenant B");

    // The same Telegram user ID has a distinct profile in each customer's bot.
    assert!(db.touch_tenant_user(tenant_a, 303, "User A", "user_a"));
    assert!(db.touch_tenant_user(tenant_b, 303, "User B", "user_b"));
    assert_eq!(
        db.tenant_user_info(tenant_a, 303)
            .and_then(|user| user
                .get("first_name")
                .and_then(|v| v.as_str())
                .map(str::to_string))
            .as_deref(),
        Some("User A")
    );
    assert_eq!(
        db.tenant_user_info(tenant_b, 303)
            .and_then(|user| user
                .get("first_name")
                .and_then(|v| v.as_str())
                .map(str::to_string))
            .as_deref(),
        Some("User B")
    );
    assert!(db.assign_phone_number_for_tenant(number.id, 303, tenant_a));
    assert!(!db.assign_phone_number_for_tenant(number.id, 404, tenant_b));
    // Main-bot session history must not expose a tenant reservation even when
    // the Telegram user ID is identical in both bots.
    assert!(db.assigned_sessions(303, 100).is_empty());
    // Main-bot release permissions must not release a tenant-owned reservation.
    assert!(!db.release_number(number.id, 303));
    assert!(db.release_tenant_number(number.id, 303, tenant_a));
    assert!(db.assign_phone_number_for_tenant(number.id, 404, tenant_b));

    // The Mini App order-history query is scoped to the tenant owner and
    // contains no OTP body/code fields.
    let owner_a_orders = db.tenant_orders_for_owner(101, 100);
    let owner_b_orders = db.tenant_orders_for_owner(202, 100);
    assert_eq!(owner_a_orders.len(), 1);
    assert_eq!(owner_b_orders.len(), 1);
    assert_eq!(owner_a_orders[0]["telegram_user_id"], 303);
    assert_eq!(owner_b_orders[0]["telegram_user_id"], 404);
    assert!(owner_a_orders[0].get("otp_message").is_none());
    assert!(owner_b_orders[0].get("otp_message").is_none());
    let user_a_history = db.tenant_orders_for_user(tenant_a, 303, 10);
    let user_b_history = db.tenant_orders_for_user(tenant_b, 303, 10);
    assert_eq!(user_a_history.len(), 1);
    assert_eq!(user_b_history.len(), 0);
    assert_eq!(
        user_a_history[0]["number"],
        "+12025550123"
    );
}

#[test]
fn tenant_schema_migrates_existing_shared_inventory_without_losing_rows() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("legacy.sqlite");
    {
        let conn = rusqlite::Connection::open(&path).expect("legacy database");
        conn.execute_batch(
            "CREATE TABLE phone_numbers (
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
            VALUES('Demo','Test','+12025550123','available','2026-01-01T00:00:00+00:00');",
        )
        .expect("create legacy table");
    }
    let db = Db::open(&path).expect("migration must succeed");
    assert_eq!(
        db.inventory_counts(),
        vec![("Demo".to_string(), "Test".to_string(), 1)]
    );
    db.ping().expect("database remains usable after migration");
}

#[test]
fn otp_dedupe_marker_can_be_retried_after_delivery_failure() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = Db::open(&dir.path().join("otp-retry.sqlite")).expect("database opens");

    assert!(db.save_otp_once(
        "provider-event-1",
        "+12025550123",
        "Code 123456",
        "2026-12-07T00:00:00Z"
    ));
    assert!(!db.save_otp_once(
        "provider-event-1",
        "+12025550123",
        "Code 123456",
        "2026-12-07T00:00:00Z"
    ));

    // Failed delivery clears the marker so the same provider event can retry.
    db.remove_otp_once("provider-event-1");
    assert!(db.save_otp_once(
        "provider-event-1",
        "+12025550123",
        "Code 123456",
        "2026-12-07T00:00:00Z"
    ));
}
