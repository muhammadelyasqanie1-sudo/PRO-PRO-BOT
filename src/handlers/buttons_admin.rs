//! Admin UI for the universal editable buttons.
use serde_json::{json, Value};

use crate::buttons::{self, Button, Menu};
use crate::db::Db;
use crate::telegram::Ctx;

fn say(text: &str) -> String {
    text.to_string()
}

async fn edit(ctx: &Ctx, text: &str, markup: &Value) {
    if let Err(err) = ctx
        .app
        .tg
        .edit_text(&json!(ctx.chat_id), ctx.message_id, text, Some(markup))
        .await
    {
        if !err.is_not_modified() {
            // The prompt may be a user message that cannot be edited.
            ctx.reply_markup(text, Some(markup)).await;
        }
    }
}

fn clear_state(ctx: &Ctx) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = None;
    ctx.app.save_session(ctx.user_id, session);
}

fn row(text: &str, data: &str) -> Value {
    json!({"text": text, "callback_data": data})
}

fn parts(arg: &str) -> Vec<&str> {
    arg.split(':').collect()
}

fn parse_index(value: &str) -> Option<usize> {
    value.parse().ok()
}

fn update_button(db: &Db, menu_id: &str, index: usize, edit: impl FnOnce(&mut Button)) -> bool {
    let mut found = false;
    match buttons::try_mutate(db, |layout| {
        if let Some(menu) = buttons::find_menu_mut(layout, menu_id) {
            if let Some(button) = menu.buttons.get_mut(index) {
                edit(button);
                found = true;
            }
        }
    }) {
        Ok(_) => found,
        Err(error) => {
            log::warn!("Rejected button edit in menu {menu_id}: {error}");
            false
        }
    }
}

pub async fn open_root(ctx: &Ctx) {
    if !ctx.is_admin() {
        return;
    }
    let layout = buttons::snapshot();
    let mut text = say("🔘 <b>Universal button editor</b>\n\
Every bot keyboard is listed here. Pick a menu to edit its buttons, or create a new menu/submenu.\n\
Changes are saved to the database immediately and survive restarts.\n\n\
Choose a menu:");
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for menu in &layout.menus {
        let icon = if menu.kind == "reply" {
            "⌨️"
        } else {
            "🔗"
        };
        text.push_str(&format!(
            "\n{icon} {} · {} buttons",
            menu.en,
            menu.buttons.len()
        ));
        rows.push(vec![row(
            &format!("{icon} {} ({})", menu.en, menu.buttons.len()),
            &format!("bm:menu:{}", menu.id),
        )]);
    }
    rows.push(vec![
        row("➕ New menu", "bm:newmenu"),
        row("⬅️ Admin panel", "adm:home"),
    ]);
    edit(ctx, &text, &json!({"inline_keyboard": rows})).await;
}

