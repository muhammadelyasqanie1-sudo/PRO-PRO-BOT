//! Update dispatch: guard (registration, bans, maintenance, force-join) then handlers.
use std::time::Duration;

use serde_json::{json, Value};

use crate::app::SharedApp;
use crate::handlers::{admin, buttons_admin, emoji_admin, user};
use crate::i18n::{t, t_all};
use crate::keyboards::join_keyboard;
use crate::membership;
use crate::ui::html_escape;

#[derive(Clone)]
pub struct Ctx {
    pub app: SharedApp,
    pub user_id: i64,
    pub chat_id: i64,
    pub first_name: String,
    pub username: String,
    pub lang: Option<String>,
    pub message_id: i64,
    pub text: String,
    pub caption: String,
    pub document: Option<Value>,
    pub sticker: Option<Value>,
    pub entities: Vec<Value>,
    pub callback_id: Option<String>,
    pub data: Option<String>,
}

impl Ctx {
    pub async fn reply(&self, text: &str) {
        self.reply_markup(text, None).await;
    }

    pub async fn reply_markup(&self, text: &str, markup: Option<&Value>) {
        let chat = json!(self.chat_id);
        // Callback-driven navigation stays inside the existing bot message.
        // When a screen has no action-specific keyboard, provide a consistent
        // inline route back to the main menu instead of leaving stale buttons.
        if self.callback_id.is_some() {
            let fallback = json!({"inline_keyboard": [[{
                "text": if self.app.lang_of(self.user_id).as_deref() == Some("dr") {
                    "🏠 منوی اصلی"
                } else {
                    "🏠 Main menu"
                },
                "callback_data": "bm:open:main"
            }]]});
            let keyboard = markup.or(Some(&fallback));
            match self
                .app
                .tg
                .edit_text(&chat, self.message_id, text, keyboard)
                .await
            {
                Ok(()) => return,
                Err(err) if err.is_not_modified() => return,
                Err(err) => {
                    // Do not create a second message when inline navigation
                    // cannot edit the tapped message; keep the one-message UI
                    // invariant and leave the failure visible in service logs.
                    log::warn!(
                        "editMessageText for {} failed; keeping the current message to avoid duplicates: {err}",
                        self.chat_id
                    );
                    return;
                }
            }
        }
        if let Err(err) = self.app.tg.send_message(&chat, text, markup).await {
            log::warn!("send_message to {} failed: {err}", self.chat_id);
        }
    }

    pub async fn answer(&self, text: Option<&str>, alert: bool) {
        if let Some(id) = &self.callback_id {
            let _ = self.app.tg.answer_callback(id, text, alert).await;
        }
    }

    pub fn is_admin(&self) -> bool {
        self.app.is_admin(self.user_id)
    }

    pub fn is_owner(&self) -> bool {
        self.app.is_owner(self.user_id)
    }

    pub async fn send_to(&self, chat_id: &Value, text: &str, markup: Option<&Value>) {
        let _ = self.app.tg.send_message(chat_id, text, markup).await;
    }
}

/// Ordinary users may press this many inline buttons per window. Rapid tapping
/// otherwise costs a database write, a screen edit and Bot API calls per press.
const CALLBACK_WINDOW: Duration = Duration::from_secs(5);
const CALLBACK_LIMIT: u32 = 20;
/// Administrators legitimately walk many screens quickly, so they get a much
/// higher ceiling that still stops a runaway or automated flood.
const CALLBACK_LIMIT_ADMIN: u32 = 300;
/// Ordinary users may send this many text messages or commands per window;
/// past it the bot stops replying so it cannot be flooded with /start or free
/// text.
const MESSAGE_WINDOW: Duration = Duration::from_secs(10);
const MESSAGE_LIMIT: u32 = 20;
/// Administrators drive the bot through commands during bulk work, so they
/// keep a much higher ceiling.
const MESSAGE_LIMIT_ADMIN: u32 = 300;

fn get_i64(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(|v| v.as_i64()).unwrap_or(0)
}

