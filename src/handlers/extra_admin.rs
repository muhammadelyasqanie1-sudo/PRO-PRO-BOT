//! Owner-only controls for managed API keys and point adjustments.
use serde_json::{json, Value};

use crate::keyboards::back_keyboard;
use crate::telegram::Ctx;
use crate::ui::html_escape as esc;

fn clear_state(ctx: &Ctx) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = None;
    ctx.app.save_session(ctx.user_id, session);
}

async fn edit(ctx: &Ctx, text: &str, markup: Option<&Value>) {
    if let Err(err) = ctx
        .app
        .tg
        .edit_text(&json!(ctx.chat_id), ctx.message_id, text, markup)
        .await
    {
        if !err.is_not_modified() {
            log::warn!("edit_message_text failed: {err}");
        }
    }
}

fn api_keys_view(ctx: &Ctx) -> (String, Value) {
    let keys = ctx.app.db.list_api_keys();
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut lines = Vec::new();
    for item in &keys {
        let status = if item.active {
            "🟢 Active"
        } else {
            "⚪ Disabled"
        };
        lines.push(format!(
            "• <b>{}</b> — {status} (ID {})",
            esc(&item.name),
            item.id
        ));
        rows.push(vec![
            crate::keyboards::ib(
                &format!(
                    "{} #{}",
                    if item.active {
                        "⏸ Disable"
                    } else {
                        "▶️ Enable"
                    },
                    item.id
                ),
                Some("primary"),
                &[(
                    "callback_data",
                    json!(format!("adm:api_toggle:{}", item.id)),
                )],
            ),
            crate::keyboards::ib(
                "🗑️ Delete",
                Some("danger"),
                &[("callback_data", json!(format!("adm:api_del:{}", item.id)))],
            ),
        ]);
    }
    let body = if lines.is_empty() {
        "No API keys have been added yet.".to_string()
    } else {
        lines.join("\n")
    };
    rows.extend(crate::buttons::sub_rows(
        "admin_api_keys",
        None,
        true,
        &[],
        vec![
            vec![crate::keyboards::btn("➕ Add API key", "adm:api_add")],
            vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
        ],
    ));
    (
        format!(
            "🔑 <b>API key management</b>\n\n{body}\n\nKeys are never shown in full. Active keys are tried in order."
        ),
        json!({"inline_keyboard": rows}),
    )
}