async fn show_menu(ctx: &Ctx, id: &str) {
    let Some(menu) = buttons::find_menu(id) else {
        open_root(ctx).await;
        return;
    };
    let mut text = format!(
        "{} <b>{}</b>\nID: <code>{}</code> · kind: <b>{}</b> · parent: <b>{}</b>\n\nButtons:\n",
        if menu.kind == "reply" {
            "⌨️"
        } else {
            "🔗"
        },
        menu.en,
        menu.id,
        menu.kind,
        if menu.parent.is_empty() {
            "—"
        } else {
            menu.parent.as_str()
        }
    );
    let mut rows = buttons::editor_preview_rows(&menu, Some("en"));
    for (index, button) in menu.buttons.iter().enumerate() {
        text.push_str(&format!(
            "{}. {} {}  ·  {} → {}\n",
            index + 1,
            if button.enabled { "🟢" } else { "⚪" },
            buttons::label(button, Some("en")),
            button.action,
            button.value
        ));
    }
    if menu.buttons.is_empty() {
        text.push_str("<i>No buttons yet.</i>\n");
    }
    text.push_str(
        "\nThe buttons below are the real keyboard of this menu: full-width rows stay alone and the others sit two per row. Tap any button to edit it.\n\
To link a button to a menu, set its action to <b>callback</b> and value to <code>menu:MENU_ID</code> (inline) or <b>text</b> + <code>menu:MENU_ID</code> (reply).",
    );
    rows.push(vec![
        row("➕ Add button", &format!("bm:add:{}", menu.id)),
        row("✏️ English title", &format!("bm:mfield:{}:en", menu.id)),
    ]);
    rows.push(vec![
        row("✏️ Dari title", &format!("bm:mfield:{}:dr", menu.id)),
        row("✏️ Persian title", &format!("bm:mfield:{}:fa", menu.id)),
    ]);
    rows.push(vec![row(
        if menu.kind == "reply" {
            "🔗 Make inline"
        } else {
            "⌨️ Make reply"
        },
        &format!("bm:kind:{}", menu.id),
    )]);
    rows.push(vec![row(
        "📁 Parent menu",
        &format!("bm:parent:{}", menu.id),
    )]);
    if !menu.builtin {
        rows.push(vec![row(
            "🗑️ Delete menu",
            &format!("bm:delmenu:{}", menu.id),
        )]);
    } else {
        rows.push(vec![row(
            "🔒 Built-in menu (cannot be deleted)",
            &format!("bm:menu:{}", menu.id),
        )]);
    }
    if !menu.parent.is_empty() {
        rows.push(vec![row(
            "⏹ Remove parent",
            &format!("bm:setparent:{}:none", menu.id),
        )]);
    }
    if menu.builtin {
        text.push_str("\n<i>Built-in menu: deleting it is disabled, but you can disable or move its buttons.</i>");
    }
    rows.push(vec![row("⬅️ Menus", "bm:root")]);
    edit(ctx, &text, &json!({"inline_keyboard": rows})).await;
}

async fn show_button(ctx: &Ctx, menu_id: &str, index: usize) {
    let Some(menu) = buttons::find_menu(menu_id) else {
        open_root(ctx).await;
        return;
    };
    let Some(button) = menu.buttons.get(index).cloned() else {
        show_menu(ctx, menu_id).await;
        return;
    };
    let style = if button.style.is_empty() {
        "default"
    } else {
        button.style.as_str()
    };
    let text = format!(
        "🔘 <b>Button editor</b>\n\n\
Menu: <b>{}</b>\nKey: <code>{}</code>\n\
English: {}\nDari: {}\nPersian: {}\nEmoji: {}\nPremium emoji ID: <code>{}</code>\n\
Style: <b>{}</b>  ·  Enabled: <b>{}</b>\n\
Action: <b>{}</b>\nValue / callback: <code>{}</code>\n\
Role: {}\n\n\
Edit any field below. “Value” is the callback data, URL, copy text or menu key.",
        menu.en,
        button.key,
        if button.en.is_empty() {
            "—"
        } else {
            button.en.as_str()
        },
        if button.dr.is_empty() {
            "—"
        } else {
            button.dr.as_str()
        },
        if button.fa.is_empty() {
            "—"
        } else {
            button.fa.as_str()
        },
        if button.emoji.is_empty() {
            "—"
        } else {
            button.emoji.as_str()
        },
        if button.emoji_id.is_empty() {
            "—"
        } else {
            button.emoji_id.as_str()
        },
        style,
        if button.enabled { "yes 🟢" } else { "no ⚪" },
        button.action,
        if button.value.is_empty() {
            "—"
        } else {
            button.value.as_str()
        },
        if button.owner_only {
            "owner only"
        } else if button.admin_only {
            "admins only"
        } else {
            "everyone"
        }
    );
    let base = format!("{}:{}", menu_id, index);
    let role = if button.owner_only {
        "owner"
    } else if button.admin_only {
        "admins"
    } else {
        "everyone"
    };
    let rows = vec![
        vec![
            row("✏️ English text", &format!("bm:field:{base}:en")),
            row("✏️ Dari text", &format!("bm:field:{base}:dr")),
        ],
        vec![row("✏️ Persian text", &format!("bm:field:{base}:fa"))],
        vec![
            row("😀 Emoji", &format!("bm:field:{base}:emoji")),
            row("✨ Premium emoji ID", &format!("bm:field:{base}:emoji_id")),
        ],
        vec![
            row("✏️ Style", &format!("bm:style:{base}")),
            row("⚙️ Action", &format!("bm:actions:{base}")),
        ],
        vec![row(
            "🔗 Value / callback",
            &format!("bm:field:{base}:value"),
        )],
        vec![
            row(
                if button.enabled {
                    "⚪ Disable"
                } else {
                    "🟢 Enable"
                },
                &format!("bm:toggle:{base}"),
            ),
            row("📁 Move to menu", &format!("bm:move:{base}")),
        ],
        vec![
            row(&format!("👥 Role: {role}"), &format!("bm:role:{base}")),
            row(
                &format!("↔️ Row: {}", if button.full { "full" } else { "half" }),
                &format!("bm:full:{base}"),
            ),
        ],
        vec![
            row("⬆️ Move up", &format!("bm:up:{base}")),
            row("⬇️ Move down", &format!("bm:down:{base}")),
        ],
        vec![row("🗑️ Delete button", &format!("bm:del:{base}"))],
        vec![row("⬅️ Back to menu", &format!("bm:menu:{menu_id}"))],
    ];
    edit(ctx, &text, &json!({"inline_keyboard": rows})).await;
}

