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
fn end_user_keyboards_read_the_layout_and_keep_callbacks() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    for id in ["url_link", "mini_app", "number_nav"] {
        let menu = buttons::find_menu(id).unwrap_or_else(|| panic!("missing menu {id}"));
        assert!(menu.builtin, "{id} must be a built-in menu");
        assert!(!menu.buttons.is_empty(), "{id} has no buttons");
    }

    // The support/about link keyboard takes its label and URL from the layout.
    let markup = proprob::keyboards::url_keyboard(Some("en"), "https://t.me/support");
    let text = markup.to_string();
    assert!(text.contains("https://t.me/support"), "{text}");
    assert!(text.contains("OPEN LINK"), "{text}");

    // The Mini App button stays a web_app button fed from the layout.
    let markup = buttons::render_inline(
        "mini_app",
        Some("en"),
        false,
        false,
        &[("url", "https://app.example/".to_string())],
    )
    .expect("mini app markup");
    let text = markup.to_string();
    assert!(text.contains("web_app"), "{text}");
    assert!(text.contains("https://app.example/"), "{text}");

    // Pagination keeps the same callbacks and receives the page numbers.
    let items: Vec<String> = (0..25).map(|i| format!("service{i}")).collect();
    let markup =
        proprob::keyboards::number_choice_keyboard(&items, "service", 1, 20, Some("en"), None);
    let text = markup.to_string();
    assert!(text.contains("number:service_page:0"), "{text}");
    assert!(text.contains("number:service_page:1"), "{text}");
    // Page 1 is the last page, so there is no forward button.
    assert!(!text.contains("number:service_page:2"), "{text}");

    // Disabling a navigation button hides it without breaking the row.
    buttons::mutate(&db, |layout| {
        let menu = layout
            .menus
            .iter_mut()
            .find(|m| m.id == "number_nav")
            .expect("number_nav");
        for button in &mut menu.buttons {
            if button.key == "num_prev" {
                button.enabled = false;
            }
        }
    });
    let markup =
        proprob::keyboards::number_choice_keyboard(&items, "service", 1, 20, Some("en"), None);
    let text = markup.to_string();
    assert!(!text.contains("number:service_page:0"), "{text}");
    assert!(text.contains("number:service_page:1"), "{text}");

    // A service list row can be restyled by adding a matching button.
    buttons::mutate(&db, |layout| {
        let menu = layout
            .menus
            .iter_mut()
            .find(|m| m.id == "admin_number_add")
            .expect("admin_number_add");
        menu.buttons.push(Button {
            key: "svc_whatsapp".into(),
            en: "WA CUSTOM".into(),
            dr: "واتس‌اپ ویژه".into(),
            fa: "واتس‌اپ ویژه".into(),
            emoji: String::new(),
            emoji_id: String::new(),
            style: "danger".into(),
            action: "callback".into(),
            value: "adm:num_service:WhatsApp".into(),
            enabled: true,
            admin_only: false,
            owner_only: false,
            full: true,
            custom: true,
        });
    });
    let services = vec!["WhatsApp".to_string(), "Telegram".to_string()];
    let markup = proprob::keyboards::number_service_keyboard(&services);
    let text = markup.to_string();
    assert!(text.contains("WA CUSTOM"), "{text}");
    assert!(text.contains("adm:num_service:WhatsApp"), "{text}");
    assert!(text.contains("adm:num_service:Telegram"), "{text}");
    assert!(text.contains("adm:service_add"), "{text}");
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
            fa: "زیرمنو".into(),
            kind: "inline".into(),
            parent: "main".into(),
            builtin: false,
            buttons: vec![
                Button {
                    key: "sub_link".into(),
                    en: "COPY".into(),
                    dr: "کاپی".into(),
                    fa: "کپی".into(),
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
                    fa: "اصلی".into(),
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

/// The admin editor must draw the menu the way the bot does: full-width
/// buttons alone on their row, the others two per row, each one opening its
/// own `bm:btn` editor callback.
#[test]
fn editor_preview_uses_the_real_keyboard_layout() {
    fn sample(key: &str, en: &str, full: bool, enabled: bool) -> Button {
        Button {
            key: key.into(),
            en: en.into(),
            dr: en.into(),
            fa: en.into(),
            emoji: String::new(),
            emoji_id: String::new(),
            style: String::new(),
            action: "callback".into(),
            value: "adm:home".into(),
            enabled,
            admin_only: false,
            owner_only: false,
            full,
            custom: false,
        }
    }
    let menu = Menu {
        id: "preview".into(),
        en: "Preview".into(),
        dr: "پیش‌نمایش".into(),
        fa: "پیش‌نمایش".into(),
        kind: "inline".into(),
        parent: String::new(),
        builtin: false,
        buttons: vec![
            sample("one", "FIRST", true, true),
            sample("two", "SECOND", false, true),
            sample("three", "THIRD", false, false),
            sample("four", "FOURTH", false, true),
        ],
    };
    let rows = buttons::editor_preview_rows(&menu, Some("en"));
    assert_eq!(rows.len(), 3, "full row, a pair, then the last one");
    assert_eq!(rows[0].len(), 1);
    assert_eq!(rows[1].len(), 2);
    assert_eq!(rows[2].len(), 1);
    assert!(rows[0][0]["text"].as_str().unwrap().contains("1. FIRST"));
    assert_eq!(rows[1][0]["callback_data"], "bm:btn:preview:1");
    assert_eq!(rows[1][1]["callback_data"], "bm:btn:preview:2");
    assert!(rows[1][1]["text"].as_str().unwrap().contains('⚪'));
    assert_eq!(rows[2][0]["callback_data"], "bm:btn:preview:3");
}

#[test]
fn unfinished_features_are_never_rendered_as_buttons() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    let mut placeholder = Button {
        key: "menu_2fa".into(),
        en: "CHECKER".into(),
        dr: "بررسی‌کننده".into(),
        fa: "بررسی‌کننده".into(),
        action: "text".into(),
        value: "menu_2fa".into(),
        enabled: true,
        full: true,
        ..Button {
            key: String::new(),
            en: String::new(),
            dr: String::new(),
            fa: String::new(),
            emoji: String::new(),
            emoji_id: String::new(),
            style: String::new(),
            action: String::new(),
            value: String::new(),
            enabled: true,
            admin_only: false,
            owner_only: false,
            full: true,
            custom: false,
        }
    };
    assert!(buttons::placeholder(&placeholder));
    placeholder.value = "menu_numbers".into();
    assert!(!buttons::placeholder(&placeholder));

    let main = buttons::render_inline("main", None, false, false, &[]).expect("main menu");
    let rendered = main.to_string();
    assert!(
        !rendered.contains("bm:text:menu_2fa"),
        "mock button rendered: {rendered}"
    );
    assert!(
        !rendered.contains("CHECKER"),
        "mock label rendered: {rendered}"
    );
    assert!(
        rendered.contains("menu_app"),
        "mini app button missing: {rendered}"
    );
}

#[test]
fn mini_app_editor_saves_a_valid_layout_and_rejects_broken_ones() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    let mut layout = serde_json::to_value(buttons::snapshot()).expect("layout json");
    let menus = layout["menus"].as_array_mut().expect("menus");
    let main = menus
        .iter_mut()
        .find(|m| m["id"] == "main")
        .expect("main menu");
    let button = main["buttons"]
        .as_array_mut()
        .expect("buttons")
        .iter_mut()
        .find(|b| b["key"] == "menu_numbers")
        .expect("numbers button");
    button["en"] = serde_json::json!("GET NUMBER");

    let saved = buttons::replace_layout(&db, &layout).expect("valid layout saves");
    assert!(saved > 0);
    let stored: buttons::Layout =
        serde_json::from_str(&db.get_setting(buttons::SETTING_KEY, "")).expect("stored layout");
    let main = stored.menus.iter().find(|m| m.id == "main").expect("main");
    let button = main
        .buttons
        .iter()
        .find(|b| b.key == "menu_numbers")
        .expect("numbers");
    assert_eq!(button.en, "GET NUMBER");
    // The editor cannot take ownership of the built-in flag.
    assert!(main.builtin);

    // Callback data with spaces, unknown actions, duplicate keys and menu loops
    // are all refused before anything is written.
    fn button_mut<'a>(layout: &'a mut serde_json::Value, key: &str) -> &'a mut serde_json::Value {
        for menu in layout["menus"].as_array_mut().expect("menus") {
            for button in menu["buttons"].as_array_mut().expect("buttons") {
                if button["key"] == key {
                    return button;
                }
            }
        }
        panic!("missing button {key}");
    }

    let mut broken = serde_json::to_value(buttons::snapshot()).expect("json");
    button_mut(&mut broken, "adm_stats")["value"] = serde_json::json!("adm:two words");
    assert!(buttons::replace_layout(&db, &broken).is_err());

    let mut broken = serde_json::to_value(buttons::snapshot()).expect("json");
    button_mut(&mut broken, "adm_stats")["action"] = serde_json::json!("teleport");
    assert!(buttons::replace_layout(&db, &broken).is_err());

    let mut broken = serde_json::to_value(buttons::snapshot()).expect("json");
    let duplicate = button_mut(&mut broken, "menu_numbers").clone();
    for menu in broken["menus"].as_array_mut().expect("menus") {
        let buttons = menu["buttons"].as_array_mut().expect("buttons");
        if buttons.iter().any(|b| b["key"] == "menu_numbers") {
            buttons.push(duplicate);
            break;
        }
    }
    assert!(buttons::replace_layout(&db, &broken).is_err());

    let mut broken = serde_json::to_value(buttons::snapshot()).expect("json");
    for menu in broken["menus"].as_array_mut().expect("menus") {
        if menu["id"] == "main" {
            menu["parent"] = serde_json::json!("main");
        }
    }
    assert!(buttons::replace_layout(&db, &broken).is_err());

    let mut broken = serde_json::to_value(buttons::snapshot()).expect("json");
    button_mut(&mut broken, "adm_stats")["action"] = serde_json::json!("url");
    button_mut(&mut broken, "adm_stats")["value"] = serde_json::json!("http://insecure");
    assert!(buttons::replace_layout(&db, &broken).is_err());

    // A rejected save leaves the previously stored layout untouched.
    let stored: buttons::Layout =
        serde_json::from_str(&db.get_setting(buttons::SETTING_KEY, "")).expect("stored layout");
    let main = stored.menus.iter().find(|m| m.id == "main").expect("main");
    assert_eq!(
        main.buttons
            .iter()
            .find(|b| b.key == "menu_numbers")
            .expect("numbers")
            .en,
        "GET NUMBER"
    );
}

