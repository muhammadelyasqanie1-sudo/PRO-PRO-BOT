//! Admin panel: stats, broadcast, ban/unban, force-join channels, admins, settings.
use std::time::Duration;

use serde_json::{json, Value};

use crate::app::SharedApp;
use crate::db::{BroadcastJob, Db};
use crate::i18n::{fill, t, DEFAULT_OTP_TEMPLATE};
use crate::keyboards::{
    admin_panel_keyboard, back_keyboard, confirm_broadcast_keyboard, number_service_keyboard,
    with_broadcast_controls,
};
use crate::telegram::Ctx;
use crate::ui::html_escape as esc;

const CANCEL_HINT: &str = "\n\nSend /cancel to abort.";

/// Keyboard of a built-in admin sub-screen; admins can edit it from the
/// universal button editor, and the historical layout stays as a fallback.
fn sub(id: &str, owner: bool, vars: &[(&str, String)], fallback: Value) -> Value {
    crate::buttons::sub_markup(id, None, owner, vars, fallback)
}

fn sub_rows(
    id: &str,
    owner: bool,
    vars: &[(&str, String)],
    fallback: Vec<Vec<Value>>,
) -> Vec<Vec<Value>> {
    crate::buttons::sub_rows(id, None, owner, vars, fallback)
}

/// Footer of the provider-review screen. The reject button's callback keeps the
/// pending number id through the `{id}` placeholder.
fn provider_review_rows(owner: bool, id: i64) -> Vec<Vec<Value>> {
    sub_rows(
        "admin_provider_review",
        owner,
        &[("id", id.to_string())],
        vec![
            vec![crate::keyboards::btn(
                "❌ Reject number",
                &format!("adm:provider_reject:{id}"),
            )],
            vec![crate::keyboards::btn(
                "⬅️ Pending list",
                "adm:provider_pending",
            )],
        ],
    )
}

fn prompt(action: &str) -> Option<String> {
    Some(match action {
        "user_info" => "Send a user's numeric ID or @username. / آی‌دی عددی یا نام کاربری کاربر را بفرستید.".into(),
        "ban" => "Send the numeric ID or @username of the user to ban. / آی‌دی یا نام کاربری کاربر را برای مسدودسازی بفرستید.".into(),
        "unban" => "Send the numeric ID or @username of the user to unban. / آی‌دی یا نام کاربری کاربر را برای رفع مسدودی بفرستید.".into(),
        "ch_add" => "Send the channel as <code>@username</code> or numeric ID. / نام کاربری یا آی‌دی عددی کانال را بفرستید.\nFor a private channel add an invite link: <code>-1001234567890 | https://t.me/+abc</code>\n\n⚠️ The bot must be an <b>administrator</b> of the channel, otherwise membership cannot be checked. / ربات باید مدیر کانال باشد.".into(),
        "ad_add" => "Send the numeric Telegram ID of the new admin. / آی‌دی عددی مدیر جدید را بفرستید.".into(),
        "support" => "Send the support link (https://t.me/...). Send <code>-</code> to remove it. / لینک پشتیبانی را بفرستید؛ برای حذف، <code>-</code> را ارسال کنید.".into(),
        "official" => "Send the official channel link (https://t.me/...). Send <code>-</code> to remove it. / لینک کانال رسمی را بفرستید؛ برای حذف، <code>-</code> را ارسال کنید.".into(),
        "broadcast" => "Send the message to broadcast (text, photo, video, document... anything). / پیام همگانی را بفرستید (متن، عکس، ویدیو یا فایل).".into(),
        _ => return None,
    })
}

async fn render_panel(ctx: &Ctx) -> (String, Value) {
    let maintenance = ctx.app.db.get_setting("maintenance", "") == "1";
    let stats = ctx.app.db.stats();
    let user = ctx.app.db.get_user(ctx.user_id).unwrap_or_default();
    let lang = user.lang.as_deref();
    let state = if maintenance {
        t(lang, "admin_on")
    } else {
        t(lang, "admin_off")
    };
    let text = format!(
        "{}\n{}: <b>{}</b>  ·  {}: <b>{}</b>\n{}: <b>{}</b>\n\n{}",
        t(lang, "admin_title"),
        t(lang, "admin_users"),
        stats.total,
        t(lang, "admin_active"),
        stats.active,
        t(lang, "admin_maintenance"),
        state,
        t(lang, "admin_select"),
    );
    (
        text,
        admin_panel_keyboard(maintenance, ctx.is_owner(), lang),
    )
}

/// Screens that only read state; logging them would drown the audit trail.
const AUDIT_READ_ONLY: &[&str] = &[
    "home",
    "stats",
    "num_stock",
    "channels",
    "admins",
    "services",
    "countries",
    "provider_pending",
    "provider_review",
    "api_keys",
    "audit",
    "buttons",
    "user_info",
    "crypto",
    "crypto_invoices",
    "crypto_history",
    "crypto_inv",
];

