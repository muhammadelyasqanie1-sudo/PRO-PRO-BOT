//! Local smoke test for the admin panel: replays every callback that the
//! editable LAYOUT puts on an admin screen against a fake Telegram Bot API
//! server. No BOT_TOKEN and no network access are needed.
//!
//! Run with:
//! `cargo test --test admin_smoke -- --nocapture`
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};

use proprob::api::Tg;
use proprob::app::App;
use proprob::buttons;
use proprob::config::Settings;
use proprob::db::Db;
use proprob::telegram;

const OWNER: i64 = 1;
const STRANGER: i64 = 77;

#[derive(Clone, Debug)]
struct Call {
    method: String,
    params: Value,
}

#[derive(Clone, Default)]
struct Fake {
    calls: Arc<Mutex<Vec<Call>>>,
    next_message_id: Arc<AtomicI64>,
    fail_edits: Arc<AtomicBool>,
}

impl Fake {
    fn since(&self, before: usize) -> Vec<Call> {
        self.calls.lock().unwrap()[before..].to_vec()
    }

    fn len(&self) -> usize {
        self.calls.lock().unwrap().len()
    }
}

/// Fake Bot API: records every method call and answers with the smallest
/// payload the bot needs to keep going.
async fn fake_api(
    State(fake): State<Fake>,
    Path((_token, method)): Path<(String, String)>,
    Json(params): Json<Value>,
) -> Json<Value> {
    fake.calls.lock().unwrap().push(Call {
        method: method.clone(),
        params,
    });
    if method == "editMessageText" && fake.fail_edits.load(Ordering::SeqCst) {
        return Json(json!({
            "ok": false,
            "error_code": 400,
            "description": "Bad Request: message can't be edited"
        }));
    }
    let result = match method.as_str() {
        "getMe" => {
            json!({"id": 42, "is_bot": true, "username": "smoke_bot", "first_name": "Smoke"})
        }
        "sendMessage" => json!({"message_id": fake.next_message_id.fetch_add(1, Ordering::SeqCst)}),
        "getUpdates" => json!([]),
        "getChat" => json!({"id": OWNER, "type": "private", "title": "Smoke"}),
        "getChatMember" => json!({"status": "member", "is_member": true}),
        "getStickerSet" => {
            json!({"name": "Smoke", "title": "Smoke", "sticker_type": "regular", "stickers": []})
        }
        "getForumTopicIconStickers" => json!([]),
        "getFile" => json!({"file_id": "smoke", "file_path": "smoke.bin"}),
        _ => json!(true),
    };
    Json(json!({"ok": true, "result": result}))
}

fn settings(db_path: PathBuf) -> Settings {
    Settings {
        bot_token: "123456:SMOKE".into(),
        telegram_api_base: "http://127.0.0.1:1".into(),
        owner_id: OWNER,
        db_path,
        log_level: "WARN".into(),
        broadcast_rate: 20.0,
        join_cache_seconds: 120,
        port: 0,
        web_host: "127.0.0.1".into(),
        mini_app_url: String::new(),
        augestel_api_base: "http://127.0.0.1:1".into(),
        augestel_api_key: String::new(),
        augestel_messages_path: "/messages".into(),
        otp_channel_id: String::new(),
        ksi_webhook_secret: String::new(),
        bot_token_encryption_key: String::new(),
        crypto_api_base: proprob::crypto::DEFAULT_API_BASE.into(),
        crypto_api_key: String::new(),
        crypto_pay_currency: "usdttrc20".into(),
    }
}

fn callback_update(user_id: i64, data: &str) -> Value {
    json!({
        "update_id": 1,
        "callback_query": {
            "id": format!("cb:{data}"),
            "from": {
                "id": user_id,
                "is_bot": false,
                "first_name": "Smoke",
                "username": "smoke",
                "language_code": "en"
            },
            "message": {
                "message_id": 100,
                "date": 0,
                "chat": {"id": user_id, "type": "private"},
                "text": "admin"
            },
            "chat_instance": "smoke",
            "data": data
        }
    })
}