#[test]
fn mini_app_editor_cannot_remove_a_builtin_menu() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("builtins.db")).expect("open db");
    buttons::init(&db);

    let before = db.get_setting(buttons::SETTING_KEY, "");
    let mut layout = serde_json::to_value(buttons::snapshot()).expect("layout json");
    layout["menus"]
        .as_array_mut()
        .expect("menus")
        .retain(|menu| menu["id"] != "admin_home");

    let error =
        buttons::replace_layout(&db, &layout).expect_err("built-in admin menu cannot be removed");
    assert!(
        error.contains("Built-in menu admin_home cannot be deleted."),
        "{error}"
    );
    assert_eq!(
        db.get_setting(buttons::SETTING_KEY, ""),
        before,
        "rejected layout must not change persisted settings"
    );
    assert!(
        buttons::find_menu("admin_home").is_some(),
        "rejected layout must not change the in-memory layout"
    );
}

#[test]
fn reply_menus_reject_non_text_actions_without_changing_the_layout() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("reply-actions.db")).expect("open db");
    buttons::init(&db);

    let before_db = db.get_setting(buttons::SETTING_KEY, "");
    let before_layout = buttons::snapshot();

    let error = buttons::try_mutate(&db, |layout| {
        let main = layout
            .menus
            .iter_mut()
            .find(|menu| menu.id == "main")
            .expect("main menu");
        main.kind = "reply".into();
        main.buttons[0].action = "callback".into();
        main.buttons[0].value = "adm:home".into();
    })
    .expect_err("reply keyboard cannot execute callback actions");

    assert!(
        error.contains("Reply menu main can only contain text/menu actions"),
        "{error}"
    );
    assert_eq!(db.get_setting(buttons::SETTING_KEY, ""), before_db);
    let after_layout = buttons::snapshot();
    let main = after_layout
        .menus
        .iter()
        .find(|menu| menu.id == "main")
        .expect("main menu remains");
    assert_eq!(main.kind, "inline");
    assert_eq!(
        serde_json::to_value(after_layout).unwrap(),
        serde_json::to_value(before_layout).unwrap()
    );
}