pub async fn on_callback(ctx: &Ctx, action: &str, arg: &str) {
    if !ctx.is_owner() {
        edit(
            ctx,
            "Only the bot owner can manage API keys and Buy Coin. / فقط مالک می‌تواند کلیدهای API و بای‌کوین را مدیریت کند.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    }
    if action != "api_keys" {
        ctx.app
            .db
            .log_action(ctx.user_id, &format!("adm:{action}"), arg);
    }
    let app = &ctx.app;

    match action {
        "api_keys" => {
            let (text, markup) = api_keys_view(ctx);
            edit(ctx, &text, Some(&markup)).await;
        }
        "api_add" => {
            let mut session = app.session(ctx.user_id);
            session.state = Some("api_add".into());
            app.save_session(ctx.user_id, session);
            edit(
                ctx,
                "Send API key as <code>Name | API_KEY</code>.\nThe full key will be hidden after saving.\n\nSend /cancel to abort.",
                Some(&back_keyboard()),
            )
            .await;
        }
        "api_toggle" => {
            app.db.toggle_api_key(arg.parse().unwrap_or(0));
            let (text, markup) = api_keys_view(ctx);
            edit(ctx, &text, Some(&markup)).await;
        }
        "api_del" => {
            app.db.delete_api_key(arg.parse().unwrap_or(0));
            let (text, markup) = api_keys_view(ctx);
            edit(ctx, &text, Some(&markup)).await;
        }
        "points" => {
            let owner = app.db.get_user(app.settings.owner_id);
            let balance = owner.map(|u| u.points).unwrap_or(0);
            let rows = crate::buttons::sub_rows(
                "admin_points",
                None,
                true,
                &[],
                vec![
                    vec![crate::keyboards::btn("➕ Add Buy Coin", "adm:points_add")],
                    vec![crate::keyboards::btn(
                        "➖ Remove Buy Coin",
                        "adm:points_sub",
                    )],
                    vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
                ],
            );
            edit(
                ctx,
                &format!(
                    "🪙 <b>Buy Coin management / مدیریت بای‌کوین</b>\n\n👤 Owner balance: <b>{balance}</b>\n🎁 Referral reward: <b>10 Buy Coin per valid invite</b>"
                ),
                Some(&json!({"inline_keyboard": rows})),
            )
            .await;
        }
        "points_add" | "points_sub" => {
            let mut session = app.session(ctx.user_id);
            session.state = Some(action.to_string());
            app.save_session(ctx.user_id, session);
            let verb = if action == "points_add" {
                "add"
            } else {
                "remove"
            };
            edit(
                ctx,
                &format!(
                    "Send <code>USER_ID | AMOUNT</code> to {verb} Buy Coin.\n\nSend /cancel to abort."
                ),
                Some(&back_keyboard()),
            )
            .await;
        }
        _ => {}
    }
}

pub async fn handle_state(ctx: &Ctx, state: &str) {
    let app = &ctx.app;
    let text = ctx.text.trim().to_string();
    if !ctx.is_owner() {
        clear_state(ctx);
        return;
    }

    if state == "api_add" {
        let (name, api_key) = match text.split_once('|') {
            Some((name, key)) => (name.trim().to_string(), key.trim().to_string()),
            None => (String::new(), String::new()),
        };
        if name.is_empty() || name.chars().count() > 60 || api_key.len() < 8 {
            ctx.reply("Invalid format. Send <code>Name | API_KEY</code>, or /cancel.")
                .await;
            return;
        }
        if !app.db.add_api_key(&name, &api_key) {
            ctx.reply("That API key is already saved. Send a different key or /cancel.")
                .await;
            return;
        }
        clear_state(ctx);
        ctx.reply_markup(
            "✅ API key saved and activated.\n\nProvider inventory sync is not triggered automatically for generic API keys. Configure the matching provider integration before importing numbers.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    }

    if state == "points_add" || state == "points_sub" {
        let (target_text, amount_text) = match text.split_once('|') {
            Some((t, a)) => (t.trim().to_string(), a.trim().to_string()),
            None => {
                let parts: Vec<&str> = text.split_whitespace().collect();
                if parts.len() != 2 {
                    ctx.reply("Use <code>USER_ID | AMOUNT</code>, or /cancel.")
                        .await;
                    return;
                }
                (parts[0].to_string(), parts[1].to_string())
            }
        };
        if !target_text.chars().all(|c| c.is_ascii_digit())
            || !amount_text.chars().all(|c| c.is_ascii_digit())
            || amount_text.is_empty()
        {
            ctx.reply("User ID and positive Buy Coin amount are required. Try again or /cancel.")
                .await;
            return;
        }
        let target_id: i64 = target_text.parse().unwrap_or(0);
        let amount: i64 = amount_text.parse().unwrap_or(0);
        if amount <= 0 {
            ctx.reply("User ID and positive Buy Coin amount are required. Try again or /cancel.")
                .await;
            return;
        }
        if app.db.get_user(target_id).is_none() {
            ctx.reply("User not found. They must start the bot first.")
                .await;
            return;
        }
        let delta = if state == "points_add" {
            amount
        } else {
            -amount
        };
        let request_key = format!("bot:{}:update:{}", app.tg.id, ctx.update_id);
        let request_hash = format!("{target_id}:{delta}");
        let adjusted = match app.db.adjust_points_idempotent(
            ctx.user_id,
            target_id,
            delta,
            "admin_adjustment",
            &request_key,
            &request_hash,
        ) {
            Ok(success) => success,
            Err(error) => {
                log::error!("Admin points adjustment idempotency failed: {}", error);
                false
            }
        };
        if !adjusted {
            ctx.reply("Could not apply the change. The user may not have enough Buy Coin.")
                .await;
            return;
        }
        clear_state(ctx);
        let current = app.db.get_user(target_id).map(|u| u.points).unwrap_or(0);
        ctx.reply_markup(
            &format!(
                "✅ Buy Coin updated for <code>{target_id}</code>. New balance: <b>{current}</b>."
            ),
            Some(&back_keyboard()),
        )
        .await;
    }
}
