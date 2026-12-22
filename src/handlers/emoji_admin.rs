//! Admin panel section: teach the bot animated (Premium) custom emoji.
use regex::Regex;
use serde_json::{json, Value};

use crate::emoji::{self, norm, REGISTRY};
use crate::telegram::Ctx;
use crate::ui::html_escape as esc;

fn home_text() -> String {
    let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    let text = format!(
        "✨ <b>Premium Emoji / ایموجی های زنده</b>\n\nStatus: <b>{}</b>  ·  Saved emoji: <b>{}</b>\n\n1. Tap <b>Add animated emoji</b> and send me messages that contain Telegram Premium animated emoji (you need Premium to send them), or tap <b>Add from pack</b> and send an emoji-pack link.\n2. From then on every matching plain emoji in the bot's messages, and the first emoji of every button, is shown as the animated one.\n\nNote: Animated button icons are shown only when the <b>bot owner</b> has Telegram Premium. If Telegram refuses, the bot automatically falls back to normal emoji.",
        if registry.enabled { "ON 🟢" } else { "OFF 🔴" },
        registry.map.len()
    );
    drop(registry);
    text
}

fn home_markup() -> Value {
    let enabled = REGISTRY.read().unwrap_or_else(|e| e.into_inner()).enabled;
    let state = if enabled { "ON 🟢" } else { "OFF 🔴" };
    let fallback = json!({"inline_keyboard": [
        [crate::keyboards::btn(
            "⚙️ Auto-fill official animated emoji",
            "adm:pe_auto"
        )],
        [
            crate::keyboards::btn("➕ Add animated emoji", "adm:pe_add"),
            crate::keyboards::btn("📦 Add from pack", "adm:pe_pack")
        ],
        [
            crate::keyboards::btn("👁️ Preview", "adm:pe_preview"),
            crate::keyboards::btn("📋 List", "adm:pe_list")
        ],
        [crate::keyboards::ib(
            &format!("Premium emoji: {state}"),
            Some("success"),
            &[("callback_data", json!("adm:pe_toggle"))]
        )],
        [crate::keyboards::btn("🗑️ Reset all", "adm:pe_reset")],
        [crate::keyboards::btn("⬅️ Admin panel / پنل مدیریت", "adm:home")]
    ]});
    crate::buttons::sub_markup(
        "admin_emoji",
        None,
        true,
        &[("state", state.to_string())],
        fallback,
    )
}

fn back_to_pe() -> Value {
    crate::buttons::sub_markup(
        "admin_emoji_back",
        None,
        true,
        &[],
        json!({"inline_keyboard": [[crate::keyboards::btn("⬅️ Premium Emoji", "adm:pe")]]}),
    )
}

const ACTIONS: &[&str] = &[
    "pe",
    "pe_auto",
    "pe_toggle",
    "pe_add",
    "pe_pack",
    "pe_list",
    "pe_preview",
    "pe_reset",
    "pe_reset_yes",
];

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

pub async fn on_callback(ctx: &Ctx, action: &str, _arg: &str) {
    if !ctx.is_admin() {
        ctx.answer(Some("Not authorized."), true).await;
        return;
    }
    if !ACTIONS.contains(&action) {
        ctx.answer(
            Some("This emoji admin action is no longer available."),
            true,
        )
        .await;
        return;
    }
    if action != "pe" {
        ctx.app
            .db
            .log_action(ctx.user_id, &format!("adm:{action}"), "");
    }
    // pe_auto answers with an alert once the auto-fill has finished.
    if action != "pe_auto" {
        ctx.answer(None, false).await;
    }
    if action != "pe_add" && action != "pe_pack" {
        clear_state(ctx);
    }

    match action {
        "pe" => edit(ctx, &home_text(), Some(&home_markup())).await,
        "pe_auto" => {
            let added = crate::premium::autoseed(&ctx.app).await;
            let total = {
                let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
                registry.map.len()
            };
            ctx.answer(
                Some(&format!("Added {added} animated emoji. Total: {total}")),
                true,
            )
            .await;
            edit(ctx, &home_text(), Some(&home_markup())).await;
        }
        "pe_toggle" => {
            {
                let mut registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
                registry.enabled = !registry.enabled;
            }
            emoji::save(&ctx.app.db);
            edit(ctx, &home_text(), Some(&home_markup())).await;
        }
        "pe_add" => {
            let mut session = ctx.app.session(ctx.user_id);
            session.state = Some("pe_add".into());
            ctx.app.save_session(ctx.user_id, session);
            edit(
                ctx,
                "📝 Send me one or more messages containing <b>animated Premium emoji</b> — as text, as a photo caption, or as an animated emoji sticker.\nEvery animated emoji found is saved and replaces its normal version in the bot.\n\nSend /cancel when you are done.",
                Some(&back_to_pe()),
            )
            .await;
        }
        "pe_pack" => {
            let mut session = ctx.app.session(ctx.user_id);
            session.state = Some("pe_pack".into());
            ctx.app.save_session(ctx.user_id, session);
            edit(
                ctx,
                "📦 Send an emoji-pack link such as <code>https://t.me/addemoji/PackName</code>.\nEmoji already saved are kept; new ones are added.\n\nSend /cancel to abort.",
                Some(&back_to_pe()),
            )
            .await;
        }
        "pe_list" => {
            let body = {
                let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
                if registry.map.is_empty() {
                    "Nothing saved yet.".to_string()
                } else {
                    registry
                        .map
                        .iter()
                        .take(80)
                        .map(|(k, v)| {
                            let tail: String = v
                                .chars()
                                .rev()
                                .take(6)
                                .collect::<Vec<_>>()
                                .into_iter()
                                .rev()
                                .collect();
                            format!("{k}→<code>{tail}</code>")
                        })
                        .collect::<Vec<_>>()
                        .join("  ")
                }
            };
            edit(
                ctx,
                &format!("📋 <b>Saved emoji</b> (plain → id tail)\n\n{body}"),
                Some(&back_to_pe()),
            )
            .await;
        }
        "pe_preview" => {
            let sample: String = {
                let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
                registry
                    .map
                    .keys()
                    .take(40)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            if sample.is_empty() {
                edit(
                    ctx,
                    "Nothing saved yet — add animated emoji first.",
                    Some(&back_to_pe()),
                )
                .await;
            } else {
                ctx.reply(&format!("✨ Preview:\n\n{sample}")).await;
            }
        }
        "pe_reset" => {
            edit(
                ctx,
                "🗑️ Remove <b>all</b> saved animated emoji?",
                Some(&crate::buttons::sub_markup(
                    "admin_emoji_reset",
                    None,
                    true,
                    &[],
                    json!({"inline_keyboard": [[
                        crate::keyboards::btn("✅ Yes, reset", "adm:pe_reset_yes"),
                        crate::keyboards::btn("❌ Cancel", "adm:pe")
                    ]]}),
                )),
            )
            .await;
        }
        "pe_reset_yes" => {
            REGISTRY
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .map
                .clear();
            emoji::save(&ctx.app.db);
            edit(
                ctx,
                &format!("✅ All saved emoji removed.\n\n{}", home_text()),
                Some(&home_markup()),
            )
            .await;
        }
        _ => {}
    }
}

fn utf16_slice(text: &str, offset: i64, length: i64) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let start = offset.max(0) as usize;
    let end = (start + length.max(0) as usize).min(units.len());
    if start >= units.len() {
        return String::new();
    }
    String::from_utf16_lossy(&units[start..end])
}

