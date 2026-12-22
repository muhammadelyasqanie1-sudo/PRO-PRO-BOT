//! Crypto deposit storage rules: one credit per invoice, no overwrite of a
//! deposit address, and no credit for a banned owner.
use proprob::db::Db;

fn temp_db() -> (tempfile::TempDir, Db) {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("crypto.db")).expect("open db");
    (dir, db)
}

fn seed_user(db: &Db, id: i64) {
    db.raw_exec(&format!(
        "INSERT INTO users(id,first_name,joined_at,last_seen,points) VALUES({id},'u','2026-01-01T00:00:00+00:00','2026-01-01T00:00:00+00:00',0)"
    ));
}

#[test]
fn an_invoice_is_credited_exactly_once() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    db.create_crypto_invoice(1, "pp-1-abc", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("create invoice");
    assert!(db.attach_crypto_payment("pp-1-abc", "50771234", "TXyz", "10.5"));

    assert_eq!(
        db.credit_crypto_invoice("pp-1-abc", 500).unwrap(),
        Some((1, 500))
    );
    assert_eq!(db.credit_crypto_invoice("pp-1-abc", 500).unwrap(), None);
    assert_eq!(db.get_user(1).unwrap().points, 500);

    let invoice = db.crypto_invoice("pp-1-abc").expect("invoice");
    assert_eq!(invoice.status, "credited");
    assert_eq!(invoice.credited_points, 500);

    // A credited invoice never moves again.
    assert!(!db.set_crypto_invoice_status("pp-1-abc", "expired"));
    assert_eq!(db.crypto_invoice("pp-1-abc").unwrap().status, "credited");
}

#[test]
fn a_second_provider_payment_cannot_replace_the_deposit_address() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    db.create_crypto_invoice(1, "pp-1-abc", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("create invoice");
    assert!(db.attach_crypto_payment("pp-1-abc", "50771234", "TXyz", "10.5"));
    assert!(!db.attach_crypto_payment("pp-1-abc", "99999999", "TOther", "1.0"));
    let invoice = db.crypto_invoice("pp-1-abc").expect("invoice");
    assert_eq!(invoice.pay_address, "TXyz");
    assert_eq!(invoice.provider_payment_id, "50771234");
}

#[test]
fn a_banned_owner_gets_no_credit_and_the_invoice_is_held() {
    let (_dir, db) = temp_db();
    seed_user(&db, 2);
    db.create_crypto_invoice(
        2,
        "pp-2-def",
        1000,
        "usdttrc20",
        "2099-01-01T00:00:00+00:00",
    )
    .expect("create invoice");
    assert!(db.attach_crypto_payment("pp-2-def", "50779999", "TAddr", "10.0"));
    db.raw_exec("UPDATE users SET is_banned=1 WHERE id=2");

    assert_eq!(db.credit_crypto_invoice("pp-2-def", 1000).unwrap(), None);
    assert_eq!(db.get_user(2).unwrap().points, 0);
    assert_eq!(db.crypto_invoice("pp-2-def").unwrap().status, "held");
}