pub async fn handle_update(app: SharedApp, update: Value) {
    // Lightweight structured trace so a single user's update can be followed
    // through the logs without dumping the whole payload.
    let update_id = update.get("update_id").and_then(|v| v.as_i64());
    let kind = if update.get("callback_query").is_some() {
        "callback"
    } else if update.get("message").is_some() {
        "message"
    } else {
        "other"
    };
    log::info!("update_id={:?} kind={}", update_id, kind);
    if let Some(query) = update.get("callback_query") {
        let Some(from) = query.get("from") else {
            return;
        };
        if from
            .get("is_bot")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            return;
        }
        let message = query.get("message").cloned().unwrap_or(Value::Null);
        let chat = message.get("chat").cloned().unwrap_or(Value::Null);
        if chat.get("type").and_then(|v| v.as_str()) != Some("private") {
            return;
        }
        let ctx = Ctx {
            app: app.clone(),
            user_id: get_i64(from, "id"),
            chat_id: get_i64(&chat, "id"),
            first_name: from
                .get("first_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            username: from
                .get("username")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            lang: None,
            message_id: get_i64(&message, "message_id"),
            text: String::new(),
            caption: String::new(),
            document: None,
            sticker: None,
            entities: Vec::new(),
            callback_id: query.get("id").and_then(|v| v.as_str()).map(String::from),
            data: query.get("data").and_then(|v| v.as_str()).map(String::from),
        };
        let limit = if app.is_admin(ctx.user_id) {
            CALLBACK_LIMIT_ADMIN
        } else {
            CALLBACK_LIMIT
        };
        let (allowed, first_refusal) = app.callback_rate_ok(ctx.user_id, CALLBACK_WINDOW, limit);
        if !allowed {
            // Warn once per window: answering every dropped tap would itself be
            // the flood this guard exists to stop.
            if first_refusal {
                let lang = app.lang_of(ctx.user_id);
                ctx.answer(Some(&t(lang.as_deref(), "callback_rate_limited")), true)
                    .await;
            }
            return;
        }
        if !guard(&ctx).await {
            return;
        }
        handle_callback(&ctx).await;
        return;
    }
    let Some(message) = update.get("message") else {
        return;
    };
    let Some(from) = message.get("from") else {
        return;
    };
    if from
        .get("is_bot")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return;
    }
    let Some(chat) = message.get("chat") else {
        return;
    };
    if chat.get("type").and_then(|v| v.as_str()) != Some("private") {
        return;
    }
    let text = message
        .get("text")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let ctx = Ctx {
        app: app.clone(),
        user_id: get_i64(from, "id"),
        chat_id: get_i64(chat, "id"),
        first_name: from
            .get("first_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        username: from
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        lang: None,
        message_id: get_i64(message, "message_id"),
        text: text.clone(),
        caption: message
            .get("caption")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        document: message.get("document").cloned(),
        sticker: message.get("sticker").cloned(),
        entities: message
            .get("entities")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .chain(
                message
                    .get("caption_entities")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default(),
            )
            .collect(),
        callback_id: None,
        data: None,
    };
    let limit = if app.is_admin(ctx.user_id) {
        MESSAGE_LIMIT_ADMIN
    } else {
        MESSAGE_LIMIT
    };
    let (allowed, first_refusal) = app.message_rate_ok(ctx.user_id, MESSAGE_WINDOW, limit);
    if !allowed {
        if first_refusal {
            let lang = app.lang_of(ctx.user_id);
            ctx.reply(&t(lang.as_deref(), "message_rate_limited")).await;
        }
        return;
    }
    if !guard(&ctx).await {
        return;
    }
    handle_message(&ctx).await;
}

fn referrer_from(ctx: &Ctx) -> Option<i64> {
    let text = ctx.text.trim();
    if !text.starts_with("/start") {
        return None;
    }
    let mut parts = text.splitn(2, char::is_whitespace);
    let _ = parts.next();
    parts
        .next()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        .and_then(|s| s.parse::<i64>().ok())
}

/// Runs before every handler. Returns false when the update must stop here.
async fn guard(ctx: &Ctx) -> bool {
    let app = &ctx.app;
    let (row, _is_new, counted) = app.db.touch_user(
        ctx.user_id,
        &ctx.first_name,
        &ctx.username,
        referrer_from(ctx),
    );
    let row = match row {
        Some(row) => row,
        None => return false,
    };
    let lang = row.lang.clone();

    if counted {
        if let Some(referrer_id) = row.referrer_id {
            if let Some(referrer) = app.user(referrer_id) {
                let name = html_escape(if ctx.first_name.is_empty() {
                    "-"
                } else {
                    &ctx.first_name
                });
                let text = crate::i18n::fill(
                    &t(referrer.lang.as_deref(), "new_referral"),
                    &[("name", name)],
                );
                let _ = app.tg.send_message(&json!(referrer.id), &text, None).await;
            }
        }
    }

    if app.is_admin(ctx.user_id) {
        return true;
    }

    if row.is_banned {
        say(
            ctx,
            &match &lang {
                Some(l) => t(Some(l), "banned"),
                None => t_all("banned"),
            },
            None,
        )
        .await;
        return false;
    }

    if app.db.get_setting("maintenance", "") == "1" {
        say(
            ctx,
            &match &lang {
                Some(l) => t(Some(l), "maintenance"),
                None => t_all("maintenance"),
            },
            None,
        )
        .await;
        return false;
    }

    if ctx.data.as_deref() == Some("verify_join") {
        return true;
    }

    let missing = membership::missing_channels(app, ctx.user_id).await;
    if !missing.is_empty() {
        let text = match &lang {
            Some(l) => t(Some(l), "join_required"),
            None => t_all("join_required"),
        };
        let markup = join_keyboard(lang.as_deref(), &missing, lang.is_none());
        say(ctx, &text, Some(&markup)).await;
        return false;
    }
    true
}

