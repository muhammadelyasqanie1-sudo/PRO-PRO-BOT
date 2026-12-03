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