#[test]
fn open_invoices_are_listed_per_user_and_leave_the_queue_after_settling() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    seed_user(&db, 3);
    db.create_crypto_invoice(1, "pp-1-a", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("invoice a");
    db.create_crypto_invoice(3, "pp-3-b", 1000, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("invoice b");

    assert_eq!(db.open_crypto_invoices_for_user(1), 1);
    assert_eq!(db.open_crypto_invoices(10).len(), 2);
    assert_eq!(db.last_crypto_invoice_at(1).is_some(), true);

    assert!(db.set_crypto_invoice_status("pp-1-a", "expired"));
    assert_eq!(db.open_crypto_invoices_for_user(1), 0);
    assert_eq!(db.open_crypto_invoices(10).len(), 1);
}

#[test]
fn unknown_references_have_no_invoice_and_credit_nothing() {
    let (_dir, db) = temp_db();
    assert!(db.crypto_invoice("pp-missing").is_none());
    assert_eq!(db.credit_crypto_invoice("pp-missing", 10).unwrap(), None);
    assert!(!db.set_crypto_invoice_status("pp-missing", "expired"));
    assert!(!db.set_crypto_invoice_status("pp-missing", "credited"));
}

#[test]
fn out_of_range_credit_amounts_are_refused() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    db.create_crypto_invoice(1, "pp-1-a", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("invoice");
    assert_eq!(db.credit_crypto_invoice("pp-1-a", 0).unwrap(), None);
    assert_eq!(db.credit_crypto_invoice("pp-1-a", -5).unwrap(), None);
    assert_eq!(db.get_user(1).unwrap().points, 0);
}

#[test]
fn held_and_underpaid_invoices_are_listed_for_review() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    seed_user(&db, 2);
    db.create_crypto_invoice(1, "pp-1-a", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("held invoice");
    db.create_crypto_invoice(2, "pp-2-b", 1000, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("underpaid invoice");
    db.create_crypto_invoice(1, "pp-1-c", 2500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("waiting invoice");

    assert!(db.review_crypto_invoices(10).is_empty());
    assert!(db.set_crypto_invoice_status("pp-1-a", "held"));
    assert!(db.set_crypto_invoice_status("pp-2-b", "underpaid"));

    let listed: Vec<String> = db
        .review_crypto_invoices(10)
        .into_iter()
        .map(|i| i.reference)
        .collect();
    assert_eq!(listed.len(), 2);
    assert!(listed.contains(&"pp-1-a".to_string()));
    assert!(listed.contains(&"pp-2-b".to_string()));
}

#[test]
fn a_rejected_invoice_is_closed_and_cannot_be_credited() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    db.create_crypto_invoice(1, "pp-1-a", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("invoice");
    // A manual rejection closes the invoice as failed.
    assert!(db.set_crypto_invoice_status("pp-1-a", "failed"));
    assert_eq!(db.credit_crypto_invoice("pp-1-a", 100).unwrap(), None);
    assert_eq!(db.get_user(1).unwrap().points, 0);
    assert_eq!(db.crypto_invoice("pp-1-a").unwrap().status, "failed");
}

#[test]
fn a_held_invoice_can_be_credited_manually_once() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    db.create_crypto_invoice(1, "pp-1-a", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("invoice");
    assert!(db.set_crypto_invoice_status("pp-1-a", "held"));

    assert_eq!(
        db.credit_crypto_invoice("pp-1-a", 500).unwrap(),
        Some((1, 500))
    );
    assert_eq!(db.credit_crypto_invoice("pp-1-a", 500).unwrap(), None);
    assert!(db.review_crypto_invoices(10).is_empty());
}

#[test]
fn an_underpaid_invoice_stays_in_the_poller_until_it_settles() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    db.create_crypto_invoice(1, "pp-1-a", 500, "usdttrc20", "2099-01-01T00:00:00+00:00")
        .expect("invoice");
    assert!(db.set_crypto_invoice_status("pp-1-a", "underpaid"));

    // The customer may still send the rest, so the poller must keep it.
    let rechecked: Vec<String> = db
        .crypto_invoices_for_recheck(10)
        .into_iter()
        .map(|i| i.reference)
        .collect();
    assert_eq!(rechecked, vec!["pp-1-a".to_string()]);

    // Once credited it leaves the poller and the review list.
    assert_eq!(
        db.credit_crypto_invoice("pp-1-a", 500).unwrap(),
        Some((1, 500))
    );
    assert!(db.crypto_invoices_for_recheck(10).is_empty());
    assert!(db.review_crypto_invoices(10).is_empty());
}

#[test]
fn closed_invoices_land_in_the_owner_history() {
    let (_dir, db) = temp_db();
    seed_user(&db, 1);
    for (reference, cents) in [("pp-h-1", 500), ("pp-h-2", 1000), ("pp-h-3", 2500)] {
        db.create_crypto_invoice(
            1,
            reference,
            cents,
            "usdttrc20",
            "2099-01-01T00:00:00+00:00",
        )
        .expect("invoice");
    }
    assert_eq!(
        db.credit_crypto_invoice("pp-h-1", 750).unwrap(),
        Some((1, 750))
    );
    assert!(db.set_crypto_invoice_status("pp-h-2", "failed"));

    // Waiting invoices are not history, and the newest closed one comes first.
    let history: Vec<(String, i64)> = db
        .crypto_invoice_history(10, 0)
        .into_iter()
        .map(|i| (i.reference, i.credited_points))
        .collect();
    assert_eq!(
        history,
        vec![("pp-h-2".to_string(), 0), ("pp-h-1".to_string(), 750)]
    );
    assert_eq!(db.crypto_history_count(), 2);

    // Paging keeps the rows apart.
    let page_two: Vec<String> = db
        .crypto_invoice_history(1, 1)
        .into_iter()
        .map(|i| i.reference)
        .collect();
    assert_eq!(page_two, vec!["pp-h-1".to_string()]);
}
