use proprob::buttons::{self, Button, Menu};
use proprob::db::Db;

/// The layout is process-wide, so tests that re-initialise it must not run
/// concurrently.
static LAYOUT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn admin_sub_menus_are_editable_and_keep_callbacks() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    for id in [
        "admin_stats",
        "admin_broadcast",
        "admin_channels",
        "admin_admins",
        "admin_services",
        "admin_countries",
        "admin_provider",
        "admin_provider_pending",
        "admin_provider_result",
        "admin_provider_review",
        "admin_numbers",
        "admin_number_add",
        "admin_number_country",
        "admin_otp_settings",
        "admin_api_keys",
        "admin_points",
        "admin_emoji",
        "admin_emoji_back",
        "admin_emoji_reset",
    ] {
        let menu = buttons::find_menu(id).unwrap_or_else(|| panic!("missing menu {id}"));
        assert!(menu.builtin, "{id} must be a built-in menu");
        assert!(!menu.buttons.is_empty(), "{id} has no buttons");
    }

    // Renaming a sub-menu button from the editor keeps its callback and fills
    // the same placeholders the hardcoded keyboard used.
    buttons::mutate(&db, |layout| {
        let menu = layout
            .menus
            .iter_mut()
            .find(|m| m.id == "admin_emoji")
            .expect("admin_emoji");
        let button = menu
            .buttons
            .iter_mut()
            .find(|b| b.key == "adm_pe_toggle")
            .expect("toggle");
        button.en = "Emoji state: {state}".into();
        button.dr = "وضعیت ایموجی: {state}".into();
    });
    let markup = buttons::sub_markup(
        "admin_emoji",
        Some("en"),
        true,
        &[("state", "ON 🟢".to_string())],
        serde_json::json!({"inline_keyboard": []}),
    );
    let text = markup.to_string();
    assert!(text.contains("Emoji state: ON 🟢"), "{text}");
    assert!(text.contains("adm:pe_toggle"), "{text}");

    // A sub-menu with a dynamic value keeps its argument after templating.
    let review = buttons::sub_rows(
        "admin_provider_review",
        None,
        true,
        &[("id", "42".to_string())],
        Vec::new(),
    );
    let text = serde_json::json!(review).to_string();
    assert!(text.contains("adm:provider_reject:42"), "{text}");
    assert!(text.contains("adm:provider_pending"), "{text}");

    // An existing sub-menu whose buttons are all disabled renders empty instead
    // of silently bringing the old hardcoded keyboard back.
    buttons::mutate(&db, |layout| {
        let menu = layout
            .menus
            .iter_mut()
            .find(|m| m.id == "admin_stats")
            .expect("admin_stats");
        for button in &mut menu.buttons {
            button.enabled = false;
        }
    });
    let fallback = serde_json::json!({
        "inline_keyboard": [[{"text": "FALLBACK", "callback_data": "adm:home"}]]
    });
    assert_eq!(
        buttons::sub_markup("admin_stats", None, true, &[], fallback.clone()),
        serde_json::json!({"inline_keyboard": []})
    );
    // Only a menu that is missing from the layout falls back.
    assert_eq!(
        buttons::sub_markup("missing_admin_menu", None, true, &[], fallback.clone()),
        fallback
    );
}

#[test]
fn layout_edits_persist_and_custom_menus_render() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    // Existing persisted built-ins are upgraded to inline navigation.
    assert_eq!(buttons::find_menu("main").unwrap().kind, "inline");
    assert_eq!(buttons::find_menu("wallet").unwrap().kind, "inline");
    let refer = buttons::render_inline("refer", Some("en"), false, false, &[])
        .expect("referral inline keyboard");
    assert!(refer.to_string().contains("bm:open:main"));

    buttons::mutate(&db, |layout| {
        let main = layout
            .menus
            .iter_mut()
            .find(|menu| menu.id == "main")
            .expect("main menu");
        main.buttons[0].en = "CUSTOM NUMBER".into();
        main.buttons[0].style = "danger".into();
        layout.menus.push(Menu {
            id: "sub".into(),
            en: "Sub menu".into(),
            dr: "زیرمنو".into(),
            kind: "inline".into(),
            parent: "main".into(),
            builtin: false,
            buttons: vec![
                Button {
                    key: "sub_link".into(),
                    en: "COPY".into(),
                    dr: "کاپی".into(),
                    emoji: String::new(),
                    emoji_id: String::new(),
                    style: "success".into(),
                    action: "copy".into(),
                    value: "{link}".into(),
                    enabled: true,
                    admin_only: false,
                    owner_only: false,
                    full: true,
                    custom: true,
                },
                Button {
                    key: "sub_open".into(),
                    en: "MAIN".into(),
                    dr: "اصلی".into(),
                    emoji: String::new(),
                    emoji_id: String::new(),
                    style: String::new(),
                    action: "callback".into(),
                    value: "menu:main".into(),
                    enabled: true,
                    admin_only: false,
                    owner_only: false,
                    full: true,
                    custom: true,
                },
            ],
        });
    });

    // A new start reloads the persisted JSON, exactly like a restart.
    buttons::init(&db);
    let main = buttons::find_menu("main").expect("persisted main menu");
    assert_eq!(main.buttons[0].en, "CUSTOM NUMBER");
    assert_eq!(main.buttons[0].style, "danger");
    let reply = buttons::render_reply("main", Some("en"), false, false).expect("reply markup");
    assert!(reply.to_string().contains("CUSTOM NUMBER"));

    let sub = buttons::find_menu("sub").expect("custom menu");
    assert_eq!(sub.parent, "main");
    let inline = buttons::render_inline(
        "sub",
        Some("en"),
        false,
        false,
        &[("link", "https://t.me/example".into())],
    )
    .expect("inline markup");
    let text = inline.to_string();
    assert!(text.contains("https://t.me/example"));
    assert!(text.contains("bm:open:main"));
    assert!(buttons::menu_view("sub", Some("en"), false, false).is_some());
}