#[test]
fn text_actions_must_resolve_to_a_real_handler_or_menu() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("text-actions.db")).expect("open db");
    buttons::init(&db);

    let mut layout = serde_json::to_value(buttons::snapshot()).expect("layout json");
    let main = layout["menus"]
        .as_array_mut()
        .expect("menus")
        .iter_mut()
        .find(|menu| menu["id"] == "main")
        .expect("main menu");
    main["buttons"][0]["value"] = serde_json::json!("not_a_registered_action");

    let error = buttons::replace_layout(&db, &layout).expect_err("unknown action must be rejected");
    assert!(error.contains("has no registered text action"), "{error}");
}

#[test]
fn callback_text_actions_respect_enabled_admin_and_owner_visibility() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("button-roles.db")).expect("open db");
    buttons::init(&db);

    let mut layout = buttons::snapshot();
    let main = layout
        .menus
        .iter_mut()
        .find(|menu| menu.id == "main")
        .expect("main menu");
    let button = main
        .buttons
        .iter_mut()
        .find(|button| button.key == "menu_admin")
        .expect("admin button");
    assert!(!buttons::actionable(button, false, false));
    assert!(buttons::actionable(button, true, false));

    button.owner_only = true;
    assert!(!buttons::actionable(button, true, false));
    assert!(buttons::actionable(button, true, true));

    button.enabled = false;
    assert!(!buttons::actionable(button, true, true));
}

