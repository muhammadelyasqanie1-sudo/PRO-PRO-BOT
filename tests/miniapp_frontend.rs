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