/// Every static callback the admin screens expose through the LAYOUT.
fn admin_callbacks() -> Vec<String> {
    let layout = buttons::snapshot();
    let mut out = BTreeSet::new();
    for menu in layout
        .menus
        .iter()
        .filter(|m| m.id == "admin_home" || m.id.starts_with("admin_"))
    {
        for button in &menu.buttons {
            if !button.enabled || button.action != "callback" {
                continue;
            }
            // Placeholder callbacks need a row id that only real data supplies.
            if button.value.starts_with("adm:") && !button.value.contains('{') {
                out.insert(button.value.clone());
            }
        }
    }
    out.into_iter().collect()
}

/// Checks a rendered keyboard the way Telegram would: every button has text,
/// exactly one action, a callback_data under 64 bytes and no leftover
/// `{placeholder}`.
fn check_markup(data: &str, call: &Call) -> Result<(), String> {
    let Some(markup) = call.params.get("reply_markup") else {
        return Ok(());
    };
    let Some(rows) = markup.get("inline_keyboard") else {
        return Ok(());
    };
    let Some(rows) = rows.as_array() else {
        return Err(format!("{data}: inline_keyboard is not an array"));
    };
    for (row_index, row) in rows.iter().enumerate() {
        let Some(buttons) = row.as_array() else {
            return Err(format!("{data}: row {row_index} is not an array"));
        };
        if buttons.is_empty() {
            return Err(format!("{data}: row {row_index} is empty"));
        }
        for button in buttons {
            let text = button
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if text.trim().is_empty() {
                return Err(format!("{data}: a button has no text"));
            }
            let actions = ["callback_data", "url", "web_app", "copy_text"]
                .iter()
                .filter(|key| button.get(**key).is_some())
                .count();
            if actions != 1 {
                return Err(format!(
                    "{data}: button {text:?} has {actions} actions: {button}"
                ));
            }
            if let Some(callback) = button.get("callback_data").and_then(|v| v.as_str()) {
                if callback.is_empty() {
                    return Err(format!("{data}: button {text:?} has empty callback_data"));
                }
                if callback.len() > 64 {
                    return Err(format!(
                        "{data}: callback_data is {} bytes (max 64): {callback}",
                        callback.len()
                    ));
                }
                if callback.contains('{') || callback.contains('}') {
                    return Err(format!(
                        "{data}: callback_data has an unfilled placeholder: {callback}"
                    ));
                }
            }
        }
    }
    Ok(())
}

fn last_edit_markup(calls: &[Call]) -> Option<Value> {
    calls
        .iter()
        .rev()
        .find(|c| c.method == "editMessageText")
        .and_then(|c| c.params.get("reply_markup").cloned())
}