#[test]
fn reply_text_resolution_respects_admin_and_owner_roles() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("reply-roles.db")).expect("open db");
    buttons::init(&db);

    buttons::mutate(&db, |layout| {
        let main = layout
            .menus
            .iter_mut()
            .find(|menu| menu.id == "main")
            .expect("main menu");
        let admin_button = main
            .buttons
            .iter_mut()
            .find(|button| button.key == "menu_admin")
            .expect("admin button");
        admin_button.owner_only = true;
        admin_button.en = "OWNER ONLY TEST ACTION".into();
        admin_button.dr = "اقدام آزمایشی مالک".into();
    });

    let admin_label = buttons::find_button("menu_admin")
        .map(|button| buttons::label(&button, Some("en")))
        .expect("admin button label");
    assert!(
        buttons::resolve_text(&admin_label, Some("en"), true, false).is_none(),
        "an admin without owner role must not resolve an owner-only reply action"
    );
    assert!(
        buttons::resolve_text(&admin_label, Some("en"), true, true).is_some(),
        "the owner may resolve the owner-only reply action"
    );

    buttons::mutate(&db, |layout| {
        let main = layout
            .menus
            .iter_mut()
            .find(|menu| menu.id == "main")
            .expect("main menu");
        let admin_button = main
            .buttons
            .iter_mut()
            .find(|button| button.key == "menu_admin")
            .expect("admin button");
        admin_button.enabled = false;
    });
    assert!(
        buttons::resolve_text(&admin_label, Some("en"), true, true).is_none(),
        "a disabled reply action must never resolve"
    );
}

#[test]
fn failed_layout_database_write_does_not_update_memory() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("layout-write-failure.db")).expect("open db");
    buttons::init(&db);

    let before_db = db.get_setting(buttons::SETTING_KEY, "");
    let before_layout = serde_json::to_value(buttons::snapshot()).expect("layout json");
    db.raw_exec(
        "CREATE TRIGGER reject_button_layout_insert
         BEFORE INSERT ON settings
         WHEN NEW.key='button_layout_v1'
         BEGIN
             SELECT RAISE(ABORT, 'forced layout insert failure');
         END;",
    );
    db.raw_exec(
        "CREATE TRIGGER reject_button_layout_update
         BEFORE UPDATE ON settings
         WHEN OLD.key='button_layout_v1'
         BEGIN
             SELECT RAISE(ABORT, 'forced layout update failure');
         END;",
    );

    let mut candidate = buttons::snapshot();
    let main = candidate
        .menus
        .iter_mut()
        .find(|menu| menu.id == "main")
        .expect("main menu");
    main.en = "A new title that must not become visible".into();
    let value = serde_json::to_value(candidate).expect("candidate json");

    let error = buttons::replace_layout(&db, &value)
        .expect_err("failed durable write must reject layout replacement");
    assert!(
        error.contains("Cannot persist setting button_layout_v1"),
        "{error}"
    );
    assert_eq!(db.get_setting(buttons::SETTING_KEY, ""), before_db);
    assert_eq!(
        serde_json::to_value(buttons::snapshot()).expect("layout json after failure"),
        before_layout,
        "memory must not change when persistent storage rejects the write"
    );
}

