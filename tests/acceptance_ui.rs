use proprob::buttons;
use proprob::db::Db;
use proprob::i18n;

static LAYOUT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn main_menu_is_clean_and_profile_owns_buy_coins_and_invite() {
    let _guard = LAYOUT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

    let main = buttons::render_inline("main", Some("en"), false, false, &[])
        .expect("main menu")
        .to_string();
    assert!(main.contains("menu_numbers"), "{main}");
    assert!(main.contains("menu_profile"), "{main}");
    // Buy Coins and Invite Friends were moved out of the start menu.
    assert!(!main.contains("bm:text:menu_points"), "{main}");
    assert!(!main.contains("bm:text:menu_invite"), "{main}");
    assert!(!main.contains("bm:text:menu_traffic"), "{main}");

    let profile = buttons::render_inline("profile", Some("en"), false, false, &[])
        .expect("profile keyboard")
        .to_string();
    assert!(profile.contains("bm:text:menu_points"), "{profile}");
    assert!(profile.contains("bm:text:menu_invite"), "{profile}");
    assert!(profile.contains("bm:text:menu_wallet_back"), "{profile}");

    // The referral keyboard still uses the existing copy + back callbacks.
    let refer = buttons::render_inline("refer", Some("en"), false, false, &[])
        .expect("refer keyboard")
        .to_string();
    assert!(refer.contains("copy_text"), "{refer}");
    assert!(refer.contains("bm:open:main"), "{refer}");

    // Every user-facing menu renders complete labels in all three languages.
    let en_keyboard = buttons::render_inline("main", Some("en"), false, false, &[])
        .expect("english main menu")
        .to_string();
    for lang in ["dr", "fa"] {
        let keyboard = buttons::render_inline("main", Some(lang), false, false, &[])
            .expect("localized main menu")
            .to_string();
        assert!(keyboard.contains("menu_profile"), "{lang}: {keyboard}");
        assert_ne!(keyboard, en_keyboard, "{lang} menu still uses English");
        for key in ["menu_numbers", "menu_profile", "menu_language"] {
            let label = i18n::t(Some(lang), key);
            assert!(!label.is_empty(), "{lang} {key}");
            assert!(
                !i18n::t(Some("en"), key).is_empty(),
                "{lang} {key} missing English fallback"
            );
            assert!(
                !keyboard.contains(&format!("\"text\":\"{}\"", i18n::t(Some("en"), key))),
                "{lang} leaked an English label for {key}: {keyboard}"
            );
        }
    }
}

#[test]
fn all_three_languages_are_independent_and_fall_back_safely() {
    let names: Vec<&str> = i18n::LANGUAGE_NAMES.iter().map(|(code, _)| *code).collect();
    assert_eq!(names, vec!["en", "dr", "fa"]);

    assert_eq!(i18n::norm_lang(Some("fa")), "fa");
    assert_eq!(i18n::norm_lang(Some("fa-IR")), "fa");
    assert_eq!(i18n::norm_lang(Some("dr")), "dr");
    assert_eq!(i18n::norm_lang(Some("en")), "en");
    assert_eq!(i18n::norm_lang(Some("xx")), "en");
    assert_eq!(i18n::norm_lang(None), "en");

    let en = i18n::t(Some("en"), "menu_invite");
    let dr = i18n::t(Some("dr"), "menu_invite");
    let fa = i18n::t(Some("fa"), "menu_invite");
    assert!(en.to_ascii_uppercase().contains("INVITE"), "{en}");
    assert!(dr.contains("دعوت"), "{dr}");
    assert!(fa.contains("دعوت"), "{fa}");
    assert_ne!(dr, en);
    assert_ne!(fa, en);

    // Callback responses, wallet, referral and error texts exist in each language.
    for key in [
        "lang_changed",
        "profile",
        "points",
        "refer_card",
        "invite",
        "daily_claim_success",
        "send_points_success",
        "new_referral",
        "no_numbers",
        "unknown",
        "mini_app_open_text",
    ] {
        let en = i18n::t(Some("en"), key);
        let dr = i18n::t(Some("dr"), key);
        let fa = i18n::t(Some("fa"), key);
        assert!(!en.is_empty() && !dr.is_empty() && !fa.is_empty(), "{key}");
        assert_ne!(dr, en, "{key} Dari matches English");
        assert_ne!(fa, en, "{key} Persian matches English");
    }

    // Shared admin and number screens stay fully localized and compact.
    for key in [
        "admin_title",
        "admin_users",
        "admin_active",
        "admin_maintenance",
        "admin_select",
    ] {
        let en = i18n::t(Some("en"), key);
        let dr = i18n::t(Some("dr"), key);
        let fa = i18n::t(Some("fa"), key);
        assert!(!en.is_empty() && !dr.is_empty() && !fa.is_empty(), "{key}");
        assert_ne!(dr, en, "{key} Dari matches English");
        assert_ne!(fa, en, "{key} Persian matches English");
    }
    assert!(i18n::t(Some("en"), "assigned_waiting").contains("Waiting"));
    assert!(i18n::t(Some("dr"), "assigned_waiting").contains("در انتظار"));

    // Unsupported language codes fall back to the default language.
    assert_eq!(i18n::t(Some("zz"), "menu_invite"), en);
    assert_eq!(i18n::t(None, "menu_invite"), en);
}

#[test]
fn selected_language_is_saved_with_the_user() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    db.touch_user(77, "Test", "tester", None);
    db.set_lang(77, "fa");
    assert_eq!(db.get_user(77).unwrap().lang.as_deref(), Some("fa"));
    db.set_lang(77, "dr");
    assert_eq!(db.get_user(77).unwrap().lang.as_deref(), Some("dr"));
    db.set_lang(77, "en");
    assert_eq!(db.get_user(77).unwrap().lang.as_deref(), Some("en"));
}

#[test]
fn mini_app_ships_three_languages_and_rtl_switching() {
    let html = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/webapp/index.html"));
    assert!(html.contains("\n    fa: {"), "Persian table missing");
    assert!(html.contains("LANG_TAGS"), "direction map missing");
    assert!(html.contains("isRtl"), "RTL helper missing");
    assert!(html.contains("/api/lang"), "language save endpoint missing");
    assert!(
        html.contains("document.documentElement.dir = isRtl(lang) ? \"rtl\" : \"ltr\""),
        "direction is not applied from the selected language"
    );
    assert!(
        html.contains("normalizeLang(res.user.lang)"),
        "Mini App must restore the saved user language"
    );
}