async fn prompt_button_field(ctx: &Ctx, menu_id: &str, index: usize, field: &str) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = Some(format!("bmf:{menu_id}:{index}:{field}"));
    ctx.app.save_session(ctx.user_id, session);
    let hint = match field {
        "en" => "Send the new <b>English</b> button text.",
        "dr" => "Send the new <b>Dari</b> button text.",
        "fa" => "Send the new <b>Persian</b> button text.",
        "emoji" => "Send the emoji to show before the text, or <code>-</code> to remove it.",
        "emoji_id" => {
            "Send the numeric premium <b>custom_emoji_id</b>, or <code>-</code> to remove it."
        }
        "value" => {
            "Send the callback data / URL / copy text / menu key.\nUse <code>menu:MENU_ID</code> to open another menu."
        }
        _ => "Send the new value.",
    };
    ctx.reply_markup(
        &format!("{hint}\n\nSend /cancel to abort."),
        Some(&json!({"inline_keyboard": [[
            row("⬅️ Cancel", &format!("bm:btn:{menu_id}:{index}"))
        ]]})),
    )
    .await;
}

async fn prompt_menu_field(ctx: &Ctx, menu_id: &str, field: &str) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = Some(format!("bmm:{menu_id}:{field}"));
    ctx.app.save_session(ctx.user_id, session);
    let hint = match field {
        "dr" => "Send the new <b>Dari</b> menu title.",
        "fa" => "Send the new <b>Persian</b> menu title.",
        _ => "Send the new <b>English</b> menu title.",
    };
    ctx.reply_markup(
        &format!("{hint}\n\nSend /cancel to abort."),
        Some(&json!({"inline_keyboard": [[
            row("⬅️ Cancel", &format!("bm:menu:{menu_id}"))
        ]]})),
    )
    .await;
}

async fn action_picker(ctx: &Ctx, menu_id: &str, index: usize) {
    let base = format!("{}:{}", menu_id, index);
    let mut rows = Vec::new();
    for action in ["text", "callback", "url", "webapp", "copy"] {
        rows.push(vec![row(
            match action {
                "text" => "📝 Text / menu action",
                "callback" => "🔘 Callback data",
                "url" => "🔗 URL",
                "webapp" => "📱 Web App",
                _ => "📋 Copy text",
            },
            &format!("bm:setaction:{base}:{action}"),
        )]);
    }
    rows.push(vec![row("⬅️ Back", &format!("bm:btn:{base}"))]);
    edit(
        ctx,
        "⚙️ <b>Button action</b>\nChoose what this button does. For reply keyboards only text/menu values are used.",
        &json!({"inline_keyboard": rows}),
    )
    .await;
}

async fn move_picker(ctx: &Ctx, menu_id: &str, index: usize) {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for menu in buttons::snapshot().menus {
        if menu.id == menu_id {
            continue;
        }
        rows.push(vec![row(
            &format!(
                "{} {} ({})",
                if menu.kind == "reply" {
                    "⌨️"
                } else {
                    "🔗"
                },
                menu.en,
                menu.id
            ),
            &format!("bm:moveto:{}:{}:{}", menu_id, index, menu.id),
        )]);
    }
    rows.push(vec![row("⬅️ Back", &format!("bm:btn:{menu_id}:{index}"))]);
    edit(
        ctx,
        "📁 <b>Move button to menu</b>\nPick the destination menu.",
        &json!({"inline_keyboard": rows}),
    )
    .await;
}