fn audit_action(action: &str) -> bool {
    !AUDIT_READ_ONLY.contains(&action)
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

pub async fn open_panel(ctx: &Ctx) {
    if !ctx.is_admin() {
        return;
    }
    let (text, markup) = render_panel(ctx).await;
    ctx.reply_markup(&text, Some(&markup)).await;
}

async fn show_home(ctx: &Ctx) {
    let (text, markup) = render_panel(ctx).await;
    edit(ctx, &text, Some(&markup)).await;
}

fn clear_state(ctx: &Ctx) {
    let mut session = ctx.app.session(ctx.user_id);
    session.state = None;
    ctx.app.save_session(ctx.user_id, session);
}

pub async fn extra_callback(ctx: &Ctx, action: &str, arg: &str) {
    crate::handlers::extra_admin::on_callback(ctx, action, arg).await;
}

pub async fn on_callback(ctx: &Ctx, action: &str, arg: &str) {
    if !ctx.is_admin() {
        ctx.answer(Some("Not authorized."), true).await;
        return;
    }
    ctx.answer(None, false).await;
    if audit_action(action) {
        ctx.app
            .db
            .log_action(ctx.user_id, &format!("adm:{action}"), arg);
    }
    let app = &ctx.app;
    let db = &app.db;
    let owner = ctx.is_owner();

    match action {
        "buttons" => {
            crate::handlers::buttons_admin::open_root(ctx).await;
        }
        "button_custom" => {
            if !owner {
                ctx.answer(
                    Some("Only the owner can edit button labels and emoji."),
                    true,
                )
                .await;
                return;
            }
            let mut session = app.session(ctx.user_id);
            session.state = Some("button_custom".into());
            app.save_session(ctx.user_id, session);
            edit(
                ctx,
                "✏️ <b>Button text & emoji editor</b>\nSend one line in this format:\n<code>menu_numbers | Get Number | دریافت شماره | 5368324170671202286</code>\n\nFields: button key | English text | Dari text | custom emoji ID. Use <code>-</code> for normal emoji/no premium icon.\nKeys: menu_numbers, menu_sessions, menu_withdraw, menu_2fa, menu_points, menu_invite, menu_language, menu_support, menu_about, menu_admin.\n\nSend /cancel to abort.",
                Some(&back_keyboard()),
            )
            .await;
        }
        "home" => {
            clear_state(ctx);
            show_home(ctx).await;
        }
        "close" => {
            clear_state(ctx);
            let _ = app
                .tg
                .delete_message(&json!(ctx.chat_id), ctx.message_id)
                .await;
        }
        "stats" => {
            let s = db.stats();
            let langs = if s.langs.is_empty() {
                "-".to_string()
            } else {
                s.langs
                    .iter()
                    .map(|(k, v)| {
                        if k.is_empty() || k == "-" {
                            format!("Not set ({v})")
                        } else {
                            format!("{}: {}", esc(k), v)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let text = format!(
                "📊 <b>Statistics</b>\n\n👥 Total users: <b>{}</b>\n🟢 Active (can receive messages): <b>{}</b>\n🚫 Banned: <b>{}</b>\n🆕 Joined today: <b>{}</b>\n📅 Joined last 7 days: <b>{}</b>\n🎁 Total referrals: <b>{}</b>\n🌐 Languages: {}",
                s.total, s.active, s.banned, s.today, s.week, s.referrals, langs
            );
            edit(
                ctx,
                &text,
                Some(&sub("admin_stats", owner, &[], back_keyboard())),
            )
            .await;
        }
        "user_info" | "ban" | "unban" | "ch_add" | "support" | "official" | "broadcast"
        | "otp_template" | "otp_buttons" => {
            let mut session = app.session(ctx.user_id);
            session.state = Some(action.to_string());
            app.save_session(ctx.user_id, session);
            match action {
                "otp_template" => {
                    let current = db.get_setting("otp_template", DEFAULT_OTP_TEMPLATE);
                    let markup = back_keyboard();
                    edit(
                        ctx,
                        &format!("📝 <b>Edit OTP message</b>\nSend the full template. Placeholders: {{service}}, {{country}}, {{number}}, {{code}}, {{time}}, {{language}}, {{message}}. Must include {{number}} and {{code}}.\n\nCurrent template:\n{}", esc(&current)),
                        Some(&markup),
                    )
                    .await;
                }
                "otp_buttons" => {
                    let current = db.get_setting(
                        "otp_button_config",
                        "📋 Copy code | 🤖 NUM BOT | https://t.me/",
                    );
                    let markup = back_keyboard();
                    edit(
                        ctx,
                        &format!("🔘 <b>Edit OTP buttons</b>\nSend: <code>Copy label | Bot label | https://t.me/YourBot</code>\nUse - instead of link to disable it.\n\nCurrent: {}", esc(&current)),
                        Some(&markup),
                    )
                    .await;
                }
                _ => {
                    let mut text = format!("{}{}", prompt(action).unwrap_or_default(), CANCEL_HINT);
                    let markup = if action == "broadcast" {
                        let base = sub("admin_broadcast", owner, &[], back_keyboard());
                        match db.broadcast_job() {
                            Some(job) => {
                                text.push_str(&format!(
                                    "\n\n📢 <b>Current broadcast: {}</b>\n✅ Delivered: <b>{}</b> · 🚫 Blocked: <b>{}</b> · ⚠️ Failed: <b>{}</b>",
                                    if job.paused() { "paused" } else { job.status.as_str() },
                                    job.sent, job.blocked, job.failed
                                ));
                                if let Some(queue) = app
                                    .db
                                    .latest_background_job("broadcast", "running")
                                    .or_else(|| app.db.latest_background_job("broadcast", "queued"))
                                    .or_else(|| app.db.latest_background_job("broadcast", "paused"))
                                {
                                    let percent = if queue.progress_total > 0 {
                                        queue.progress_current.saturating_mul(100)
                                            / queue.progress_total
                                    } else {
                                        0
                                    };
                                    text.push_str(&format!(
                                        "\n⏳ Queue: <b>{}/{}</b> ({percent}%) · Attempt <b>{}/{}</b>\n{}",
                                        queue.progress_current,
                                        queue.progress_total,
                                        queue.attempts,
                                        queue.max_attempts,
                                        esc(&queue.progress_message)
                                    ));
                                }
                                with_broadcast_controls(base, &job.status)
                            }
                            None => base,
                        }
                    } else {
                        back_keyboard()
                    };
                    edit(ctx, &text, Some(&markup)).await;
                }
            }
        }
        "otp_settings" => {
            let rows = sub_rows(
                "admin_otp_settings",
                owner,
                &[],
                vec![
                    vec![crate::keyboards::ib(
                        "📝 Edit OTP message",
                        Some("primary"),
                        &[("callback_data", json!("adm:otp_template"))],
                    )],
                    vec![crate::keyboards::ib(
                        "📋 Copy button label",
                        Some("primary"),
                        &[("callback_data", json!("adm:otp_copy_label"))],
                    )],
                    vec![crate::keyboards::ib(
                        "🤖 Bot button label",
                        Some("primary"),
                        &[("callback_data", json!("adm:otp_bot_label"))],
                    )],
                    vec![crate::keyboards::ib(
                        "🔗 Bot button link",
                        Some("primary"),
                        &[("callback_data", json!("adm:otp_bot_link"))],
                    )],
                    vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
                ],
            );
            edit(
                ctx,
                "📝 <b>OTP message settings</b>\n\nPlaceholders: {service}, {country}, {number}, {code}, {time}, {language}, {message}\nHTML formatting is supported.",
                Some(&json!({"inline_keyboard": rows})),
            )
            .await;
        }
        "otp_copy_label" | "otp_bot_label" | "otp_bot_link" => {
            let mut session = app.session(ctx.user_id);
            session.state = Some(action.to_string());
            app.save_session(ctx.user_id, session);
            let prompt = match action {
                "otp_copy_label" => "Send the Copy Code button text.",
                "otp_bot_label" => "Send the NUM BOT button text.",
                _ => "Send the bot link starting with https://t.me/",
            };
            edit(
                ctx,
                &format!("{prompt}{CANCEL_HINT}"),
                Some(&back_keyboard()),
            )
            .await;
        }
        "countries" => {
            let custom: Vec<String> = db
                .get_setting("custom_countries", "")
                .split('\n')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let mut rows: Vec<Vec<Value>> = custom
                .iter()
                .take(30)
                .map(|name| {
                    vec![crate::keyboards::btn(
                        &format!("🌐 {name}"),
                        "adm:country_info",
                    )]
                })
                .collect();
            if rows.is_empty() {
                rows.push(vec![crate::keyboards::btn(
                    "No custom countries / کشور سفارشی نیست",
                    "adm:country_info",
                )]);
            }
            rows.extend(sub_rows(
                "admin_countries",
                owner,
                &[],
                vec![
                    vec![crate::keyboards::btn(
                        "➕ Add country / افزودن کشور",
                        "adm:country_add",
                    )],
                    vec![crate::keyboards::btn(
                        "⬅️ Admin panel / پنل مدیریت",
                        "adm:home",
                    )],
                ],
            ));
            edit(
                ctx,
                "🌐 <b>Country management / مدیریت کشورها</b>\n\nBuilt-in countries are available when adding numbers. Add extra country names here; / نام کشور جدید را اضافه کنید.",
                Some(&json!({"inline_keyboard": rows})),
            )
            .await;
        }
        "country_info" => {
            edit(
                ctx,
                "Custom countries / کشورهای سفارشی are used in the Add Number flow. / در بخش افزودن شماره استفاده می‌شوند.",
                Some(&back_keyboard()),
            )
            .await;
        }
        "services" | "service_toggle" => {
            let mut candidates: Vec<String> = Vec::new();
            for v in db.get_setting("custom_services", "").split('\n') {
                if !v.is_empty() && !candidates.contains(&v.to_string()) {
                    candidates.push(v.to_string());
                }
            }
            for v in db.list_phone_number_services() {
                if !candidates.contains(&v) {
                    candidates.push(v);
                }
            }
            let mut notice = String::new();
            if action == "service_toggle" {
                if let Ok(index) = arg.parse::<usize>() {
                    if let Some(name) = candidates.get(index).cloned() {
                        let enabled = db.toggle_service_active(&name);
                        notice = format!(
                            "{}{}\n\n",
                            if enabled {
                                "✅ Activated: "
                            } else {
                                "⚪ Deactivated: "
                            },
                            esc(&name)
                        );
                    } else {
                        edit(
                            ctx,
                            "Service list changed. Reopen Services and try again.",
                            Some(&back_keyboard()),
                        )
                        .await;
                        return;
                    }
                }
            }
            let active = db.list_active_services();
            let rows: Vec<Vec<Value>> = candidates
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let on = active.iter().any(|a| a.eq_ignore_ascii_case(s));
                    vec![crate::keyboards::btn(
                        &format!("{} {s}", if on { "🟢" } else { "⚪" }),
                        &format!("adm:service_toggle:{i}"),
                    )]
                })
                .collect();
            let mut all = rows;
            all.extend(sub_rows(
                "admin_services",
                owner,
                &[],
                vec![
                    vec![crate::keyboards::btn("➕ Add service", "adm:service_add")],
                    vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
                ],
            ));
            edit(
                ctx,
                &format!(
                    "{notice}🧩 <b>Service visibility</b>\nOnly services marked 🟢 are shown to users. Tap a service to activate/deactivate it."
                ),
                Some(&json!({"inline_keyboard": all})),
            )
            .await;
        }
        "provider_sync" => {
            edit(
                ctx,
                "IVASMS account sync is active. New numbers are imported into the pending-review queue and are not public until an administrator approves them.",
                Some(&sub(
                    "admin_provider",
                    owner,
                    &[],
                    json!({"inline_keyboard": [
                        [crate::keyboards::btn("📥 Review pending", "adm:provider_pending")],
                        [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]
                    ]}),
                )),
            )
            .await;
        }
        "provider_pending" => {
            let groups = db.list_pending_provider_country_groups(100);
            let mut rows: Vec<Vec<Value>> = groups
                .iter()
                .map(|(country, count, _representative_id)| {
                    vec![crate::keyboards::btn(
                        &format!("🌍 {} · {} numbers", country, count),
                        &format!("adm:provider_country:{}", country),
                    )]
                })
                .collect();
            rows.extend(sub_rows(
                "admin_provider_pending",
                owner,
                &[],
                vec![
                    vec![crate::keyboards::btn(
                        "🔄 Provider sync",
                        "adm:provider_sync",
                    )],
                    vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
                ],
            ));
            let text = if groups.is_empty() {
                "📥 <b>No numbers awaiting approval.</b>\nUse Provider sync to check your IVASMS account."
            } else {
                "📥 <b>Pending numbers by country</b>\nSelect a country to approve or reject all its pending numbers together."
            };
            edit(ctx, text, Some(&json!({"inline_keyboard": rows}))).await;
        }
        "provider_country" => {
            let country = arg.trim();
            let count = db.count_pending_provider_country(country);
            let group = db
                .list_pending_provider_country_groups(200)
                .into_iter()
                .find(|(name, _, _)| name.eq_ignore_ascii_case(country));
            let Some((_, _, pending_id)) = group else {
                edit(ctx, "No pending numbers remain for this country.", Some(&json!({"inline_keyboard": [[crate::keyboards::btn("📥 Country list", "adm:provider_pending")]]}))).await;
                return;
            };
            let rows = vec![
                vec![crate::keyboards::btn(
                    "➕ Add this batch",
                    &format!("adm:provider_country_add:{pending_id}"),
                )],
                vec![crate::keyboards::btn(
                    "❌ Reject this batch",
                    &format!("adm:provider_country_reject:{pending_id}"),
                )],
                vec![crate::keyboards::btn(
                    "⬅️ Country list",
                    "adm:provider_pending",
                )],
            ];
            let body = format!("🌍 <b>{}</b>\n📥 Pending numbers: <b>{}</b>\n\nAdd this batch, then type the country name + emoji and service name + emoji yourself. Or reject the whole batch.", esc(country), count);
            edit(ctx, &body, Some(&json!({"inline_keyboard": rows}))).await;
        }
        "provider_country_add" => {
            let pending_id = arg.parse::<i64>().unwrap_or(0);
            let Some(item) = db.get_pending_provider_number(pending_id) else {
                edit(
                    ctx,
                    "This pending batch has already been reviewed.",
                    Some(&back_keyboard()),
                )
                .await;
                return;
            };
            let mut session = app.session(ctx.user_id);
            session.provider_pending_country = Some(item.country.clone());
            session.selected_country.clear();
            session.state = Some("provider_country_name".into());
            app.save_session(ctx.user_id, session);
            edit(ctx, &format!("🌍 Detected source group: <b>{}</b>\n📥 Pending numbers: <b>{}</b>\n\nType the country name with its emoji (example: 🇸🇦 Saudi Arabia).", esc(&item.country), db.count_pending_provider_country(&item.country)), Some(&back_keyboard())).await;
        }
        "provider_country_reject" => {
            let pending_id = arg.parse::<i64>().unwrap_or(0);
            let Some(item) = db.get_pending_provider_number(pending_id) else {
                edit(
                    ctx,
                    "This pending batch has already been reviewed.",
                    Some(&back_keyboard()),
                )
                .await;
                return;
            };
            let rejected = db.reject_pending_provider_country(&item.country);
            let msg = format!(
                "❌ Rejected <b>{}</b> pending numbers for <b>{}</b>.",
                rejected,
                esc(&item.country)
            );
            edit(ctx, &msg, Some(&json!({"inline_keyboard": [[crate::keyboards::btn("📥 Review other countries", "adm:provider_pending")], [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]]}))).await;
        }
        "provider_review" => {
            let id: i64 = arg.parse().unwrap_or(0);
            let Some(item) = db.get_pending_provider_number(id) else {
                edit(
                    ctx,
                    "This pending number was already reviewed or no longer exists.",
                    Some(&sub(
                        "admin_provider_result",
                        owner,
                        &[],
                        json!({"inline_keyboard": [
                            [crate::keyboards::btn("📥 Pending list", "adm:provider_pending")],
                            [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]
                        ]}),
                    )),
                )
                .await;
                return;
            };
            let active = db.list_active_services();
            let mut rows: Vec<Vec<Value>> = active
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    vec![crate::keyboards::btn(
                        s,
                        &format!("adm:provider_approve:{}:{}", item.id, i),
                    )]
                })
                .collect();
            let text = format!(
                "📱 <b>Review provider number #{}</b>\nNumber: <code>{}</code>\nRange/country: {}\n\nChoose the service only if this number is compatible. If no service is active, activate one in Services first.",
                item.id,
                esc(&item.number),
                esc(if item.range_name.is_empty() {
                    &item.country
                } else {
                    &item.range_name
                })
            );
            if active.is_empty() {
                rows = vec![vec![crate::keyboards::btn(
                    "🧩 Manage services",
                    "adm:services",
                )]];
                rows.extend(provider_review_rows(owner, item.id));
            } else {
                rows.extend(provider_review_rows(owner, item.id));
            }
            edit(ctx, &text, Some(&json!({"inline_keyboard": rows}))).await;
        }
        "provider_approve" => {
            let (raw_id, service_index) = arg.split_once(':').unwrap_or_default();
            let active = db.list_active_services();
            let id: i64 = raw_id.parse().unwrap_or(0);
            let index: usize = service_index.parse().unwrap_or(usize::MAX);
            if id == 0 || index >= active.len() {
                edit(
                    ctx,
                    "Choose an active service to approve this number.",
                    Some(&sub(
                        "admin_provider_result",
                        owner,
                        &[],
                        json!({"inline_keyboard": [
                            [crate::keyboards::btn("📥 Pending list", "adm:provider_pending")],
                            [crate::keyboards::btn("🧩 Manage services", "adm:services")]
                        ]}),
                    )),
                )
                .await;
                return;
            }
            let status = db.review_provider_number(id, &active[index]);
            let msg = match status.as_str() {
                "approved" => "✅ Number approved and added to stock.",
                "duplicate" => {
                    "ℹ️ This number already exists in stock; it was marked as duplicate."
                }
                _ => "This pending number was already reviewed.",
            };
            edit(
                ctx,
                msg,
                Some(&sub(
                    "admin_provider_result",
                    owner,
                    &[],
                    json!({"inline_keyboard": [
                        [crate::keyboards::btn("📥 Review more", "adm:provider_pending")],
                        [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]
                    ]}),
                )),
            )
            .await;
        }
        "provider_reject" => {
            let rejected = db.reject_provider_number(arg.parse().unwrap_or(0));
            edit(
                ctx,
                if rejected {
                    "❌ Number rejected."
                } else {
                    "This pending number was already reviewed."
                },
                Some(&sub(
                    "admin_provider_result",
                    owner,
                    &[],
                    json!({"inline_keyboard": [
                        [crate::keyboards::btn("📥 Review more", "adm:provider_pending")],
                        [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]
                    ]}),
                )),
            )
            .await;
        }
        "num_add" => {
            let mut session = app.session(ctx.user_id);
            session.num_add_service = None;
            session.num_add_country = None;
            app.save_session(ctx.user_id, session);
            let mut services: Vec<String> = Vec::new();
            for v in db.get_setting("custom_services", "").split('\n') {
                if !v.is_empty() && !services.contains(&v.to_string()) {
                    services.push(v.to_string());
                }
            }
            for v in db.list_phone_number_services() {
                if !services.contains(&v) {
                    services.push(v);
                }
            }
            edit(
                ctx,
                "📱 <b>Add a number</b>\nChoose the service:",
                Some(&number_service_keyboard(&services)),
            )
            .await;
        }
        "num_service" => {
            let service = arg.to_string();
            let mut session = app.session(ctx.user_id);
            session.num_add_service = Some(service.clone());
            session.num_add_country = None;
            app.save_session(ctx.user_id, session);
            let custom_countries: Vec<String> = db
                .get_setting("custom_countries", "")
                .split('\n')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let mut countries = db.country_stock(&service);
            for c in custom_countries {
                if !countries.contains(&c) {
                    countries.push(c);
                }
            }
            let mut rows: Vec<Vec<Value>> = countries
                .chunks(2)
                .map(|chunk| {
                    chunk
                        .iter()
                        .map(|name| {
                            let label: String = name.chars().take(60).collect();
                            crate::keyboards::btn(&label, &format!("adm:num_country:{name}"))
                        })
                        .collect()
                })
                .collect();
            rows.extend(sub_rows(
                "admin_number_country",
                owner,
                &[],
                vec![
                    vec![crate::keyboards::btn(
                        "➕ Add country / افزودن کشور",
                        "adm:country_add",
                    )],
                    vec![crate::keyboards::btn(
                        "⬅️ Admin panel / پنل مدیریت",
                        "adm:home",
                    )],
                ],
            ));
            let prompt_text = if countries.is_empty() {
                "No countries configured for this service yet. Add a country first / هنوز کشوری برای این سرویس ثبت نشده؛ ابتدا کشور اضافه کنید."
            } else {
                "Choose an existing country or add a new one / کشور موجود را انتخاب کنید یا کشور جدید اضافه کنید:"
            };
            edit(
                ctx,
                &format!(
                    "📱 <b>Service / سرویس:</b> {}\n{prompt_text}",
                    esc(&service)
                ),
                Some(&json!({"inline_keyboard": rows})),
            )
            .await;
        }
        "service_add" | "country_add" => {
            let mut session = app.session(ctx.user_id);
            session.state = Some(action.to_string());
            app.save_session(ctx.user_id, session);
            edit(
                ctx,
                if action == "service_add" {
                    "Send the new service name:"
                } else {
                    "Send the new country name:"
                },
                Some(&back_keyboard()),
            )
            .await;
        }
        "num_country" => {
            let mut session = app.session(ctx.user_id);
            let Some(service) = session.num_add_service.clone() else {
                edit(
                    ctx,
                    "Please start adding the number again.",
                    Some(&back_keyboard()),
                )
                .await;
                return;
            };
            session.num_add_country = Some(arg.to_string());
            session.state = Some("num_add_number".into());
            app.save_session(ctx.user_id, session);
            edit(
                ctx,
                &format!(
                    "📱 <b>{}</b> · <b>{}</b>\nSend one phone number, paste multiple numbers (one per line), or upload a UTF-8 .txt file with one number per line.\nNumbers starting with + are preserved; local numbers get a leading 0. Duplicates and invalid lines are skipped in bulk imports.\n\nSend /cancel to abort.",
                    esc(&service),
                    esc(arg)
                ),
                Some(&back_keyboard()),
            )
            .await;
        }
        "num_stock" => show_number_stock(ctx, owner).await,
        "crypto" | "crypto_rate" | "crypto_packages" | "crypto_invoices" | "crypto_history"
        | "crypto_inv" | "crypto_credit" | "crypto_reject" => {
            crate::handlers::crypto_admin::on_callback(ctx, action, arg).await;
        }
        "audit" => show_audit_log(ctx).await,
        "num_ttl" => {
            let current = db.number_ttl_minutes();
            db.set_number_ttl_minutes(ttl_next(current));
            show_number_stock(ctx, owner).await;
        }
        "num_release" => {
            let released = db.release_expired_numbers(db.number_ttl_minutes());
            if released > 0 {
                ctx.answer(
                    Some(&format!("🔄 Released {released} expired number(s).")),
                    true,
                )
                .await;
            }
            show_number_stock(ctx, owner).await;
        }
        "num_del" => {
            let id = arg.parse::<i64>().unwrap_or(0);
            if id <= 0 || db.delete_phone_number(id) == 0 {
                ctx.answer(Some("That number is no longer available."), true)
                    .await;
            }
            show_number_stock(ctx, owner).await;
        }
        "maint" => {
            let new = if db.get_setting("maintenance", "") == "1" {
                "0"
            } else {
                "1"
            };
            db.set_setting("maintenance", new);
            show_home(ctx).await;
        }
        "channels" => show_channels(ctx).await,
        "chdel" => {
            db.remove_channel(arg.parse().unwrap_or(0));
            app.clear_join_cache();
            show_channels(ctx).await;
        }
        "admins" => {
            if !owner {
                ctx.answer(Some("Only the owner can manage admins."), true)
                    .await;
                return;
            }
            show_admins(ctx).await;
        }
        "ad_add" => {
            if !owner {
                ctx.answer(Some("Only the owner can manage admins."), true)
                    .await;
                return;
            }
            let mut session = app.session(ctx.user_id);
            session.state = Some("ad_add".into());
            app.save_session(ctx.user_id, session);
            edit(
                ctx,
                &format!("{}{CANCEL_HINT}", prompt("ad_add").unwrap_or_default()),
                Some(&back_keyboard()),
            )
            .await;
        }
        "ad_del" => {
            if !owner {
                ctx.answer(Some("Only the owner can manage admins."), true)
                    .await;
                return;
            }
            db.remove_admin(arg.parse().unwrap_or(0));
            show_admins(ctx).await;
        }
        "bc_no" => {
            let mut session = app.session(ctx.user_id);
            session.bc_source = None;
            app.save_session(ctx.user_id, session);
            edit(ctx, "Broadcast cancelled.", Some(&back_keyboard())).await;
        }
        "bc_yes" => start_broadcast(ctx).await,
        "bc_pause" => {
            if db.broadcast_job().is_none() {
                edit(
                    ctx,
                    "There is no broadcast to pause.",
                    Some(&back_keyboard()),
                )
                .await;
                return;
            }
            app.request_broadcast_pause();
            edit(
                ctx,
                "⏸ Pausing the broadcast after the current message. Its progress is saved, so you can resume it here or after a restart.",
                Some(&back_keyboard()),
            )
            .await;
        }
        "bc_resume" => resume_broadcast(ctx).await,
        "bc_discard" => {
            for status in ["paused", "queued", "failed"] {
                if let Some(queued) = db.latest_background_job("broadcast", status) {
                    db.cancel_background_job(queued.id);
                }
            }
            db.clear_broadcast_job();
            app.clear_broadcast_pause();
            edit(ctx, "🗑️ Broadcast job discarded.", Some(&back_keyboard())).await;
        }
        _ => {}
    }
}

/// Auto-release choices cycled by the numbers screen.
const TTL_STEPS: [i64; 7] = [0, 5, 10, 20, 30, 60, 120];

fn ttl_label(minutes: i64) -> String {
    if minutes == 0 {
        "OFF".into()
    } else {
        format!("{minutes}m")
    }
}

fn ttl_next(minutes: i64) -> i64 {
    TTL_STEPS
        .iter()
        .position(|step| *step == minutes)
        .map(|index| TTL_STEPS[(index + 1) % TTL_STEPS.len()])
        .unwrap_or(crate::db::Db::DEFAULT_TTL_MINUTES)
}

async fn show_audit_log(ctx: &Ctx) {
    let entries = ctx.app.db.recent_audit(20);
    let mut lines = vec!["📜 <b>Audit log / لاگ مدیریت</b>".to_string()];
    if entries.is_empty() {
        lines.push("<i>No admin actions recorded yet. / هنوز اقدامی ثبت نشده است.</i>".into());
    }
    for entry in &entries {
        let when = entry
            .created_at
            .get(..16)
            .unwrap_or(&entry.created_at)
            .replace('T', " ");
        let detail = if entry.detail.is_empty() {
            String::new()
        } else {
            format!(" · <code>{}</code>", esc(&entry.detail))
        };
        lines.push(format!(
            "<code>{when}</code> · <code>{}</code> · {}{detail}",
            entry.actor_id,
            esc(&entry.action)
        ));
    }
    edit(
        ctx,
        &lines.join("\n"),
        Some(&json!({"inline_keyboard": [
            [crate::keyboards::btn("📊 Stats", "adm:stats")],
            [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]
        ]})),
    )
    .await;
}

async fn show_number_stock(ctx: &Ctx, owner: bool) {
    let db = &ctx.app.db;
    let numbers = db.list_available_numbers(None, None, None);
    let assigned = db.assigned_count();
    let ttl = db.number_ttl_minutes();
    let lifecycle = format!(
        "🟢 Available: <b>{}</b>  ·  🔒 Assigned: <b>{}</b>\n🕒 Auto-release / آزادسازی خودکار: <b>{}</b>",
        numbers.len(),
        assigned,
        ttl_label(ttl)
    );
    let lifecycle_row = vec![
        crate::keyboards::btn(&format!("🕒 TTL: {}", ttl_label(ttl)), "adm:num_ttl"),
        crate::keyboards::btn("🔄 Release expired", "adm:num_release"),
    ];
    if numbers.is_empty() {
        edit(
            ctx,
            &format!("📱 <b>Available numbers</b>\n{lifecycle}\n\nNo numbers in stock."),
            Some(&sub(
                "admin_numbers",
                owner,
                &[],
                json!({"inline_keyboard": [
                    [crate::keyboards::btn("➕ Add number", "adm:num_add")],
                    lifecycle_row,
                    [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]
                ]}),
            )),
        )
        .await;
        return;
    }
    let mut rows: Vec<Vec<Value>> = numbers
        .iter()
        .map(|n| {
            let label: String =
                format!("🗑️ #{} {} · {} · {}", n.id, n.service, n.country, n.number)
                    .chars()
                    .take(60)
                    .collect();
            vec![crate::keyboards::btn(
                &label,
                &format!("adm:num_del:{}", n.id),
            )]
        })
        .collect();
    rows.extend(sub_rows(
        "admin_numbers",
        owner,
        &[],
        vec![
            vec![crate::keyboards::btn("➕ Add number", "adm:num_add")],
            lifecycle_row,
            vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
        ],
    ));
    edit(
        ctx,
        &format!("📱 <b>Available numbers</b>\n{lifecycle}\n\nTap a number to remove it."),
        Some(&json!({"inline_keyboard": rows})),
    )
    .await;
}

async fn show_channels(ctx: &Ctx) {
    let channels = ctx.app.db.list_channels();
    let lines = if channels.is_empty() {
        "No force-join channels configured.".to_string()
    } else {
        channels
            .iter()
            .map(|c| format!("• {} (<code>{}</code>)", esc(&c.title), c.chat_id))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let mut rows: Vec<Vec<Value>> = channels
        .iter()
        .map(|c| {
            let label: String = format!("🗑️ Remove {}", c.title).chars().take(60).collect();
            vec![crate::keyboards::btn(
                &label,
                &format!("adm:chdel:{}", c.chat_id),
            )]
        })
        .collect();
    rows.extend(sub_rows(
        "admin_channels",
        true,
        &[],
        vec![
            vec![crate::keyboards::btn("➕ Add channel", "adm:ch_add")],
            vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
        ],
    ));
    edit(
        ctx,
        &format!("📢 <b>Force-join channels</b>\n\n{lines}"),
        Some(&json!({"inline_keyboard": rows})),
    )
    .await;
}

async fn show_admins(ctx: &Ctx) {
    let admins = ctx.app.db.list_admins();
    let owner_id = ctx.app.settings.owner_id;
    let mut lines = vec![format!("👤 <code>{owner_id}</code> (owner)")];
    for a in &admins {
        lines.push(format!("• <code>{a}</code>"));
    }
    let mut rows: Vec<Vec<Value>> = admins
        .iter()
        .map(|a| {
            vec![crate::keyboards::btn(
                &format!("🗑️ Remove {a}"),
                &format!("adm:ad_del:{a}"),
            )]
        })
        .collect();
    rows.extend(sub_rows(
        "admin_admins",
        true,
        &[],
        vec![
            vec![crate::keyboards::btn("➕ Add admin", "adm:ad_add")],
            vec![crate::keyboards::btn("⬅️ Admin panel", "adm:home")],
        ],
    ));
    edit(
        ctx,
        &format!("👤 <b>Admins</b>\n\n{}", lines.join("\n")),
        Some(&json!({"inline_keyboard": rows})),
    )
    .await;
}

pub async fn handle_state(ctx: &Ctx, state: &str) {
    // Record the flow without its content: these states carry pasted numbers,
    // API keys and broadcast text.
    ctx.app
        .db
        .log_action(ctx.user_id, &format!("state:{state}"), "");
    if state.starts_with("crypto_") {
        crate::handlers::crypto_admin::handle_state(ctx, state).await;
        return;
    }
    if state.starts_with("pe") {
        crate::handlers::emoji_admin::handle_state(ctx, state).await;
        return;
    }
    if matches!(state, "api_add" | "points_add" | "points_sub") {
        crate::handlers::extra_admin::handle_state(ctx, state).await;
        return;
    }
    if state.starts_with("bmf:") || state.starts_with("bmm:") {
        crate::handlers::buttons_admin::handle_state(ctx, state).await;
        return;
    }
    let app = &ctx.app;
    let db = &app.db;
    let text = ctx.text.trim().to_string();

    if state == "button_custom" {
        if !ctx.is_owner() {
            clear_state(ctx);
            return;
        }
        let parts: Vec<&str> = text.split('|').map(|p| p.trim()).collect();
        let allowed = [
            "menu_numbers",
            "menu_sessions",
            "menu_withdraw",
            "menu_2fa",
            "menu_points",
            "menu_invite",
            "menu_language",
            "menu_support",
            "menu_about",
            "menu_admin",
        ];
        if parts.len() != 4
            || !allowed.contains(&parts[0])
            || parts[1].is_empty()
            || parts[2].is_empty()
            || (parts[3] != "-" && !parts[3].chars().all(|c| c.is_ascii_digit()))
        {
            ctx.reply("Invalid format. Use: <code>button_key | English text | Dari text | custom emoji ID</code>. Send /cancel to abort.")
                .await;
            return;
        }
        let mut custom: serde_json::Map<String, Value> =
            serde_json::from_str::<Value>(&db.get_setting("button_customizations", "{}"))
                .ok()
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
        custom.insert(
            parts[0].to_string(),
            json!({
                "en": parts[1].chars().take(50).collect::<String>(),
                "dr": parts[2].chars().take(50).collect::<String>(),
                "emoji_id": if parts[3] == "-" { String::new() } else { parts[3].to_string() },
            }),
        );
        let value = Value::Object(custom);
        db.set_setting("button_customizations", &value.to_string());
        crate::keyboards::set_button_customizations(&value);
        crate::i18n::apply_button_customizations(&value);
        crate::buttons::rename_key(
            db,
            parts[0],
            parts[1],
            parts[2],
            if parts[3] == "-" { "" } else { parts[3] },
        );
        clear_state(ctx);
        ctx.reply_markup(
            "✅ Button text and emoji saved. Send /start to refresh your menu.\n\nFor premium emoji, enter its numeric custom_emoji_id, not the sticker-pack link.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    }

    if state == "broadcast" {
        clear_state(ctx);
        let mut session = app.session(ctx.user_id);
        session.bc_source = Some((ctx.chat_id, ctx.message_id));
        app.save_session(ctx.user_id, session);
        let total = db.broadcast_targets().len();
        let markup = confirm_broadcast_keyboard();
        let _ = app
            .tg
            .call(
                "sendMessage",
                json!({
                    "chat_id": ctx.chat_id,
                    "text": format!("📢 Send the message above to <b>{total}</b> users?"),
                    "parse_mode": "HTML",
                    "reply_to_message_id": ctx.message_id,
                    "reply_markup": markup,
                }),
            )
            .await;
        return;
    }

    if text.is_empty() && !(state == "num_add_number" && ctx.document.is_some()) {
        ctx.reply("Please send text, or upload a .txt file when importing numbers.")
            .await;
        return;
    }

    match state {
        "otp_template" => {
            if text.chars().count() > 3000 || !text.contains("{number}") || !text.contains("{code}")
            {
                ctx.reply(
                    "Template must be under 3000 characters and include {number} and {code}.",
                )
                .await;
                return;
            }
            db.set_setting("otp_template", &text);
            clear_state(ctx);
            ctx.reply_markup("✅ OTP message template saved.", Some(&back_keyboard()))
                .await;
        }
        "otp_buttons" => {
            let parts: Vec<&str> = text.split('|').map(|p| p.trim()).collect();
            if parts.len() != 3
                || parts[0].is_empty()
                || parts[1].is_empty()
                || (parts[2] != "-" && !crate::app::valid_url(parts[2]))
            {
                ctx.reply("Format: Copy label | Bot label | https://t.me/YourBot (or -)")
                    .await;
                return;
            }
            db.set_setting("otp_button_config", &text);
            clear_state(ctx);
            ctx.reply_markup("✅ OTP button settings saved.", Some(&back_keyboard()))
                .await;
        }
        "otp_copy_label" | "otp_bot_label" | "otp_bot_link" => {
            if text.chars().count() > 3000 || text.chars().count() < 2 {
                ctx.reply("Please send text between 2 and 3000 characters.")
                    .await;
                return;
            }
            if state == "otp_bot_link" && !text.starts_with("https://t.me/") {
                ctx.reply("The bot link must start with https://t.me/")
                    .await;
                return;
            }
            let mut config: Vec<String> = db
                .get_setting(
                    "otp_button_config",
                    "📋 Copy code | 🤖 NUM BOT | https://t.me/",
                )
                .split('|')
                .map(|s| s.trim().to_string())
                .collect();
            while config.len() < 3 {
                config.push(String::new());
            }
            let index = match state {
                "otp_copy_label" => 0,
                "otp_bot_label" => 1,
                _ => 2,
            };
            config[index] = text;
            db.set_setting("otp_button_config", &config.join(" | "));
            clear_state(ctx);
            ctx.reply_markup("✅ OTP setting saved.", Some(&back_keyboard()))
                .await;
        }
        "provider_country_name" => {
            if !(2..=60).contains(&text.chars().count()) {
                ctx.reply("Send a country name with its emoji (2–60 characters).")
                    .await;
                return;
            }
            let mut session = app.session(ctx.user_id);
            session.selected_country = text.clone();
            session.state = Some("provider_service_name".into());
            app.save_session(ctx.user_id, session);
            ctx.reply("Now type the service name with its emoji (example: 📱 WhatsApp).")
                .await;
        }
        "provider_service_name" => {
            if !(2..=40).contains(&text.chars().count()) {
                ctx.reply("Send a service name with its emoji (2–40 characters).")
                    .await;
                return;
            }
            let mut session = app.session(ctx.user_id);
            let Some(source_country) = session.provider_pending_country.clone() else {
                clear_state(ctx);
                ctx.reply(
                    "Approval session expired. Open Provider → Review pending and start again.",
                )
                .await;
                return;
            };
            let display_country = session.selected_country.trim().to_string();
            if display_country.is_empty() {
                clear_state(ctx);
                ctx.reply("Country name is missing. Start the approval again.")
                    .await;
                return;
            }
            let (approved, duplicates) =
                db.approve_pending_provider_country_as(&source_country, &display_country, &text);
            session.state = None;
            session.provider_pending_country = None;
            session.selected_country.clear();
            app.save_session(ctx.user_id, session);
            ctx.reply_markup(
                &format!("✅ <b>Batch approval complete</b>\n🌍 Country: <b>{}</b>\n🧩 Service: <b>{}</b>\n📥 Added to public stock: <b>{}</b>\n♻️ Duplicates skipped: <b>{}</b>", esc(&display_country), esc(&text), approved, duplicates),
                Some(&json!({"inline_keyboard": [[crate::keyboards::btn("📥 Review other countries", "adm:provider_pending")], [crate::keyboards::btn("⬅️ Admin panel", "adm:home")]]})),
            ).await;
        }
        "service_add" | "country_add" => {
            let count = text.chars().count();
            if !(2..=40).contains(&count) {
                ctx.reply("Please send a name between 2 and 40 characters.")
                    .await;
                return;
            }
            let key = if state == "service_add" {
                "custom_services"
            } else {
                "custom_countries"
            };
            let mut values: Vec<String> = db
                .get_setting(key, "")
                .split('\n')
                .filter(|v| !v.is_empty())
                .map(|v| v.to_string())
                .collect();
            if !values.iter().any(|v| v.eq_ignore_ascii_case(&text)) {
                values.push(text.clone());
                db.set_setting(key, &values.join("\n"));
            }
            clear_state(ctx);
            ctx.reply_markup(
                &format!(
                    "✅ Added: <b>{}</b>. Reopen Add number to see it.",
                    esc(&text)
                ),
                Some(&back_keyboard()),
            )
            .await;
        }
        "num_add_number" => {
            let session = app.session(ctx.user_id);
            let (Some(service), Some(country)) = (
                session.num_add_service.clone(),
                session.num_add_country.clone(),
            ) else {
                clear_state(ctx);
                ctx.reply_markup(
                    "Please start adding the number again.",
                    Some(&back_keyboard()),
                )
                .await;
                return;
            };
            let mut source_text = text.clone();
            let uploaded = ctx.document.is_some();
            if let Some(document) = &ctx.document {
                let filename = document
                    .get("file_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_lowercase();
                if !filename.ends_with(".txt") {
                    ctx.reply("Please upload a plain .txt file with one phone number per line.")
                        .await;
                    return;
                }
                if document
                    .get("file_size")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    > 1_000_000
                {
                    ctx.reply("The .txt file must be smaller than 1 MB.").await;
                    return;
                }
                let file_id = document
                    .get("file_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let path = match app.tg.get_file_path(file_id).await {
                    Ok(p) => p,
                    Err(e) => {
                        log::warn!("getFile failed: {e}");
                        ctx.reply("Could not read that file. Save it as UTF-8 text and try again.")
                            .await;
                        return;
                    }
                };
                match app.tg.download_file(&path).await {
                    Ok(bytes) => {
                        match String::from_utf8(bytes) {
                            Ok(decoded) => {
                                source_text = decoded.trim_start_matches('\u{feff}').to_string()
                            }
                            Err(_) => {
                                ctx.reply("Could not read that file. Save it as UTF-8 text and try again.")
                                .await;
                                return;
                            }
                        }
                    }
                    Err(_) => {
                        ctx.reply("Could not read that file. Save it as UTF-8 text and try again.")
                            .await;
                        return;
                    }
                }
            }
            let lines: Vec<String> = source_text
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .collect();
            if lines.is_empty() {
                ctx.reply("No phone numbers found. Send one number per line, or upload a non-empty .txt file.")
                    .await;
                return;
            }
            let mut normalized = Vec::new();
            let mut invalid = 0;
            let mut duplicate_in_batch = 0;
            for line in &lines {
                let number: String = line
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join("")
                    .replace(['-', '(', ')', '.'], "");
                let valid_chars = number.chars().all(|c| c == '+' || c.is_ascii_digit());
                if number.is_empty()
                    || !valid_chars
                    || number.matches('+').count() > 1
                    || (number.contains('+') && !number.starts_with('+'))
                {
                    invalid += 1;
                    continue;
                }
                let digits: String = number.chars().filter(|c| c.is_ascii_digit()).collect();
                if digits.len() < 7 || digits.len() > 20 {
                    invalid += 1;
                    continue;
                }
                let mut number = number;
                if !number.starts_with('0') && !number.starts_with('+') {
                    number = format!("0{number}");
                }
                let number: String = number.chars().take(30).collect();
                if normalized.contains(&number) {
                    duplicate_in_batch += 1;
                    continue;
                }
                normalized.push(number);
            }
            let is_bulk = uploaded || lines.len() > 1;
            if !is_bulk && invalid > 0 {
                ctx.reply("Number looks invalid. Send 7–20 digits, optionally starting with +. Try again or /cancel.")
                    .await;
                return;
            }
            let (added, duplicate_in_db) = if normalized.is_empty() {
                (0, 0)
            } else {
                db.add_phone_numbers_bulk(&service, &country, &normalized)
            };
            let duplicates = duplicate_in_batch + duplicate_in_db;
            if !is_bulk && added == 0 {
                ctx.reply("That number already exists. Send another or /cancel.")
                    .await;
                return;
            }
            if added > 0 {
                clear_state(ctx);
                let mut session = app.session(ctx.user_id);
                session.num_add_service = None;
                session.num_add_country = None;
                app.save_session(ctx.user_id, session);
            }
            let text = format!(
                "✅ <b>Number import result</b>\n📱 Service: <b>{}</b>\n🌐 Country: <b>{}</b>\n➕ Added: <b>{added}</b>\n🔄 Duplicates skipped: <b>{duplicates}</b>\n⚠️ Invalid lines skipped: <b>{invalid}</b>{}",
                esc(&service),
                esc(&country),
                if added == 0 {
                    "\n\nSend another number list or /cancel."
                } else {
                    ""
                }
            );
            if added > 0 {
                ctx.reply_markup(&text, Some(&back_keyboard())).await;
            } else {
                ctx.reply(&text).await;
            }
        }
        "user_info" | "ban" | "unban" => {
            let Some(target) = db.find_user(&text) else {
                ctx.reply("User not found. They must have started the bot. Try again or /cancel.")
                    .await;
                return;
            };
            let reply = match state {
                "user_info" => format!(
                    "🔍 <b>User</b>\n\n🆔 <code>{}</code>\n🏷️ {}\n🌐 {}\n🌐 Language: {}\n👥 Referrals: {}  ·  Invited by: {}\n🚫 Banned: {}  ·  🟢 Active: {}\n📅 Joined: {}\n👁️ Last seen: {}",
                    target.id,
                    esc(if target.first_name.is_empty() { "-" } else { &target.first_name }),
                    if target.username.is_empty() {
                        "-".to_string()
                    } else {
                        format!("@{}", esc(&target.username))
                    },
                    esc(target.lang.as_deref().unwrap_or("-")),
                    target.referrals,
                    target.referrer_id.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
                    if target.is_banned { "yes" } else { "no" },
                    if target.is_active { "yes" } else { "no (blocked the bot)" },
                    target.joined_at,
                    target.last_seen,
                ),
                "ban" => {
                    if ctx.app.is_owner(target.id) || db.is_admin(target.id) {
                        "You cannot ban an admin.".to_string()
                    } else {
                        db.set_banned(target.id, true);
                        format!("🚫 User <code>{}</code> banned.", target.id)
                    }
                }
                _ => {
                    db.set_banned(target.id, false);
                    format!("✅ User <code>{}</code> unbanned.", target.id)
                }
            };
            clear_state(ctx);
            ctx.reply_markup(&reply, Some(&back_keyboard())).await;
        }
        "ad_add" => {
            if !ctx.is_owner() {
                clear_state(ctx);
                return;
            }
            let Ok(id) = text.parse::<i64>() else {
                ctx.reply("Send a numeric Telegram ID, or /cancel.").await;
                return;
            };
            db.add_admin(id);
            clear_state(ctx);
            ctx.reply_markup(
                &format!("👤 <code>{id}</code> is now an admin."),
                Some(&back_keyboard()),
            )
            .await;
        }
        "support" | "official" => {
            let key = if state == "support" {
                "support_link"
            } else {
                "official_link"
            };
            let reply = if text == "-" {
                db.set_setting(key, "");
                "Link removed.".to_string()
            } else if crate::app::valid_url(&text) {
                db.set_setting(key, &text);
                "✅ Link saved.".to_string()
            } else {
                ctx.reply("Please send a valid link starting with https://, or /cancel.")
                    .await;
                return;
            };
            clear_state(ctx);
            ctx.reply_markup(&reply, Some(&back_keyboard())).await;
        }
        "ch_add" => {
            let (done, reply) = add_channel(ctx, &text).await;
            if done {
                clear_state(ctx);
            }
            if done {
                ctx.reply_markup(&reply, Some(&back_keyboard())).await;
            } else {
                ctx.reply(&reply).await;
            }
        }
        _ => {}
    }
}

async fn add_channel(ctx: &Ctx, text: &str) -> (bool, String) {
    let mut parts = text.splitn(2, '|').map(|p| p.trim().to_string());
    let reference = parts.next().unwrap_or_default();
    let link = parts.next().unwrap_or_default();
    let is_numeric_id = !reference.is_empty()
        && reference
            .trim_start_matches('-')
            .chars()
            .all(|c| c.is_ascii_digit());
    let target = if is_numeric_id || reference.starts_with('@') {
        reference.clone()
    } else {
        format!("@{reference}")
    };
    let chat = match ctx.app.tg.get_chat(&target).await {
        Ok(chat) => chat,
        Err(err) => {
            return (
                false,
                format!(
                    "Could not find that chat: {}\nTry again or /cancel.",
                    esc(&err.to_string())
                ),
            )
        }
    };
    let chat_id = chat.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let title = chat
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let username = chat.get("username").and_then(|v| v.as_str()).unwrap_or("");
    let mut link = link;
    if link.is_empty() {
        link = if !username.is_empty() {
            format!("https://t.me/{username}")
        } else {
            chat.get("invite_link")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string()
        };
    }
    if link.is_empty() {
        return (
            false,
            "This channel has no public username. Send it with an invite link:\n<code>-1001234567890 | https://t.me/+abc</code>".into(),
        );
    }
    let bot_is_admin = match ctx.app.tg.chat_member(chat_id, ctx.app.tg.id).await {
        Ok((status, _)) => status == "administrator" || status == "creator",
        Err(_) => false,
    };
    let title = if title.is_empty() {
        chat_id.to_string()
    } else {
        title
    };
    ctx.app.db.add_channel(chat_id, &title, &link);
    ctx.app.clear_join_cache();
    let warning = if bot_is_admin {
        ""
    } else {
        "\n\n⚠️ The bot is NOT an admin there yet — add it as admin or the check is skipped."
    };
    (true, format!("✅ Added <b>{}</b>.{warning}", esc(&title)))
}

async fn start_broadcast(ctx: &Ctx) {
    let session = ctx.app.session(ctx.user_id);
    let Some((src_chat, src_msg)) = session.bc_source else {
        edit(
            ctx,
            "Nothing to broadcast. Start again from the panel.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    };
    let app = ctx.app.clone();
    if app.db.broadcast_job().is_some() || app.db.has_open_background_job("broadcast") {
        edit(
            ctx,
            "⏳ Another broadcast is already queued, running, or paused. Finish or discard it first.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    }

    let mut session = app.session(ctx.user_id);
    session.bc_source = None;
    app.save_session(ctx.user_id, session);
    app.clear_broadcast_pause();
    let job = BroadcastJob::new(src_chat, src_msg, ctx.chat_id);
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let key = format!("broadcast:{}:{}:{nonce}", ctx.chat_id, src_msg);
    let payload = format!(
        "{{\"src_chat\":{src_chat},\"src_msg\":{src_msg},\"admin_chat\":{}}}",
        ctx.chat_id
    );
    if let Err(error) = app.db.enqueue_broadcast_job(&job, &key, &payload) {
        log::error!("Could not enqueue broadcast: {error}");
        edit(
            ctx,
            "The broadcast could not be queued. Please try again.",
            Some(&back_keyboard()),
        )
        .await;
        return;
    }

    edit(
        ctx,
        "📢 Broadcast queued… it will start in the background. Progress is saved and the job can recover after a restart.",
        None,
    )
    .await;
}

/// Continue a paused job from the last delivered user id.
async fn resume_broadcast(ctx: &Ctx) {
    let app = ctx.app.clone();
    let Some(mut job) = app.db.broadcast_job() else {
        edit(ctx, "Nothing to resume.", Some(&back_keyboard())).await;
        return;
    };
    if !job.paused() {
        edit(ctx, "The broadcast is not paused.", Some(&back_keyboard())).await;
        return;
    }

    app.clear_broadcast_pause();
    let queue_id = app
        .db
        .latest_background_job("broadcast", "paused")
        .filter(|queued| app.db.resume_background_job(queued.id))
        .map(|queued| queued.id);

    if queue_id.is_none() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let key = format!("broadcast-resume:{}:{nonce}", job.admin_chat);
        if let Err(error) = app.db.enqueue_background_job("broadcast", &key, "{}", 5) {
            log::error!("Could not resume broadcast queue entry: {error}");
            edit(
                ctx,
                "The broadcast could not be resumed. Please try again.",
                Some(&back_keyboard()),
            )
            .await;
            return;
        }
    }

    job.status = Db::BROADCAST_RUNNING.to_string();
    app.db.save_broadcast_job(&job);
    edit(
        ctx,
        "▶️ Broadcast resumed and returned to the background queue.",
        None,
    )
    .await;
}

/// Send the job's message to every remaining target, saving progress after each
/// one so a pause, crash or restart continues instead of restarting the send.
pub async fn run_broadcast(app: SharedApp, mut job: BroadcastJob, queue_job_id: i64) {
    let delay = Duration::from_secs_f64(1.0 / app.settings.broadcast_rate.max(1.0));
    let targets = app.db.broadcast_targets_after(job.cursor);
    let total = job.sent + job.blocked + job.failed + targets.len() as i64;
    let initial_progress = job.sent + job.blocked + job.failed;
    app.db.update_background_job_progress(
        queue_job_id,
        initial_progress,
        total,
        "Broadcast worker started",
    );
    let mut paused = false;
    for uid in targets {
        if app.broadcast_pause_requested() {
            paused = true;
            break;
        }
        let mut outcome = "failed";
        for attempt in 0..5 {
            let processed = job.sent + job.blocked + job.failed;
            app.db.update_background_job_progress(
                queue_job_id,
                processed,
                total,
                &format!("Sending to recipient {uid}; attempt {}", attempt + 1),
            );
            match app
                .tg
                .copy_message(&json!(uid), &json!(job.src_chat), job.src_msg)
                .await
            {
                Ok(_) => {
                    outcome = "sent";
                    break;
                }
                Err(err) if err.retry_after.is_some() => {
                    let delay = err.retry_after.unwrap_or(1).clamp(1, 60) + 1;
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                }
                Err(err) if err.status == 403 => {
                    outcome = "blocked";
                    break;
                }
                Err(err) if err.status == 0 || err.status >= 500 => {
                    if attempt == 4 {
                        log::warn!("Broadcast to {uid} failed after retries: {err}");
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(2_u64.pow(attempt + 1))).await;
                }
                Err(err) => {
                    log::warn!("Broadcast to {uid} failed: {err}");
                    break;
                }
            }
        }
        match outcome {
            "sent" => job.sent += 1,
            "blocked" => {
                job.blocked += 1;
                app.db.set_active(uid, false);
            }
            _ => job.failed += 1,
        }
        job.cursor = uid;
        app.db.save_broadcast_job(&job);
        let processed = job.sent + job.blocked + job.failed;
        app.db.update_background_job_progress(
            queue_job_id,
            processed,
            total,
            &format!("Processed {processed} of {total} recipients"),
        );
        tokio::time::sleep(delay).await;
    }
    let markup = if paused {
        job.status = Db::BROADCAST_PAUSED.to_string();
        app.db.save_broadcast_job(&job);
        app.db
            .pause_background_job(queue_job_id, "Paused by administrator");
        app.clear_broadcast_pause();
        log::info!(
            "Broadcast paused at user {} ({} sent, {} blocked, {} failed)",
            job.cursor,
            job.sent,
            job.blocked,
            job.failed
        );
        with_broadcast_controls(back_keyboard(), Db::BROADCAST_PAUSED)
    } else {
        app.db.complete_background_job(queue_job_id);
        app.db.clear_broadcast_job();
        back_keyboard()
    };
    let title = if paused {
        "⏸ <b>Broadcast paused</b>"
    } else {
        "📢 <b>Broadcast finished</b>"
    };
    let report = format!(
        "{title}\n\n✅ Delivered: <b>{}</b>\n🚫 Blocked the bot: <b>{}</b>\n⚠️ Failed: <b>{}</b>",
        job.sent, job.blocked, job.failed
    );
    let _ = app
        .tg
        .send_message(&json!(job.admin_chat), &report, Some(&markup))
        .await;
}

/// Shared helper for Mini App settings saving.
pub fn otp_template_or_default(db: &crate::db::Db) -> String {
    db.get_setting("otp_template", DEFAULT_OTP_TEMPLATE)
}

#[allow(dead_code)]
fn unused_fill() -> String {
    fill("", &[])
}