fn last_edit_text(calls: &[Call]) -> String {
    calls
        .iter()
        .rev()
        .find(|c| c.method == "editMessageText")
        .and_then(|c| c.params.get("text"))
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replays_every_admin_screen_against_a_fake_telegram_api() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db_path = dir.path().join("smoke.db");
    let db = Arc::new(Db::open(&db_path).expect("open db"));
    db.ensure_owner_points(OWNER, 100_000);
    proprob::emoji::reload(&db);
    buttons::init(&db);

    let fake = Fake::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake api");
    let addr = listener.local_addr().expect("addr");
    let router = Router::new()
        .route("/bot{token}/{method}", post(fake_api))
        .with_state(fake.clone());
    let server = tokio::spawn(async move {
        axum::serve(listener, router).await.expect("fake api");
    });

    let tg = Tg::new_with_base("123456:SMOKE".into(), format!("http://{addr}"))
        .await
        .expect("fake api is reachable");
    let app = Arc::new(App::new(settings(db_path), db.clone(), tg));

    // Regression coverage for the user-facing inline navigation: opening the
    // main menu and entering Referral must edit the tapped message, never
    // create a second message.
    db.touch_user(STRANGER, "Smoke", "smoke", None);
    db.set_lang(STRANGER, "en");
    for data in ["bm:open:main", "bm:text:menu_invite"] {
        let before = fake.len();
        telegram::handle_update(app.clone(), callback_update(STRANGER, data)).await;
        let calls = fake.since(before);
        assert!(
            calls.iter().any(|call| call.method == "editMessageText"),
            "{data}: inline navigation did not edit the existing message: {calls:?}"
        );
        assert!(
            !calls.iter().any(|call| call.method == "sendMessage"),
            "{data}: inline navigation created a duplicate message: {calls:?}"
        );
        let edit = calls
            .iter()
            .find(|call| call.method == "editMessageText")
            .expect("editMessageText");
        let text = edit
            .params
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        assert!(!text.trim().is_empty(), "{data}: rendered an empty screen");
        check_markup(data, edit).expect("valid inline keyboard");
    }

    // If Telegram refuses an edit, do not violate the single-message UI
    // by silently sending a duplicate replacement message.
    fake.fail_edits.store(true, Ordering::SeqCst);
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(STRANGER, "bm:open:main")).await;
    let failed_edit = fake.since(before);
    assert!(
        failed_edit
            .iter()
            .any(|call| call.method == "editMessageText"),
        "failed-edit scenario did not attempt to edit the tapped message"
    );
    assert!(
        !failed_edit.iter().any(|call| call.method == "sendMessage"),
        "failed inline edit created a duplicate message: {failed_edit:?}"
    );
    fake.fail_edits.store(false, Ordering::SeqCst);

    // A stranger must not reach an admin screen.
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(STRANGER, "adm:stats")).await;
    let denied = fake.since(before);
    assert!(
        denied.iter().any(|c| c.method == "answerCallbackQuery"
            && c.params.get("show_alert").and_then(|v| v.as_bool()) == Some(true)),
        "non-admin replay was not refused with an alert: {denied:?}"
    );
    assert!(
        !denied.iter().any(|c| c.method == "editMessageText"),
        "non-admin replay rendered an admin screen"
    );

    // Broadcast confirmation would start sending to every user; keep it out.
    let skipped = ["adm:bc_yes"];
    let callbacks = admin_callbacks();
    assert!(
        callbacks.len() >= 25,
        "LAYOUT only exposes {} admin callbacks: {callbacks:?}",
        callbacks.len()
    );

    let mut failures: Vec<String> = Vec::new();
    for data in &callbacks {
        if skipped.contains(&data.as_str()) {
            continue;
        }
        let before = fake.len();
        telegram::handle_update(app.clone(), callback_update(OWNER, data)).await;
        let calls = fake.since(before);
        if calls.is_empty() {
            failures.push(format!("{data}: sent nothing to Telegram"));
            continue;
        }
        let rendered = calls.iter().any(|c| {
            matches!(
                c.method.as_str(),
                "editMessageText" | "sendMessage" | "deleteMessage"
            )
        });
        if !rendered {
            failures.push(format!(
                "{data}: answered the tap but rendered no screen ({:?})",
                calls.iter().map(|c| &c.method).collect::<Vec<_>>()
            ));
        }
        for call in &calls {
            if call.method != "editMessageText" && call.method != "sendMessage" {
                continue;
            }
            let text = call
                .params
                .get("text")
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            if text.trim().is_empty() {
                failures.push(format!("{data}: rendered an empty screen"));
            }
            if std::env::var("SMOKE_DUMP").is_ok() {
                let buttons = call
                    .params
                    .get("reply_markup")
                    .and_then(|m| m.get("inline_keyboard"))
                    .and_then(|v| v.as_array())
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|row| row.as_array())
                            .map(|row| row.len())
                            .sum::<usize>()
                    })
                    .unwrap_or(0);
                println!("== {data}\n{text}\n-- {buttons} button(s)");
            }
        }
        for call in &calls {
            if let Err(err) = check_markup(data, call) {
                failures.push(err);
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} admin callback(s) broke:\n{}",
        failures.len(),
        failures.join("\n")
    );

    // Dynamic screens (rows built from data, with LAYOUT buttons underneath).
    // Seed one number, service, channel, pending number and API key so the
    // per-row callbacks are exercised too, not only the empty states.
    db.add_phone_number("WhatsApp", "Afghanistan", "+93700000001");
    db.add_channel(-1001234567890, "Smoke channel", "https://t.me/+smoke");
    db.add_admin(555);
    db.add_api_key("Smoke key", "smoke-key-value");
    db.set_setting("active_services", "WhatsApp");
    db.set_setting("custom_services", "WhatsApp");
    db.set_setting("custom_countries", "Afghanistan");
    db.add_pending_provider_numbers(&[json!({
        "number": "+93700000002",
        "country": "Afghanistan",
        "range_name": "Smoke range"
    })]);
    let number_id = db
        .list_available_numbers(None, None, None)
        .first()
        .map(|n| n.id)
        .expect("seeded number");
    let pending = db
        .list_pending_provider_numbers(5)
        .first()
        .map(|n| n.id)
        .expect("seeded pending number");
    let key_id = db.list_api_keys().first().map(|k| k.id).expect("api key");

    let dynamic = vec![
        // Populated lists: real row callbacks carry ids and long labels.
        "adm:channels".to_string(),
        "adm:num_stock".to_string(),
        "adm:num_ttl".to_string(),
        "adm:num_release".to_string(),
        "adm:admins".to_string(),
        "adm:services".to_string(),
        "adm:countries".to_string(),
        "adm:provider_pending".to_string(),
        "adm:api_keys".to_string(),
        "adm:num_del:999999".to_string(),
        "adm:chdel:424242".to_string(),
        "adm:ad_del:999999".to_string(),
        "adm:service_toggle:0".to_string(),
        // Toggling it back reactivates the service, so the approve flow below
        // runs with an active service instead of only hitting its guard.
        "adm:service_toggle:0".to_string(),
        "adm:country_info".to_string(),
        "adm:num_service:WhatsApp".to_string(),
        "adm:num_country:Afghanistan".to_string(),
        "adm:provider_review:999999".to_string(),
        "adm:provider_review:0".to_string(),
        "adm:provider_approve:0:0".to_string(),
        "adm:provider_reject:999999".to_string(),
        format!("adm:provider_review:{pending}"),
        format!("adm:provider_approve:{pending}:0"),
        format!("adm:provider_reject:{pending}"),
        format!("adm:num_del:{number_id}"),
        "adm:chdel:-1001234567890".to_string(),
        format!("adm:api_toggle:{key_id}"),
        format!("adm:api_toggle:{key_id}"),
        format!("adm:api_del:{key_id}"),
    ];
    for data in &dynamic {
        let before = fake.len();
        telegram::handle_update(app.clone(), callback_update(OWNER, data)).await;
        let calls = fake.since(before);
        if !calls
            .iter()
            .any(|c| c.method == "editMessageText" || c.method == "sendMessage")
        {
            failures.push(format!("{data}: rendered no screen"));
            continue;
        }
        for call in &calls {
            if let Err(err) = check_markup(data, call) {
                failures.push(err);
            }
        }
        if std::env::var("SMOKE_DUMP").is_ok() {
            if let Some(markup) = last_edit_markup(&calls) {
                let text = calls
                    .iter()
                    .rev()
                    .find(|c| c.method == "editMessageText")
                    .and_then(|c| c.params.get("text"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                println!("== {data}\n{text}\n-- {markup}");
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} dynamic admin callback(s) broke:\n{}",
        failures.len(),
        failures.join("\n")
    );

    // The screens must be built from the editable LAYOUT, not the old
    // hardcoded keyboards: rename one button and replay the screen.
    buttons::mutate(&db, |layout| {
        let menu = buttons::find_menu_mut(layout, "admin_emoji").expect("admin_emoji");
        let button = menu
            .buttons
            .iter_mut()
            .find(|b| b.key == "adm_pe_auto")
            .expect("adm_pe_auto");
        button.en = "SMOKE AUTO EMOJI".into();
    });
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(OWNER, "adm:pe")).await;
    let markup = last_edit_markup(&fake.since(before)).expect("emoji screen markup");
    assert!(
        markup.to_string().contains("SMOKE AUTO EMOJI"),
        "emoji screen ignored the LAYOUT label: {markup}"
    );

    // An emptied sub-menu must stay empty instead of resurrecting the old
    // hardcoded keyboard.
    buttons::mutate(&db, |layout| {
        let menu = buttons::find_menu_mut(layout, "admin_stats").expect("admin_stats");
        for button in &mut menu.buttons {
            button.enabled = false;
        }
    });
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(OWNER, "adm:stats")).await;
    let markup = last_edit_markup(&fake.since(before)).expect("stats screen markup");
    assert_eq!(
        markup,
        json!({"inline_keyboard": []}),
        "disabled stats buttons fell back to a hardcoded keyboard"
    );

    // Deleting with an unknown id must still land on the number list, not the
    // admin home screen.
    app.db
        .add_phone_number("WhatsApp", "Afghanistan", "+93700000099");
    let before = fake.len();
    telegram::handle_update(
        app.clone(),
        callback_update(OWNER, "adm:num_del:does-not-exist"),
    )
    .await;
    let text = last_edit_text(&fake.since(before));
    assert!(
        text.contains("Available numbers"),
        "an unknown num_del id did not show the number list: {text}"
    );

    // Accounts without a stored language must be labelled, not shown as "-".
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(OWNER, "adm:stats")).await;
    let text = last_edit_text(&fake.since(before));
    assert!(
        text.contains("Not set ("),
        "stats did not label users without a language: {text}"
    );
    assert!(
        !text.contains("Languages: -:"),
        "stats still shows a dash instead of a language name: {text}"
    );

    // A user can hand a number back to stock, and the released number becomes
    // assignable again while the new keyboard still renders valid buttons.
    let user = 4242;
    db.set_setting("maintenance", "0");
    db.touch_user(user, "Holder", "holder", None);
    db.set_lang(user, "en");
    db.set_setting("active_services", "WhatsApp");
    db.set_number_ttl_minutes(15);
    db.add_phone_number("WhatsApp", "Afghanistan", "+93700000123");
    let number_id = db
        .list_available_numbers(None, None, None)
        .last()
        .map(|n| n.id)
        .expect("number to release");
    assert!(db.assign_phone_number(number_id, user));
    let before = fake.len();
    telegram::handle_update(
        app.clone(),
        callback_update(user, &format!("number:release:{number_id}")),
    )
    .await;
    let calls = fake.since(before);
    assert!(
        calls.iter().any(|c| c.method == "answerCallbackQuery"),
        "release did not acknowledge the tap: {calls:?}"
    );
    assert!(
        db.get_phone_number(number_id)
            .map(|n| n.status == "available")
            .unwrap_or(false),
        "the released number did not return to stock: {:?} / {calls:?}",
        db.get_phone_number(number_id)
    );
    // Callback replies edit the tapped message instead of sending a new one.
    let reply = calls
        .iter()
        .find(|c| c.method == "editMessageText")
        .expect("release confirmation message");
    let text = reply
        .params
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        text.contains("released"),
        "release confirmation is missing: {text}"
    );

    // The assigned-numbers screen must show the lifecycle hint and one
    // release button per number that Telegram accepts.
    let mut session = app.session(user);
    session.selected_service = "WhatsApp".into();
    session.selected_country = "Afghanistan".into();
    app.save_session(user, session);
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(user, "number:get:0")).await;
    let calls = fake.since(before);
    let assigned = calls
        .iter()
        .find(|c| c.method == "editMessageText")
        .expect("assigned numbers screen");
    check_markup("number:get", assigned).expect("valid assigned-numbers keyboard");
    let text = assigned
        .params
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    assert!(
        text.contains("after about 15 min"),
        "the assigned screen is missing the expiry hint: {text}"
    );
    let markup = assigned
        .params
        .get("reply_markup")
        .cloned()
        .unwrap_or_default();
    assert!(
        markup.to_string().contains("number:release:"),
        "the assigned screen has no release button: {markup}"
    );
    db.set_number_ttl_minutes(20);

    // Mutating admin actions are recorded and the audit screen shows them.
    let before = fake.len();
    telegram::handle_update(app.clone(), callback_update(OWNER, "adm:audit")).await;
    let text = last_edit_text(&fake.since(before));
    assert!(
        text.contains("Audit log"),
        "the audit screen has no title: {text}"
    );
    assert!(
        text.contains("adm:num_ttl"),
        "the audit screen lost an earlier admin action: {text}"
    );

    // Wizard state must survive losing the in-memory session cache, otherwise
    // a restart drops an admin halfway through adding numbers.
    let mut session = app.session(user);
    session.state = Some("num_add_number".into());
    session.selected_service = "WhatsApp".into();
    session.num_add_country = Some("Afghanistan".into());
    app.save_session(user, session);
    app.sessions.lock().unwrap().clear();
    let restored = app.session(user);
    assert_eq!(restored.state.as_deref(), Some("num_add_number"));
    assert_eq!(restored.selected_service, "WhatsApp");
    assert_eq!(restored.num_add_country.as_deref(), Some("Afghanistan"));
    app.clear_session(user);
    assert!(
        app.db.load_user_session(user).is_none(),
        "clearing a session left it in the database"
    );

    // A regular user cannot spam inline callbacks: presses past the per-user
    // window cap are dropped, with one alert asking them to slow down instead
    // of an answer for every refused tap.
    let spammer = 4242;
    db.touch_user(spammer, "Spam", "spam", None);
    db.set_lang(spammer, "en");
    let before = fake.len();
    for _ in 0..40 {
        telegram::handle_update(app.clone(), callback_update(spammer, "bm:open:main")).await;
    }
    let spam = fake.since(before);
    let edits = spam
        .iter()
        .filter(|c| c.method == "editMessageText")
        .count();
    let alerts = spam
        .iter()
        .filter(|c| {
            c.method == "answerCallbackQuery"
                && c.params.get("show_alert").and_then(|v| v.as_bool()) == Some(true)
        })
        .count();
    assert!(
        edits <= 20,
        "callback spam was not rate limited to the window cap: {edits} edits"
    );
    assert_eq!(
        alerts, 1,
        "spam was refused with {alerts} alerts instead of exactly one"
    );

    // A regular user cannot spam ordinary messages/commands either: messages
    // past the per-user window cap are dropped, with one warning instead of a
    // reply for every refused message.
    let msg_spammer = 4243;
    db.touch_user(msg_spammer, "MsgSpam", "msgspam", None);
    db.set_lang(msg_spammer, "en");
    let before = fake.len();
    for _ in 0..40 {
        telegram::handle_update(
            app.clone(),
            json!({
                "update_id": 9000,
                "message": {
                    "message_id": 300,
                    "date": 0,
                    "chat": {"id": msg_spammer, "type": "private"},
                    "from": {"id": msg_spammer, "is_bot": false, "first_name": "MsgSpam", "username": "msgspam", "language_code": "en"},
                    "text": "/start"
                }
            }),
        )
        .await;
    }
    let msg_spam = fake.since(before);
    let replies = msg_spam
        .iter()
        .filter(|c| c.method == "sendMessage")
        .count();
    assert!(
        replies <= 21,
        "message spam was not rate limited to the window cap: {replies} replies"
    );

    println!(
        "replayed {} admin callbacks against the fake Telegram API ({} calls)",
        callbacks.len(),
        fake.len()
    );
    server.abort();
}