async fn parent_picker(ctx: &Ctx, menu_id: &str) {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for menu in buttons::snapshot().menus {
        if menu.id == menu_id {
            continue;
        }
        rows.push(vec![row(
            &format!("{} ({})", menu.en, menu.id),
            &format!("bm:setparent:{}:{}", menu_id, menu.id),
        )]);
    }
    rows.push(vec![row(
        "⏹ No parent",
        &format!("bm:setparent:{menu_id}:none"),
    )]);
    rows.push(vec![row("⬅️ Back", &format!("bm:menu:{menu_id}"))]);
    edit(
        ctx,
        "📁 <b>Parent menu</b>\nThe parent is where a custom submenu's automatic back button points.",
        &json!({"inline_keyboard": rows}),
    )
    .await;
}

fn next_key(layout: &buttons::Layout) -> String {
    let mut index = 1;
    loop {
        let key = format!("custom_{index}");
        let exists = layout
            .menus
            .iter()
            .any(|m| m.buttons.iter().any(|b| b.key == key));
        if !exists {
            return key;
        }
        index += 1;
    }
}

fn next_menu_id(layout: &buttons::Layout) -> String {
    let mut index = 1;
    loop {
        let id = format!("menu_{index}");
        if !layout.menus.iter().any(|m| m.id == id) {
            return id;
        }
        index += 1;
    }
}