pub async fn handle_state(ctx: &Ctx, state: &str) {
    if state == "pe_add" {
        let mut found: std::collections::HashMap<String, String> = std::collections::HashMap::new();
        // Premium emoji can arrive in a text message or in a media caption.
        let source_text = if ctx.text.is_empty() {
            &ctx.caption
        } else {
            &ctx.text
        };
        for entity in &ctx.entities {
            if entity.get("type").and_then(|v| v.as_str()) != Some("custom_emoji") {
                continue;
            }
            let Some(id) = entity.get("custom_emoji_id").and_then(|v| v.as_str()) else {
                continue;
            };
            let offset = entity.get("offset").and_then(|v| v.as_i64()).unwrap_or(0);
            let length = entity.get("length").and_then(|v| v.as_i64()).unwrap_or(0);
            let fallback = utf16_slice(source_text, offset, length);
            if !id.is_empty() && !fallback.is_empty() {
                found.insert(norm(&fallback), id.to_string());
            }
        }
        // An animated emoji may also be sent as a sticker, which carries the
        // custom_emoji_id directly instead of a text entity.
        if let Some(sticker) = &ctx.sticker {
            if let Some((key, id)) = emoji::sticker_emoji(sticker) {
                found.insert(key, id);
            }
        }
        if found.is_empty() {
            ctx.reply_markup(
                "I found no animated emoji in that message. Send a message with Premium animated emoji, or /cancel to stop.",
                Some(&back_to_pe()),
            )
            .await;
            return;
        }
        let count = found.len();
        {
            let mut registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
            for (k, v) in &found {
                registry.map.insert(k.clone(), v.clone());
            }
        }
        emoji::save(&ctx.app.db);
        let names = found.keys().cloned().collect::<Vec<_>>().join(" ");
        let total = {
            let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
            registry.map.len()
        };
        ctx.reply_markup(
            &format!(
                "✅ Saved {count} emoji: {names}\nTotal: <b>{total}</b>. Send more, or /cancel when done."
            ),
            Some(&back_to_pe()),
        )
        .await;
        return;
    }

    if state == "pe_pack" {
        let text = ctx
            .text
            .trim()
            .split('?')
            .next()
            .unwrap_or("")
            .trim_end_matches('/');
        let re = Regex::new(r"(?:addemoji/|^)([A-Za-z0-9_]{3,64})/?$").ok();
        let name = re
            .and_then(|re| re.captures(text))
            .and_then(|c| c.get(1).map(|m| m.as_str().to_string()));
        let Some(name) = name else {
            ctx.reply_markup(
                "Send a link like https://t.me/addemoji/PackName",
                Some(&back_to_pe()),
            )
            .await;
            return;
        };
        let pack = match ctx.app.tg.get_sticker_set(&name).await {
            Ok(p) => p,
            Err(err) => {
                ctx.reply_markup(
                    &format!("❌ Could not read that pack: {}", esc(&err.to_string())),
                    Some(&back_to_pe()),
                )
                .await;
                return;
            }
        };
        let db = &ctx.app.db;
        let mut names: Vec<String> = db
            .get_setting("premium_emoji_packs", "")
            .split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        if !names.contains(&name) {
            names.push(name.clone());
        }
        db.set_setting("premium_emoji_packs", &names.join(","));
        let added = crate::premium::autoseed(&ctx.app).await;
        clear_state(ctx);
        emoji::save(db);
        let title = pack.get("title").and_then(|v| v.as_str()).unwrap_or(&name);
        let total = {
            let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
            registry.map.len()
        };
        let _ = added;
        ctx.reply_markup(
            &format!(
                "✅ Pack <b>{}</b> is now the bot's emoji set: <b>{total}</b> emoji saved.",
                esc(title)
            ),
            Some(&home_markup()),
        )
        .await;
    }
}
