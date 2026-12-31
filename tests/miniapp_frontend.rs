const HTML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/webapp/index.html"));

#[test]
fn mini_app_bundle_has_script_and_api_routes() {
    assert!(
        HTML.contains("<script"),
        "Mini App must ship an inline script"
    );
    assert!(
        HTML.contains("Telegram.WebApp"),
        "Mini App must initialise Telegram.WebApp"
    );
    assert!(
        HTML.contains("X-Telegram-Init-Data"),
        "Mini App must send initData header"
    );
    for route in ["/api/me", "/api/catalog", "/api/sessions"] {
        assert!(HTML.contains(route), "Mini App must call {route}");
    }
}

#[test]
fn mini_app_ships_the_user_flows_and_admin_broadcast_controls() {
    for route in ["/api/number", "/api/number/release", "/api/admin/broadcast"] {
        assert!(HTML.contains(route), "Mini App must call {route}");
    }
    for hook in [
        "data-request-service",
        "data-release",
        "broadcastStatus",
        "bcPause",
        "bcResume",
    ] {
        assert!(HTML.contains(hook), "Mini App is missing {hook}");
    }
    // A user without the admin role lands on the catalog, not the dashboard.
    assert!(HTML.contains("switchTab(\"inventory\")"));
}

#[test]
fn mini_app_ships_the_crypto_topup_flow() {
    for route in ["/api/crypto", "/api/crypto/invoice", "/api/crypto/check"] {
        assert!(HTML.contains(route), "Mini App must call {route}");
    }
    for hook in [
        "id=\"cryptoPanel\"",
        "data-crypto-pack",
        "data-crypto-check",
        "walletBalance",
    ] {
        assert!(HTML.contains(hook), "Mini App is missing {hook}");
    }
}

#[test]
fn mini_app_ships_the_button_and_menu_editor() {
    for hook in [
        "/api/admin/buttons",
        "menuPicker",
        "menuParent",
        "buttonList",
        "saveButtons",
    ] {
        assert!(HTML.contains(hook), "Mini App is missing {hook}");
    }
}

#[test]
fn mini_app_has_desktop_layout_and_keyboard_accessibility_styles() {
    assert!(HTML.contains("@media (min-width:760px)"));
    assert!(HTML.contains("grid-template-columns:repeat(4,minmax(0,1fr))"));
    assert!(HTML.contains(":focus-visible"));
    assert!(HTML.contains("max-width:1080px"));
}

#[test]
fn mini_app_polls_for_new_otp_only_while_sessions_are_visible() {
    for hook in [
        "sessionsPollTimer",
        "startSessionsPolling",
        "stopSessionsPolling",
        "document.visibilityState",
        "}, 8000);",
    ] {
        assert!(
            HTML.contains(hook),
            "Mini App is missing OTP polling behavior: {hook}"
        );
    }
}

#[test]
fn tenant_otp_webhook_reports_actual_channel_delivery_result() {
    let backend = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/miniapp.rs"));
    assert!(
        backend.contains("\"channel_notified\": channel_notified"),
        "channel notification result must be based on the configured channel"
    );
    assert!(
        backend.contains("Could not send masked OTP notification to customer channel"),
        "channel delivery failures must be logged"
    );
    assert!(
        backend.contains("\"channel_notified\": channel_notified"),
        "webhook response must report the actual channel delivery result"
    );
}

#[test]
fn mini_app_has_unified_mobile_first_visual_system() {
    for rule in [
        "Unified Mini App refresh",
        "--bg:#080d19",
        "--brand:#318cf5",
        "@media(max-width:600px)",
        "overflow-x:auto",
        "scrollbar-width:none",
        "min-height:44px",
        "prefers-reduced-motion:reduce",
    ] {
        assert!(
            HTML.contains(rule),
            "Mini App visual system is missing {rule}"
        );
    }
}