pub async fn on_callback(ctx: &Ctx, rest: &str) {
    let (action, arg) = match rest.split_once(':') {
        Some((action, arg)) => (action, arg),
        None => (rest, ""),
    };
    match action {
        "open" => {
            ctx.answer(None, false).await;
            let lang = ctx.app.lang_of(ctx.user_id);
            if let Some((text, markup)) =
                buttons::menu_view(arg, lang.as_deref(), ctx.is_admin(), ctx.is_owner())
            {
                ctx.reply_markup(&text, Some(&markup)).await;
            }
            return;
        }
        "text" => {
            let Some(button) = buttons::find_button(arg) else {
                ctx.answer(Some("This button is no longer available."), true)
                    .await;
                return;
            };
            if button.action != "text"
                || button.value.is_empty()
                || !buttons::actionable(&button, ctx.is_admin(), ctx.is_owner())
            {
                ctx.answer(
                    Some("This button is disabled or unavailable for your account."),
                    true,
                )
                .await;
                return;
            }
            ctx.answer(None, false).await;
            if let Some(menu_id) = button.value.strip_prefix("menu:") {
                let lang = ctx.app.lang_of(ctx.user_id);
                if let Some((text, markup)) =
                    buttons::menu_view(menu_id, lang.as_deref(), ctx.is_admin(), ctx.is_owner())
                {
                    ctx.reply_markup(&text, Some(&markup)).await;
                    return;
                }
                ctx.reply("This submenu is no longer available.").await;
                return;
            }
            crate::handlers::user::run_menu_key(ctx, &button.value).await;
            return;
        }
        _ => {}
    }
    if !ctx.is_admin() {
        let lang = ctx.app.lang_of(ctx.user_id);
        let message = match crate::i18n::norm_lang(lang.as_deref()) {
            "dr" => "اجازهٔ دسترسی ندارید.",
            "fa" => "دسترسی مجاز نیست.",
            _ => "Not authorized.",
        };
        ctx.answer(Some(message), true).await;
        return;
    }
    if action == "role" && !ctx.is_owner() {
        ctx.answer(
            Some("Only the platform owner can change button access roles."),
            true,
        )
        .await;
        return;
    }
    ctx.answer(None, false).await;
    ctx.app
        .db
        .log_action(ctx.user_id, &format!("bm:{action}"), arg);
    // Any editor action cancels a pending text prompt.
    clear_state(ctx);
    let db = &ctx.app.db;

    match action {
        "root" => open_root(ctx).await,
        "newmenu" => {
            let id = next_menu_id(&buttons::snapshot());
            let menu = Menu {
                id: id.clone(),
                en: "New menu".into(),
                dr: "منوی جدید".into(),
                fa: "منوی جدید".into(),
                kind: "inline".into(),
                parent: String::new(),
                builtin: false,
                buttons: Vec::new(),
            };
            buttons::mutate(db, |layout| layout.menus.push(menu));
            show_menu(ctx, &id).await;
        }
        "menu" => show_menu(ctx, arg).await,
        "btn" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    show_button(ctx, values[0], index).await;
                }
            }
        }
        "field" => {
            let values = parts(arg);
            if values.len() == 3 {
                if let Some(index) = parse_index(values[1]) {
                    prompt_button_field(ctx, values[0], index, values[2]).await;
                }
            }
        }
        "mfield" => {
            let values = parts(arg);
            if values.len() == 2 {
                prompt_menu_field(ctx, values[0], values[1]).await;
            }
        }
        "toggle" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    update_button(db, values[0], index, |button| {
                        button.enabled = !button.enabled
                    });
                    show_button(ctx, values[0], index).await;
                }
            }
        }
        "style" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    update_button(db, values[0], index, |button| {
                        button.style = match button.style.as_str() {
                            "primary" => "success".into(),
                            "success" => "danger".into(),
                            "danger" => String::new(),
                            _ => "primary".into(),
                        };
                    });
                    show_button(ctx, values[0], index).await;
                }
            }
        }
        "role" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    update_button(db, values[0], index, |button| {
                        if button.owner_only {
                            button.owner_only = false;
                        } else if button.admin_only {
                            button.admin_only = false;
                            button.owner_only = true;
                        } else {
                            button.admin_only = true;
                        }
                    });
                    show_button(ctx, values[0], index).await;
                }
            }
        }
        "full" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    update_button(db, values[0], index, |button| button.full = !button.full);
                    show_button(ctx, values[0], index).await;
                }
            }
        }
        "actions" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    action_picker(ctx, values[0], index).await;
                }
            }
        }
        "setaction" => {
            let values = parts(arg);
            if values.len() == 3 {
                if let Some(index) = parse_index(values[1]) {
                    if !["text", "callback", "url", "webapp", "copy"].contains(&values[2]) {
                        ctx.reply("Unsupported button action.").await;
                        return;
                    }
                    let mut session = ctx.app.session(ctx.user_id);
                    session.state = Some(format!("bma:{}:{}:{}", values[0], index, values[2]));
                    ctx.app.save_session(ctx.user_id, session);
                    let hint = match values[2] {
                        "text" => "Send a registered menu action (for example <code>menu_profile</code>) or <code>menu:MENU_ID</code>.",
                        "callback" => "Send callback data (maximum 64 characters, no spaces), for example <code>adm:home</code>.",
                        "url" => "Send a complete HTTPS URL.",
                        "webapp" => "Send a complete HTTPS Mini App URL.",
                        _ => "Send the exact text that the button should copy.",
                    };
                    ctx.reply_markup(
                        &format!("{}\n\n{}", hint, "Send /cancel to abort."),
                        Some(&json!({"inline_keyboard": [[
                            row("⬅️ Cancel", &format!("bm:btn:{}:{}", values[0], index))
                        ]]})),
                    )
                    .await;
                }
            }
        }
        "up" | "down" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    buttons::mutate(db, |layout| {
                        if let Some(menu) = buttons::find_menu_mut(layout, values[0]) {
                            let target = if action == "up" {
                                index.checked_sub(1)
                            } else if index + 1 < menu.buttons.len() {
                                Some(index + 1)
                            } else {
                                None
                            };
                            if let Some(target) = target {
                                menu.buttons.swap(index, target);
                            }
                        }
                    });
                    show_menu(ctx, values[0]).await;
                }
            }
        }
        "del" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    buttons::mutate(db, |layout| {
                        if let Some(menu) = buttons::find_menu_mut(layout, values[0]) {
                            if index < menu.buttons.len() {
                                menu.buttons.remove(index);
                            }
                        }
                    });
                    show_menu(ctx, values[0]).await;
                }
            }
        }
        "add" => {
            if buttons::find_menu(arg).is_some() {
                let reply = buttons::find_menu(arg)
                    .map(|m| m.kind == "reply")
                    .unwrap_or(false);
                let key = next_key(&buttons::snapshot());
                let mut created = 0;
                buttons::mutate(db, |layout| {
                    if let Some(menu) = buttons::find_menu_mut(layout, arg) {
                        menu.buttons.push(Button {
                            key,
                            en: "New button".into(),
                            dr: "دکمه جدید".into(),
                            fa: "دکمه جدید".into(),
                            emoji: String::new(),
                            emoji_id: String::new(),
                            style: "primary".into(),
                            action: if reply {
                                "text".into()
                            } else {
                                "callback".into()
                            },
                            value: if reply {
                                "menu_profile".into()
                            } else {
                                "adm:home".into()
                            },
                            enabled: true,
                            admin_only: false,
                            owner_only: false,
                            full: true,
                            custom: true,
                        });
                        created = menu.buttons.len().saturating_sub(1);
                    }
                });
                show_button(ctx, arg, created).await;
            }
        }
        "delmenu" => {
            let builtin = buttons::find_menu(arg).map(|m| m.builtin).unwrap_or(true);
            if builtin {
                ctx.reply("Built-in menus cannot be deleted.").await;
                show_menu(ctx, arg).await;
            } else {
                buttons::mutate(db, |layout| layout.menus.retain(|m| m.id != arg));
                open_root(ctx).await;
            }
        }
        "kind" => {
            if let Err(error) = buttons::try_mutate(db, |layout| {
                if let Some(menu) = buttons::find_menu_mut(layout, arg) {
                    menu.kind = if menu.kind == "reply" {
                        "inline".into()
                    } else {
                        "reply".into()
                    };
                }
            }) {
                ctx.reply(&format!(
                    "Cannot change this keyboard type: {}. Convert its buttons to text/menu actions first.",
                    crate::ui::html_escape(&error)
                ))
                .await;
            }
            show_menu(ctx, arg).await;
        }
        "parent" => parent_picker(ctx, arg).await,
        "setparent" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Err(error) = buttons::try_mutate(db, |layout| {
                    if let Some(menu) = buttons::find_menu_mut(layout, values[0]) {
                        menu.parent = if values[1] == "none" {
                            String::new()
                        } else {
                            values[1].to_string()
                        };
                    }
                }) {
                    ctx.reply(&format!(
                        "Parent was not changed: {}",
                        crate::ui::html_escape(&error)
                    ))
                    .await;
                }
                show_menu(ctx, values[0]).await;
            }
        }
        "move" => {
            let values = parts(arg);
            if values.len() == 2 {
                if let Some(index) = parse_index(values[1]) {
                    move_picker(ctx, values[0], index).await;
                }
            }
        }
        "moveto" => {
            let values = parts(arg);
            if values.len() == 3 {
                if let Some(index) = parse_index(values[1]) {
                    let target_id = values[2].to_string();
                    buttons::mutate(db, |layout| {
                        let source_index = layout.menus.iter().position(|m| m.id == values[0]);
                        if let Some(source) = source_index {
                            if index < layout.menus[source].buttons.len() {
                                let mut moved = layout.menus[source].buttons.remove(index);
                                let source_kind = layout.menus[source].kind.clone();
                                if let Some(target) =
                                    layout.menus.iter_mut().find(|m| m.id == target_id)
                                {
                                    if target.kind != source_kind {
                                        moved.full = true;
                                    }
                                    target.buttons.push(moved);
                                }
                            }
                        }
                    });
                    show_menu(ctx, values[0]).await;
                }
            }
        }
        _ => {
            ctx.reply("This editor action is no longer available. Reopen the button editor and try again.")
                .await;
        }
    }
}

