use proprob::buttons::{self, Button, Menu};
use proprob::db::Db;

#[test]
fn layout_edits_persist_and_custom_menus_render() {
    let dir = tempfile::tempdir().expect("tempdir");
    let db = Db::open(&dir.path().join("t.db")).expect("open db");
    buttons::init(&db);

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