#[test]
fn default_callback_targets_are_registered_and_unknown_targets_are_rejected() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("callback-targets.db")).expect("open db");
    buttons::init(&db);

    let mut layout = serde_json::to_value(buttons::snapshot()).expect("serialize layout");
    buttons::replace_layout(&db, &layout).expect("all built-in callback targets are registered");

    let menus = layout["menus"].as_array_mut().expect("menus");
    let main = menus
        .iter_mut()
        .find(|menu| menu["id"] == "main")
        .expect("main menu");
    main["buttons"]
        .as_array_mut()
        .expect("buttons")
        .push(serde_json::json!({
            "key": "unknown_callback",
            "en": "Unknown callback",
            "dr": "کال‌بک نامعلوم",
            "action": "callback",
            "value": "adm:not_a_real_action",
            "enabled": true,
            "admin_only": false,
            "owner_only": false,
            "full": true
        }));
    let error =
        buttons::replace_layout(&db, &layout).expect_err("unknown callback must be rejected");
    assert!(error.contains("no registered callback target"), "{error}");
}

#[test]
fn non_owner_cannot_change_button_access_roles_through_layout_api() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("button-role-policy.db")).expect("open db");
    buttons::init(&db);

    let mut layout = serde_json::to_value(buttons::snapshot()).expect("serialize layout");
    let mut changed = false;
    for menu in layout["menus"].as_array_mut().expect("menus") {
        if let Some(buttons) = menu["buttons"].as_array_mut() {
            if let Some(button) = buttons
                .iter_mut()
                .find(|button| button["key"] == "adm_api_keys")
            {
                button["owner_only"] = serde_json::json!(false);
                changed = true;
                break;
            }
        }
    }
    assert!(changed, "owner-only API key button must exist");

    let error = buttons::replace_layout_with_role_policy(&db, &layout, false)
        .expect_err("non-owner must not weaken owner-only role");
    assert!(error.contains("Only the platform owner"), "{error}");
    assert!(
        buttons::find_button("adm_api_keys")
            .expect("button")
            .owner_only,
        "rejected role changes must not alter in-memory layout"
    );

    buttons::replace_layout_with_role_policy(&db, &layout, true)
        .expect("owner can change button roles");
    assert!(
        !buttons::find_button("adm_api_keys")
            .expect("button")
            .owner_only,
        "owner role change should persist"
    );
}

#[test]
fn non_admin_cannot_open_admin_menus_through_menu_callbacks() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("admin-menu-guard.db")).expect("open db");
    buttons::init(&db);

    assert!(
        buttons::menu_view("admin_home", Some("en"), false, false).is_none(),
        "non-admin users must not open admin menus through bm:open callbacks"
    );
    assert!(
        buttons::menu_view("admin_home", Some("en"), true, false).is_some(),
        "admins must retain access to the admin menu"
    );
    assert!(
        buttons::menu_view("main", Some("en"), false, false).is_some(),
        "normal user menus must remain accessible"
    );
}

#[test]
fn main_menu_migration_preserves_admin_created_custom_buttons() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    buttons::mutate(&db, |layout| {
        let main = layout
            .menus
            .iter_mut()
            .find(|menu| menu.id == "main")
            .expect("main menu");
        let mut custom = main.buttons[0].clone();
        custom.key = "custom_main_action".into();
        custom.en = "CUSTOM ACTION".into();
        custom.dr = "عمل سفارشی".into();
        custom.fa = "عمل سفارشی".into();
        custom.action = "url".into();
        custom.value = "https://example.com/custom-action".into();
        custom.custom = true;
        main.buttons.push(custom);
    });

    // Simulate an installation that has not yet run the v2 layout migration.
    db.set_setting("button_layout_i18n_v2", "0");
    buttons::init(&db);

    let main = buttons::find_menu("main").expect("main menu");
    let custom = main
        .buttons
        .iter()
        .find(|button| button.key == "custom_main_action")
        .expect("custom main-menu button must survive migration");
    assert_eq!(custom.en, "CUSTOM ACTION");
    assert_eq!(custom.value, "https://example.com/custom-action");
    assert!(custom.custom);
}