pub async fn handle_state(ctx: &Ctx, state: &str) {
    if !ctx.is_admin() {
        clear_state(ctx);
        return;
    }
    let db = &ctx.app.db;
    if let Some(rest) = state.strip_prefix("bma:") {
        let mut parts = rest.rsplitn(3, ':');
        let Some(action) = parts.next() else {
            clear_state(ctx);
            return;
        };
        let Some(index_text) = parts.next() else {
            clear_state(ctx);
            return;
        };
        let Some(menu_id) = parts.next() else {
            clear_state(ctx);
            return;
        };
        let Some(index) = parse_index(index_text) else {
            clear_state(ctx);
            return;
        };
        if !["text", "callback", "url", "webapp", "copy"].contains(&action) {
            clear_state(ctx);
            return;
        }
        let value = ctx.text.trim().to_string();
        if value.is_empty() {
            ctx.reply("The value cannot be empty. Send a valid value or /cancel.")
                .await;
            return;
        }
        match buttons::try_mutate(db, |layout| {
            if let Some(menu) = buttons::find_menu_mut(layout, menu_id) {
                if let Some(button) = menu.buttons.get_mut(index) {
                    button.action = action.to_string();
                    button.value = value;
                }
            }
        }) {
            Ok(_) => {
                clear_state(ctx);
                show_button(ctx, menu_id, index).await;
            }
            Err(error) => {
                ctx.reply_markup(
                    &format!(
                        "The action was not saved: {}\nSend a corrected value or /cancel.",
                        crate::ui::html_escape(&error)
                    ),
                    Some(&json!({"inline_keyboard": [[
                        row("⬅️ Back to button", &format!("bm:btn:{menu_id}:{index}"))
                    ]]})),
                )
                .await;
            }
        }
        return;
    }
    if let Some(rest) = state.strip_prefix("bmf:") {
        let values: Vec<&str> = rest.splitn(3, ':').collect();
        if values.len() != 3 {
            clear_state(ctx);
            return;
        }
        let Some(index) = parse_index(values[1]) else {
            clear_state(ctx);
            return;
        };
        let text = ctx.text.trim().to_string();
        let (menu_id, field) = (values[0], values[2]);
        if text.is_empty() {
            prompt_button_field(ctx, menu_id, index, field).await;
            return;
        }
        let mut valid = true;
        match field {
            "en" | "dr" | "fa" => {
                let value: String = text.chars().take(60).collect();
                update_button(db, menu_id, index, |button| match field {
                    "en" => button.en = value,
                    "dr" => button.dr = value,
                    _ => button.fa = value,
                });
            }
            "emoji" => {
                let value = if text == "-" {
                    String::new()
                } else {
                    text.chars().take(8).collect()
                };
                update_button(db, menu_id, index, |button| button.emoji = value);
            }
            "emoji_id" => {
                if text != "-" && !text.chars().all(|c| c.is_ascii_digit()) {
                    valid = false;
                } else {
                    let value = if text == "-" {
                        String::new()
                    } else {
                        text.clone()
                    };
                    update_button(db, menu_id, index, |button| button.emoji_id = value);
                }
            }
            "value" => {
                let value: String = text.chars().take(200).collect();
                update_button(db, menu_id, index, |button| button.value = value);
            }
            _ => valid = false,
        }
        if !valid {
            ctx.reply_markup(
                "Invalid value. Premium emoji IDs must be digits, or send <code>-</code> to clear.",
                Some(&json!({"inline_keyboard": [[
                    row("⬅️ Back to button", &format!("bm:btn:{menu_id}:{index}"))
                ]]})),
            )
            .await;
            return;
        }
        clear_state(ctx);
        show_button(ctx, menu_id, index).await;
        return;
    }
    if let Some(rest) = state.strip_prefix("bmm:") {
        let values: Vec<&str> = rest.splitn(2, ':').collect();
        if values.len() != 2 {
            clear_state(ctx);
            return;
        }
        let menu_id = values[0];
        let field = values[1];
        let text = ctx.text.trim().to_string();
        if text.is_empty() {
            prompt_menu_field(ctx, menu_id, field).await;
            return;
        }
        let value: String = text.chars().take(60).collect();
        let mut done = false;
        let result = buttons::try_mutate(db, |layout| {
            if let Some(menu) = buttons::find_menu_mut(layout, menu_id) {
                match field {
                    "dr" => menu.dr = value,
                    "fa" => menu.fa = value,
                    _ => menu.en = value,
                }
                done = true;
            }
        });
        if let Err(error) = result {
            ctx.reply(&format!(
                "Menu title was not saved: {}",
                crate::ui::html_escape(&error)
            ))
            .await;
            return;
        }
        clear_state(ctx);
        if done {
            show_menu(ctx, menu_id).await;
        } else {
            open_root(ctx).await;
        }
    }
}
