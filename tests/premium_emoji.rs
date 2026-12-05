use proprob::emoji::{strip_leading_emoji, PremiumEmoji};
use proprob::keyboards::{ib, menu_keyboard};
use serde_json::json;

#[test]
fn decorates_text_but_not_code_blocks() {
    let mut registry = PremiumEmoji::default();
    registry.load(r#"{"🔥":"111","📱":"222"}"#, "1");
    let out = registry.decorate_text("🔥 <b>a 📱</b> <code>🔥</code> ❤");
    assert_eq!(out.matches("<tg-emoji").count(), 2);
    assert!(out.contains("<code>🔥</code>"));
    assert_eq!(
        registry.decorate_text(&out),
        out,
        "decoration must be idempotent"
    );
}

#[test]
fn decorates_buttons_and_keeps_payloads() {
    let mut registry = PremiumEmoji::default();
    registry.load("{}", "1");
    let mut markup = menu_keyboard(Some("en"), false);
    assert_eq!(markup["inline_keyboard"][0][0]["text"], "📲 GET NUMBER");
    assert_eq!(
        markup["inline_keyboard"][0][0]["callback_data"],
        "bm:text:menu_numbers"
    );
    assert!(markup["inline_keyboard"][0][0]
        .get("icon_custom_emoji_id")
        .is_none());

    registry.load(r#"{"📲":"333"}"#, "1");
    registry.decorate_markup(&mut markup);
    assert_eq!(markup["inline_keyboard"][0][0]["text"], "GET NUMBER");
    assert_eq!(markup["inline_keyboard"][0][0]["style"], "success");
    assert_eq!(
        markup["inline_keyboard"][0][0]["icon_custom_emoji_id"],
        "333"
    );

    let mut inline = json!({"inline_keyboard": [[ib(
        "📲 x",
        Some("success"),
        &[("copy_text", json!({"text": "abc"}))]
    )]]});
    registry.decorate_markup(&mut inline);
    let button = &inline["inline_keyboard"][0][0];
    assert_eq!(button["copy_text"], json!({"text": "abc"}));
    assert_eq!(button["style"], "success");
    assert_eq!(button["icon_custom_emoji_id"], "333");
    assert_eq!(button["text"], "x");
}

#[test]
fn disabled_or_empty_registry_leaves_text_alone() {
    let mut registry = PremiumEmoji::default();
    registry.load("{}", "1");
    assert_eq!(registry.decorate_text("🔥 hi"), "🔥 hi");

    registry.load(r#"{"🔥":"1"}"#, "0");
    assert_eq!(registry.decorate_text("🔥 hi"), "🔥 hi");
}

#[test]
fn reads_animated_emoji_from_stickers() {
    let sticker = json!({
        "emoji": "🔥",
        "custom_emoji_id": "5368324170671202286",
        "is_animated": true,
        "type": "custom_emoji"
    });
    assert_eq!(
        proprob::emoji::sticker_emoji(&sticker),
        Some(("🔥".to_string(), "5368324170671202286".to_string()))
    );
    assert_eq!(proprob::emoji::sticker_emoji(&json!({"emoji": "🔥"})), None);
    assert_eq!(
        proprob::emoji::sticker_emoji(&json!({"emoji": "🔥", "custom_emoji_id": "abc"})),
        None
    );
}

#[test]
fn strips_leading_emoji_for_routing() {
    assert_eq!(strip_leading_emoji("📲 Get Number"), "Get Number");
    assert_eq!(strip_leading_emoji("Get Number"), "Get Number");
    assert_eq!(
        proprob::i18n::menu_key_for_text("Get Number").as_deref(),
        Some("menu_numbers")
    );
}

#[test]
fn routes_the_original_menu_labels() {
    for (label, key) in [
        ("SEARCH PREFIX", "menu_search"),
        ("CHECKER", "menu_2fa"),
        ("WITHDRAW", "menu_withdraw"),
        ("HELP", "menu_support"),
        ("ADMIN PANEL", "menu_admin"),
        ("جستجوی پیش‌شماره", "menu_search"),
        ("بررسی‌کننده", "menu_2fa"),
        ("برداشت", "menu_withdraw"),
        ("راهنما", "menu_support"),
        ("پنل مدیریت", "menu_admin"),
    ] {
        assert_eq!(
            proprob::i18n::menu_key_for_text(label).as_deref(),
            Some(key),
            "label {label}"
        );
    }
}