async fn say(ctx: &Ctx, text: &str, markup: Option<&Value>) {
    if ctx.callback_id.is_some() {
        ctx.answer(None, false).await;
    }
    ctx.reply_markup(text, markup).await;
}

async fn handle_callback(ctx: &Ctx) {
    let data = ctx.data.clone().unwrap_or_default();
    if data == "verify_join" {
        user::on_verify(ctx).await;
    } else if data.starts_with("setlang:") || data.starts_with("lang:") {
        let code = data
            .split_once(':')
            .map(|(_, code)| code)
            .unwrap_or("")
            .to_string();
        user::on_set_language(ctx, &code).await;
    } else if let Some(rest) = data.strip_prefix("bm:") {
        buttons_admin::on_callback(ctx, rest).await;
    } else if let Some(rest) = data.strip_prefix("adm:") {
        let (action, arg) = match rest.split_once(':') {
            Some((a, b)) => (a.to_string(), b.to_string()),
            None => (rest.to_string(), String::new()),
        };
        if action.starts_with("pe") {
            emoji_admin::on_callback(ctx, &action, &arg).await;
        } else if matches!(
            action.as_str(),
            "api_keys"
                | "api_add"
                | "api_toggle"
                | "api_del"
                | "points"
                | "points_add"
                | "points_sub"
        ) {
            admin::extra_callback(ctx, &action, &arg).await;
        } else {
            admin::on_callback(ctx, &action, &arg).await;
        }
    } else if let Some(rest) = data.strip_prefix("number:") {
        // Most number-picker callbacks only edit the existing message; answer
        // the Telegram query first so the client spinner never stays active.
        // Release has its own success/failure alert in the handler.
        if !rest.starts_with("release:") {
            ctx.answer(None, false).await;
        }
        user::on_number_request(ctx, rest).await;
    } else if data == "ui:close" {
        user::on_close(ctx).await;
    } else {
        let lang = ctx.app.lang_of(ctx.user_id);
        ctx.answer(
            Some(&t(lang.as_deref(), "callback_unavailable")),
            true,
        )
        .await;
    }
}

async fn handle_message(ctx: &Ctx) {
    let text = ctx.text.trim();
    let command = text.split_whitespace().next().unwrap_or("");
    let command = command.split('@').next().unwrap_or("");

    match command {
        "/start" => {
            let session = ctx.app.session(ctx.user_id);
            ctx.app.save_session(
                ctx.user_id,
                crate::app::Session {
                    state: None,
                    ..session
                },
            );
            user::start(ctx).await;
            return;
        }
        "/help" => {
            user::help_cmd(ctx).await;
            return;
        }
        "/cancel" => {
            ctx.app.clear_session(ctx.user_id);
            user::cancel(ctx).await;
            return;
        }
        "/admin" => {
            admin::open_panel(ctx).await;
            return;
        }
        "/app" => {
            user::open_mini_app(ctx).await;
            return;
        }
        _ => {}
    }

    let session = ctx.app.session(ctx.user_id);
    if let Some(state) = session.state.clone() {
        if state == "number_prefix_search" {
            user::handle_prefix_search_state(ctx).await;
            return;
        }
        if state == "points_transfer_target" || state == "points_transfer_amount" {
            user::handle_points_state(ctx, &state).await;
            return;
        }
        if ctx.is_admin() {
            admin::handle_state(ctx, &state).await;
            return;
        }
        let mut stale = session;
        stale.state = None;
        ctx.app.save_session(ctx.user_id, stale);
    }

    if !ctx.text.is_empty() {
        user::route_text(ctx).await;
    }
}
