//! Handlers for regular users.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{json, Value};

use crate::api::TgError;
use crate::db::{digits, PhoneNumber};
use crate::i18n::{fill, lang_display, t, t_all};
use crate::keyboards::{
    close_button, ib, language_keyboard, menu_keyboard, number_choice_keyboard, profile_keyboard,
    refer_keyboard, url_keyboard, wallet_keyboard,
};
use crate::telegram::Ctx;
use crate::ui::{bar, country_flag, html_escape, number_prefix};

pub const REFER_REWARD: i64 = 10;
const NUMBER_COOLDOWN_SECS: u64 = 10;

fn welcome_text(ctx: &Ctx, lang: &str) -> String {
    let row = ctx.app.db.get_user(ctx.user_id).unwrap_or_default();
    fill(
        &t(Some(lang), "welcome"),
        &[
            ("name", html_escape(&ctx.first_name)),
            ("points", row.points.to_string()),
            ("referrals", row.referrals.to_string()),
        ],
    )
}

async fn show_welcome(ctx: &Ctx, lang: &str) {
    let markup = menu_keyboard(Some(lang), ctx.is_admin());
    ctx.reply_markup(&welcome_text(ctx, lang), Some(&markup))
        .await;
}

pub async fn start(ctx: &Ctx) {
    let row = ctx.app.db.get_user(ctx.user_id);
    let lang = row.and_then(|r| r.lang);
    match lang {
        None => {
            let markup = language_keyboard("setlang");
            ctx.reply_markup(&t_all("choose_lang"), Some(&markup)).await;
        }
        Some(lang) => show_welcome(ctx, &lang).await,
    }
}

pub async fn help_cmd(ctx: &Ctx) {
    let lang = ctx.app.lang_of(ctx.user_id);
    ctx.reply(&t(lang.as_deref(), "help")).await;
}

pub async fn cancel(ctx: &Ctx) {
    let lang = ctx.app.lang_of(ctx.user_id);
    let markup = menu_keyboard(lang.as_deref(), ctx.is_admin());
    ctx.reply_markup(&t(lang.as_deref(), "cancelled"), Some(&markup))
        .await;
}

pub async fn on_verify(ctx: &Ctx) {
    crate::membership::forget(&ctx.app, ctx.user_id);
    let lang = ctx.app.lang_of(ctx.user_id);
    let missing = crate::membership::missing_channels(&ctx.app, ctx.user_id).await;
    if !missing.is_empty() {
        ctx.answer(Some(&t(lang.as_deref(), "verify_failed")), true)
            .await;
        return;
    }
    ctx.answer(Some(&t(lang.as_deref(), "verify_ok")), false)
        .await;
    if ctx.callback_id.is_none() {
        let chat = json!(ctx.chat_id);
        let _ = ctx.app.tg.delete_message(&chat, ctx.message_id).await;
    }
    match lang {
        None => {
            let markup = language_keyboard("setlang");
            ctx.reply_markup(&t_all("choose_lang"), Some(&markup)).await;
        }
        Some(lang) => show_welcome(ctx, &lang).await,
    }
}

pub async fn on_set_language(ctx: &Ctx, code: &str) {
    if !crate::i18n::LANGUAGE_NAMES.iter().any(|(c, _)| *c == code) {
        ctx.answer(None, false).await;
        return;
    }
    ctx.app.db.set_lang(ctx.user_id, code);
    ctx.answer(Some(&t(Some(code), "lang_changed")), false)
        .await;
    if ctx.callback_id.is_none() {
        let chat = json!(ctx.chat_id);
        let _ = ctx.app.tg.delete_message(&chat, ctx.message_id).await;
    }
    show_welcome(ctx, code).await;
}

pub async fn open_mini_app(ctx: &Ctx) {
    let mut url = ctx.app.settings.mini_app_url.trim().to_string();
    if url.is_empty() {
        let domain = std::env::var("RAILWAY_PUBLIC_DOMAIN").unwrap_or_default();
        let domain = domain.trim();
        if !domain.is_empty() {
            url = if domain.starts_with("https://") {
                domain.to_string()
            } else {
                format!("https://{domain}")
            };
        }
    }
    let lang = ctx.app.lang_of(ctx.user_id);
    if !url.starts_with("https://") {
        ctx.reply(&t(lang.as_deref(), "mini_app_not_configured"))
            .await;
        return;
    }
    let target = format!("{}/", url.trim_end_matches('/'));
    let markup = crate::buttons::render_inline(
        "mini_app",
        lang.as_deref(),
        false,
        false,
        &[("url", target.clone())],
    )
    .unwrap_or_else(|| {
        json!({"inline_keyboard": [[ib(
            &t(lang.as_deref(), "mini_app_open_button"),
            Some("success"),
            &[("web_app", json!({"url": target}))],
        )]]})
    });
    ctx.reply_markup(&t(lang.as_deref(), "mini_app_open_text"), Some(&markup))
        .await;
}

pub async fn route_text(ctx: &Ctx) {
    let msg = ctx.text.trim().to_string();
    let app = &ctx.app;
    let row = app.db.get_user(ctx.user_id).unwrap_or_default();
    let lang = row.lang.clone();
    if lang.is_none() {
        let markup = language_keyboard("setlang");
        ctx.reply_markup(&t_all("choose_lang"), Some(&markup)).await;
        return;
    }
    let lang = lang.unwrap();
    let mut key = crate::i18n::menu_key_for_text(&msg);
    if msg == "🎁 Daily points" || msg == "🎁 امتیاز روزانه" {
        key = Some("menu_daily_points".into());
    }
    // Admin-edited buttons win over the built-in labels.
    if let Some(button) =
        crate::buttons::resolve_text(&msg, Some(&lang), ctx.is_admin(), ctx.is_owner())
    {
        if let Some(menu_id) = button.value.strip_prefix("menu:") {
            if let Some((text, markup)) =
                crate::buttons::menu_view(menu_id, Some(&lang), ctx.is_admin(), false)
            {
                ctx.reply_markup(&text, Some(&markup)).await;
                return;
            }
        }
        if !button.value.is_empty() {
            key = Some(button.value);
        }
    }
    let Some(key) = key else {
        let markup = menu_keyboard(Some(&lang), ctx.is_admin());
        ctx.reply_markup(&t(Some(&lang), "unknown"), Some(&markup))
            .await;
        return;
    };

    run_menu_key(ctx, &key).await;
}

/// Runs the action behind a main/wallet menu key. Used by reply labels and by
/// editable inline "text" buttons.
pub async fn run_menu_key(ctx: &Ctx, key: &str) {
    let app = &ctx.app;
    let row = app.db.get_user(ctx.user_id).unwrap_or_default();
    let Some(lang) = row.lang.clone() else {
        return;
    };

    match key {
        "menu_profile" => {
            let username = if ctx.username.is_empty() {
                "—".to_string()
            } else {
                format!("@{}", ctx.username)
            };
            let points = row.points;
            let level = points / 100 + 1;
            let percent = points % 100;
            let text = fill(
                &t(Some(&lang), "profile"),
                &[
                    ("uid", ctx.user_id.to_string()),
                    (
                        "name",
                        html_escape(if ctx.first_name.is_empty() {
                            "-"
                        } else {
                            &ctx.first_name
                        }),
                    ),
                    ("username", html_escape(&username)),
                    ("language", lang_display(Some(&lang))),
                    ("rank", t(Some(&lang), &format!("rank_{}", level.min(5)))),
                    (
                        "level",
                        fill(&t(Some(&lang), "level"), &[("level", level.to_string())]),
                    ),
                    ("progress", bar(percent, 10)),
                    ("percent", percent.to_string()),
                    ("referrals", row.referrals.to_string()),
                    ("points", points.to_string()),
                    ("joined", row.joined_at.chars().take(10).collect::<String>()),
                ],
            );
            let markup = profile_keyboard(Some(&lang));
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        "menu_refer" | "menu_invite" => {
            let link = format!("https://t.me/{}?start={}", app.tg.username, ctx.user_id);
            let text = fill(
                &t(Some(&lang), "refer_card"),
                &[
                    ("link", link.clone()),
                    ("referrals", row.referrals.to_string()),
                    ("per", REFER_REWARD.to_string()),
                ],
            );
            let markup = refer_keyboard(Some(&lang), &link);
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        "menu_traffic" => {
            let active_services = app.db.list_active_services();
            let numbers = app
                .db
                .list_available_numbers(None, None, Some(&active_services));
            if numbers.is_empty() {
                ctx.reply(&t(Some(&lang), "no_numbers")).await;
                return;
            }
            // Preserve first-seen order so the cards read the same on every open.
            let mut counts: Vec<(String, i64)> = Vec::new();
            for n in &numbers {
                match counts.iter_mut().find(|(name, _)| name == &n.service) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((n.service.clone(), 1)),
                }
            }
            let shared = counts
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("any service"));
            let lines: Vec<String> = if shared {
                active_services
                    .iter()
                    .map(|s| format!("📱 <b>{}</b>", html_escape(s).to_uppercase()))
                    .collect()
            } else {
                counts
                    .iter()
                    .map(|(s, c)| format!("📱 <b>{}</b> — {c}", html_escape(s).to_uppercase()))
                    .collect()
            };
            let text = format!(
                "{}\n{}\n{}",
                t(Some(&lang), "traffic_title"),
                lines.join("\n"),
                fill(
                    &t(Some(&lang), "traffic_footer"),
                    &[("total", numbers.len().to_string())]
                )
            );
            ctx.reply(&text).await;
        }
        "menu_app" => open_mini_app(ctx).await,
        // Kept for buttons saved in older layouts; both features are still
        // unbuilt, so the buttons no longer render and nobody is misled.
        "menu_2fa" => ctx.reply(&t(Some(&lang), "twofa_soon")).await,
        "menu_withdraw" => {
            let text = format!(
                "{}\n\n{}",
                t(Some(&lang), "withdraw_note"),
                fill(
                    &t(Some(&lang), "points"),
                    &[("points", row.points.to_string())]
                )
            );
            let markup = wallet_keyboard(Some(&lang));
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        "menu_support" | "menu_about" => {
            let setting = if key == "menu_support" {
                "support_link"
            } else {
                "official_link"
            };
            let url = app.db.get_setting(setting, "");
            if url.is_empty() {
                ctx.reply(&t(Some(&lang), "not_configured")).await;
            } else {
                let text = t(
                    Some(&lang),
                    if key == "menu_support" {
                        "support"
                    } else {
                        "about"
                    },
                );
                let markup = url_keyboard(Some(&lang), &url);
                ctx.reply_markup(&text, Some(&markup)).await;
            }
        }
        "menu_points" => {
            let history = app.db.points_history(ctx.user_id, 5);
            let mut lines = Vec::new();
            for item in history {
                let label = if item.reason == "referral" {
                    t(Some(&lang), "history_referral")
                } else if let Some(target) = item.reason.strip_prefix("transfer_to:") {
                    fill(
                        &t(Some(&lang), "history_sent"),
                        &[("target", html_escape(target))],
                    )
                } else if let Some(source) = item.reason.strip_prefix("transfer_from:") {
                    fill(
                        &t(Some(&lang), "history_received"),
                        &[("source", html_escape(source))],
                    )
                } else if item.reason == "initial_owner_bonus" {
                    t(Some(&lang), "history_initial_bonus")
                } else if item.reason == "admin_adjustment" {
                    t(Some(&lang), "history_admin_adjustment")
                } else {
                    item.reason.clone()
                };
                let mark = if item.delta > 0 {
                    format!("▲  +{}", item.delta)
                } else if item.delta < 0 {
                    format!("▼  −{}", item.delta.abs())
                } else {
                    "•  0".into()
                };
                lines.push(format!("{mark}   ·   {}", html_escape(&label)));
            }
            let history_body = if lines.is_empty() {
                format!("<i>{}</i>", t(Some(&lang), "activity_empty"))
            } else {
                lines.join("\n")
            };
            let text = format!(
                "{}\n\n{}\n{}\n{}",
                fill(
                    &t(Some(&lang), "points"),
                    &[("points", row.points.to_string())]
                ),
                t(Some(&lang), "activity_title"),
                history_body,
                fill(
                    &t(Some(&lang), "wallet_tip"),
                    &[("per", REFER_REWARD.to_string())]
                )
            );
            let markup = wallet_keyboard(Some(&lang));
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        "menu_crypto" => {
            crate::handlers::crypto_pay::open(ctx).await;
        }
        "menu_wallet_back" => {
            let markup = menu_keyboard(Some(&lang), ctx.is_admin());
            ctx.reply_markup(&t(Some(&lang), "wallet_back_message"), Some(&markup))
                .await;
        }
        "menu_daily_points" => {
            let (claimed, balance) = app.db.claim_daily_points(ctx.user_id, 15);
            let text = if claimed {
                fill(
                    &t(Some(&lang), "daily_claim_success"),
                    &[("balance", balance.to_string())],
                )
            } else {
                fill(
                    &t(Some(&lang), "daily_claim_used"),
                    &[("balance", balance.to_string())],
                )
            };
            let markup = wallet_keyboard(Some(&lang));
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        "menu_send_points" => {
            let mut session = app.session(ctx.user_id);
            session.state = Some("points_transfer_target".into());
            app.save_session(ctx.user_id, session);
            let markup = wallet_keyboard(Some(&lang));
            ctx.reply_markup(&t(Some(&lang), "send_points_prompt"), Some(&markup))
                .await;
        }
        "menu_numbers" => {
            let active_services = app.db.list_active_services();
            let numbers = app
                .db
                .list_available_numbers(None, None, Some(&active_services));
            if numbers.is_empty() {
                ctx.reply(&t(Some(&lang), "no_numbers")).await;
                return;
            }
            let services: Vec<String> = if numbers
                .iter()
                .any(|n| n.service.eq_ignore_ascii_case("any service"))
            {
                active_services
            } else {
                let mut seen = Vec::new();
                for n in &numbers {
                    if !seen.contains(&n.service) {
                        seen.push(n.service.clone());
                    }
                }
                seen
            };
            let mut session = app.session(ctx.user_id);
            session.services = services.clone();
            app.save_session(ctx.user_id, session);
            let markup = number_choice_keyboard(&services, "service", 0, 20, Some(&lang), None);
            ctx.reply_markup(&t(Some(&lang), "choose_number_service"), Some(&markup))
                .await;
        }
        "menu_sessions" | "menu_search" => {
            let assigned = app.db.assigned_sessions(ctx.user_id, 6);
            if assigned.is_empty() {
                ctx.reply(&t(Some(&lang), "sessions_empty")).await;
                return;
            }
            let otps = app.db.recent_otps(100);
            let assigned_digits: Vec<String> = assigned.iter().map(|n| digits(&n.number)).collect();
            let mut blocks = Vec::new();
            for item in &assigned {
                let number_digits = digits(&item.number);
                let otp = otps.iter().find(|o| {
                    assigned_digits.contains(&digits(&o.number))
                        && digits(&o.number) == number_digits
                });
                let otp_line = match otp {
                    Some(otp) => {
                        let found = extract_code(&otp.message);
                        let seen = html_escape(
                            &otp.received_at
                                .chars()
                                .take(16)
                                .collect::<String>()
                                .replace('T', " "),
                        );
                        if let Some(code) = found {
                            format!(
                                "🔐  <b>{}</b>  <code>{}</code>  ·  <i>{seen}</i>",
                                t(Some(&lang), "session_otp_code"),
                                html_escape(&code)
                            )
                        } else {
                            format!(
                                "🔐  <code>{}</code>",
                                html_escape(&otp.message.chars().take(60).collect::<String>())
                            )
                        }
                    }
                    None => format!("<i>{}</i>", t(Some(&lang), "assigned_waiting")),
                };
                blocks.push(fill(
                    &t(Some(&lang), "session_item"),
                    &[
                        ("flag", country_flag(&item.country)),
                        ("service", html_escape(&item.service)),
                        ("country", html_escape(&item.country)),
                        ("number", html_escape(&item.number)),
                        (
                            "created",
                            html_escape(
                                &item
                                    .created_at
                                    .chars()
                                    .take(16)
                                    .collect::<String>()
                                    .replace('T', " "),
                            ),
                        ),
                        ("otp_line", otp_line),
                    ],
                ));
            }
            let buttons: Vec<Vec<Value>> = assigned
                .iter()
                .map(|item| {
                    vec![crate::buttons::render_button(
                        "copy_number",
                        Some(&lang),
                        &[
                            ("flag", country_flag(&item.country)),
                            ("number", item.number.clone()),
                        ],
                    )
                    .unwrap_or_else(|| {
                        ib(
                            &format!("{} 📋  {}", country_flag(&item.country), item.number),
                            Some("primary"),
                            &[("copy_text", json!({"text": item.number}))],
                        )
                    })]
                })
                .collect();
            let mut rows: Vec<Vec<Value>> = buttons
                .chunks(2)
                .map(|chunk| chunk.iter().flatten().cloned().collect())
                .collect();
            rows.push(vec![close_button(Some(&lang), None)]);
            let text = format!(
                "{}\n{}",
                t(Some(&lang), "sessions_title"),
                blocks.join("\n\n")
            );
            ctx.reply_markup(&text, Some(&json!({"inline_keyboard": rows})))
                .await;
        }
        "menu_language" => {
            let markup = language_keyboard("lang");
            ctx.reply_markup(&t(Some(&lang), "choose_lang"), Some(&markup))
                .await;
        }
        "menu_admin" => {
            crate::handlers::admin::open_panel(ctx).await;
        }
        _ => {
            let markup = menu_keyboard(Some(&lang), ctx.is_admin());
            ctx.reply_markup(&t(Some(&lang), "unknown"), Some(&markup))
                .await;
        }
    }
}

fn extract_code(text: &str) -> Option<String> {
    let re = Regex::new(r"\d{3}-\d{3}|\d{4,8}").ok()?;
    let bytes = text.as_bytes();
    for m in re.find_iter(text) {
        let before_ok = m.start() == 0 || !bytes[m.start() - 1].is_ascii_digit();
        let after_ok = m.end() == bytes.len() || !bytes[m.end()].is_ascii_digit();
        if before_ok && after_ok {
            return Some(m.as_str().to_string());
        }
    }
    None
}

pub async fn on_close(ctx: &Ctx) {
    ctx.answer(None, false).await;
    let chat = json!(ctx.chat_id);
    let _ = ctx.app.tg.delete_message(&chat, ctx.message_id).await;
}

fn assigned_payload(
    ctx: &Ctx,
    lang: &str,
    service: &str,
    assigned: &[PhoneNumber],
) -> (String, Value) {
    let waiting = t(Some(lang), "assigned_waiting");
    let mut lines = Vec::new();
    for item in assigned {
        lines.push(fill(
            &t(Some(lang), "assigned_card"),
            &[
                ("flag", country_flag(&item.country)),
                ("country", html_escape(&item.country).to_uppercase()),
                ("service", html_escape(service).to_uppercase()),
                ("waiting", waiting.clone()),
                ("prefix", html_escape(&number_prefix(&item.number))),
            ],
        ));
    }
    let ttl = ctx.app.db.number_ttl_minutes();
    if ttl > 0 {
        lines.push(fill(
            &t(Some(lang), "assigned_expiry"),
            &[("minutes", ttl.to_string())],
        ));
    }
    lines.push(t(Some(lang), "assigned_footer"));

    // One full-width copy button per number (flag + copy icon + number), like
    // the Nexus number bot.
    let mut buttons: Vec<Vec<Value>> = assigned
        .iter()
        .map(|item| {
            let flag = country_flag(&item.country);
            vec![crate::buttons::render_button(
                "copy_number",
                Some(lang),
                &[("flag", flag.clone()), ("number", item.number.clone())],
            )
            .unwrap_or_else(|| {
                ib(
                    &format!("{flag} 📋  {}", item.number),
                    Some("primary"),
                    &[("copy_text", json!({"text": item.number}))],
                )
            })]
        })
        .collect();
    // Compact release row keeps every number releasable.
    let mut release_row: Vec<Value> = Vec::new();
    for item in assigned {
        let only: String = digits(&item.number);
        let tail = if only.len() > 4 {
            &only[only.len() - 4..]
        } else {
            only.as_str()
        };
        release_row.push(ib(
            &format!("🔄 {} {}", t(Some(lang), "assigned_release_short"), tail),
            Some("danger"),
            &[(
                "callback_data",
                json!(format!("number:release:{}", item.id)),
            )],
        ));
        if release_row.len() == 2 {
            buttons.push(std::mem::take(&mut release_row));
        }
    }
    if !release_row.is_empty() {
        buttons.push(release_row);
    }
    // Nexus-style 2x2 grid: Country · Change, Services · My numbers.
    let flag = assigned
        .first()
        .map(|item| country_flag(&item.country))
        .unwrap_or_else(|| "🌍".to_string());
    buttons.push(vec![
        ib(
            &fill(&t(Some(lang), "assigned_country"), &[("flag", flag)]),
            Some("primary"),
            &[("callback_data", json!("number:back:countries"))],
        ),
        crate::buttons::render_button("num_change", Some(lang), &[]).unwrap_or_else(|| {
            ib(
                &t(Some(lang), "assigned_change"),
                Some("primary"),
                &[("callback_data", json!("number:get:0"))],
            )
        }),
    ]);
    buttons.push(vec![
        ib(
            &t(Some(lang), "assigned_services_btn"),
            Some("primary"),
            &[("callback_data", json!("number:back:services"))],
        ),
        ib(
            &t(Some(lang), "assigned_my_numbers"),
            Some("primary"),
            &[("callback_data", json!("bm:text:menu_sessions"))],
        ),
    ]);
    let mut link_row = Vec::new();
    let otp_link = ctx.app.db.get_setting("otp_channel_link", "");
    if otp_link.starts_with("https://t.me/") {
        if let Some(btn) = crate::buttons::render_button(
            "otp_channel_link_btn",
            Some(lang),
            &[("otp_link", otp_link.clone())],
        ) {
            link_row.push(btn);
        } else {
            link_row.push(ib(
                &format!("📢 {}", t(Some(lang), "assigned_otp_channel")),
                Some("primary"),
                &[("url", json!(otp_link))],
            ));
        }
    }
    let bot_link = ctx.app.bot_link();
    if bot_link.starts_with("https://t.me/") {
        if let Some(btn) = crate::buttons::render_button(
            "num_bot_link_btn",
            Some(lang),
            &[("bot_link", bot_link.clone())],
        ) {
            link_row.push(btn);
        } else {
            link_row.push(ib(
                &format!("🤖 {}", t(Some(lang), "assigned_bot")),
                Some("primary"),
                &[("url", json!(bot_link))],
            ));
        }
    }
    if !link_row.is_empty() {
        buttons.push(link_row);
    }
    (lines.join("\n\n"), json!({"inline_keyboard": buttons}))
}

fn cooldown_remaining(session: &crate::app::Session) -> Option<u64> {
    session.last_request.and_then(|last| {
        let elapsed = last.elapsed();
        if elapsed < Duration::from_secs(NUMBER_COOLDOWN_SECS) {
            let wait = NUMBER_COOLDOWN_SECS as f64 - elapsed.as_secs_f64();
            Some((wait.ceil() as u64).max(1))
        } else {
            None
        }
    })
}

async fn assign_numbers(ctx: &Ctx, lang: &str, service: &str, country: &str) {
    let request_key = format!("bot:{}:update:{}", ctx.app.tg.id, ctx.update_id);
    let request_hash = format!("{}|{}|3", service.to_lowercase(), country.to_lowercase());
    let assigned_values = match ctx.app.db.assign_phone_numbers_idempotent(
        ctx.user_id,
        "telegram_number",
        service,
        country,
        &request_key,
        &request_hash,
        3,
    ) {
        Ok(values) => values,
        Err(error) => {
            log::error!("Telegram number allocation idempotency failed: {}", error);
            ctx.reply(&t(Some(lang), "no_numbers")).await;
            return;
        }
    };
    let assigned: Vec<PhoneNumber> = assigned_values
        .into_iter()
        .map(|value| PhoneNumber {
            id: value.get("id").and_then(Value::as_i64).unwrap_or(0),
            service: value
                .get("service")
                .and_then(Value::as_str)
                .unwrap_or(service)
                .to_string(),
            country: value
                .get("country")
                .and_then(Value::as_str)
                .unwrap_or(country)
                .to_string(),
            number: value
                .get("number")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            status: "assigned".into(),
            assigned_user_id: Some(ctx.user_id),
            assigned_at: None,
            created_at: value
                .get("created_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        })
        .collect();
    if assigned.is_empty() {
        ctx.reply(&t(Some(lang), "no_numbers")).await;
        return;
    }
    let mut session = ctx.app.session(ctx.user_id);
    session.last_request = Some(Instant::now());
    session.selected_country = country.to_string();
    ctx.app.save_session(ctx.user_id, session);
    let (text, markup) = assigned_payload(ctx, lang, service, &assigned);
    ctx.reply_markup(&text, Some(&markup)).await;
}

pub async fn on_number_request(ctx: &Ctx, data: &str) {
    let parts: Vec<&str> = data.split(':').collect();
    let app = &ctx.app;
    let row = app.db.get_user(ctx.user_id).unwrap_or_default();
    let lang = row.lang.clone().unwrap_or_else(|| "en".into());

    if parts.len() >= 2 && parts[0] == "back" && parts[1] == "services" {
        let services = app.db.list_active_services();
        let available = app.db.list_available_numbers(None, None, Some(&services));
        let mut services_with_stock: Vec<String> = Vec::new();
        for item in &available {
            if !services_with_stock.contains(&item.service) {
                services_with_stock.push(item.service.clone());
            }
        }
        let mut session = app.session(ctx.user_id);
        session.services = services_with_stock.clone();
        app.save_session(ctx.user_id, session);
        if services_with_stock.is_empty() {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
        } else {
            let markup =
                number_choice_keyboard(&services_with_stock, "service", 0, 20, Some(&lang), None);
            ctx.reply_markup(&t(Some(&lang), "choose_number_service"), Some(&markup))
                .await;
        }
        return;
    }

    if parts.len() >= 2 && parts[0] == "back" && parts[1] == "countries" {
        let session = app.session(ctx.user_id);
        let service = session.selected_service.clone();
        let numbers = app.db.list_available_numbers(Some(&service), None, None);
        let mut countries = Vec::new();
        for n in &numbers {
            if !countries.contains(&n.country) {
                countries.push(n.country.clone());
            }
        }
        let counts: HashMap<String, i64> = countries
            .iter()
            .map(|c| {
                (
                    c.clone(),
                    numbers.iter().filter(|n| &n.country == c).count() as i64,
                )
            })
            .collect();
        let mut session = app.session(ctx.user_id);
        session.countries = countries.clone();
        session.country_counts = counts.clone();
        app.save_session(ctx.user_id, session);
        if countries.is_empty() {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
        } else {
            let text = fill(
                &t(Some(&lang), "choose_number_country"),
                &[("service", html_escape(&service))],
            );
            let markup =
                number_choice_keyboard(&countries, "country", 0, 20, Some(&lang), Some(&counts));
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        return;
    }

    if parts.len() >= 2 && parts[0] == "service_page" {
        let session = app.session(ctx.user_id);
        let page = parts
            .get(1)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let markup =
            number_choice_keyboard(&session.services, "service", page, 20, Some(&lang), None);
        ctx.reply_markup(&t(Some(&lang), "choose_number_service"), Some(&markup))
            .await;
        return;
    }

    if parts.len() >= 2 && parts[0] == "country_page" {
        let session = app.session(ctx.user_id);
        let page = parts
            .get(1)
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0);
        let text = fill(
            &t(Some(&lang), "choose_number_country"),
            &[("service", html_escape(&session.selected_service))],
        );
        let markup = number_choice_keyboard(
            &session.countries,
            "country",
            page,
            20,
            Some(&lang),
            Some(&session.country_counts),
        );
        ctx.reply_markup(&text, Some(&markup)).await;
        return;
    }

    if parts.len() >= 2 && parts[0] == "service" {
        let index: usize = match parts[1].parse() {
            Ok(v) => v,
            Err(_) => {
                ctx.reply(&t(Some(&lang), "no_numbers")).await;
                return;
            }
        };
        let session = app.session(ctx.user_id);
        let Some(service) = session.services.get(index).cloned() else {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        };
        let active = app.db.list_active_services();
        if !active.iter().any(|s| s.eq_ignore_ascii_case(&service)) {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        let numbers = app.db.list_available_numbers(Some(&service), None, None);
        let mut countries = Vec::new();
        for n in &numbers {
            if !countries.contains(&n.country) {
                countries.push(n.country.clone());
            }
        }
        let counts: HashMap<String, i64> = countries
            .iter()
            .map(|c| {
                (
                    c.clone(),
                    numbers.iter().filter(|n| &n.country == c).count() as i64,
                )
            })
            .collect();
        if countries.is_empty() {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        let mut session = app.session(ctx.user_id);
        session.selected_service = service.clone();
        session.countries = countries.clone();
        session.country_counts = counts.clone();
        app.save_session(ctx.user_id, session);
        let text = fill(
            &t(Some(&lang), "choose_number_country"),
            &[("service", html_escape(&service))],
        );
        let markup =
            number_choice_keyboard(&countries, "country", 0, 20, Some(&lang), Some(&counts));
        ctx.reply_markup(&text, Some(&markup)).await;
        return;
    }

    if parts.len() >= 2 && parts[0] == "country" {
        let index: usize = match parts[1].parse() {
            Ok(v) => v,
            Err(_) => {
                ctx.reply(&t(Some(&lang), "no_numbers")).await;
                return;
            }
        };
        let session = app.session(ctx.user_id);
        let Some(country) = session.countries.get(index).cloned() else {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        };
        let service = session.selected_service.clone();
        if app
            .db
            .list_available_numbers(Some(&service), Some(&country), None)
            .is_empty()
        {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        if let Some(wait) = cooldown_remaining(&session) {
            let text = fill(
                &t(Some(&lang), "number_cooldown"),
                &[("seconds", wait.to_string())],
            );
            ctx.reply(&text).await;
            return;
        }
        let active = app.db.list_active_services();
        if !active.iter().any(|s| s.eq_ignore_ascii_case(&service)) {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        assign_numbers(ctx, &lang, &service, &country).await;
        return;
    }

    if parts.len() >= 2 && parts[0] == "get" {
        let session = app.session(ctx.user_id);
        if let Some(wait) = cooldown_remaining(&session) {
            let text = fill(
                &t(Some(&lang), "number_cooldown"),
                &[("seconds", wait.to_string())],
            );
            ctx.reply(&text).await;
            return;
        }
        if session.selected_service.is_empty() || session.selected_country.is_empty() {
            ctx.reply(&t(Some(&lang), "choose_number_service")).await;
            return;
        }
        let active = app.db.list_active_services();
        if !active
            .iter()
            .any(|s| s.eq_ignore_ascii_case(&session.selected_service))
        {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        assign_numbers(
            ctx,
            &lang,
            &session.selected_service,
            &session.selected_country,
        )
        .await;
        return;
    }

    if parts.len() >= 2 && parts[0] == "release" {
        let Ok(number_id) = parts[1].parse::<i64>() else {
            return;
        };
        if !app.db.release_number(number_id, ctx.user_id) {
            ctx.answer(Some(&t(Some(&lang), "assigned_release_missing")), true)
                .await;
            return;
        }
        ctx.answer(Some(&t(Some(&lang), "assigned_released")), false)
            .await;
        let remaining = app.db.assigned_sessions(ctx.user_id, 6);
        if remaining.is_empty() {
            ctx.reply(&t(Some(&lang), "assigned_released_all")).await;
        } else {
            let service = remaining[0].service.clone();
            let (text, markup) = assigned_payload(ctx, &lang, &service, &remaining);
            ctx.reply_markup(&text, Some(&markup)).await;
        }
        return;
    }

    if parts.len() >= 2 && parts[0] == "claim" {
        let Ok(number_id) = parts[1].parse::<i64>() else {
            return;
        };
        let Some(item) = app.db.get_phone_number(number_id) else {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        };
        let active = app.db.list_active_services();
        if item.status != "available"
            || !active.iter().any(|s| s.eq_ignore_ascii_case(&item.service))
        {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        let session = app.session(ctx.user_id);
        if let Some(wait) = cooldown_remaining(&session) {
            let text = fill(
                &t(Some(&lang), "number_cooldown"),
                &[("seconds", wait.to_string())],
            );
            ctx.reply(&text).await;
            return;
        }
        if !app.db.assign_phone_number(number_id, ctx.user_id) {
            ctx.reply(&t(Some(&lang), "no_numbers")).await;
            return;
        }
        let mut session = app.session(ctx.user_id);
        session.last_request = Some(Instant::now());
        app.save_session(ctx.user_id, session);
        let text = fill(
            &t(Some(&lang), "number_added"),
            &[
                ("service", html_escape(&item.service)),
                ("country", html_escape(&item.country)),
                ("number", html_escape(&item.number)),
            ],
        );
        ctx.reply(&text).await;
        return;
    }

    // Operator selection is kept for older buttons; the current flow assigns directly.
    if parts.len() >= 2 && (parts[0] == "operator" || parts[0] == "operator_page") {
        ctx.reply(&t(Some(&lang), "no_numbers")).await;
    }
}

pub async fn handle_points_state(ctx: &Ctx, state: &str) {
    let app = &ctx.app;
    let row = app.db.get_user(ctx.user_id).unwrap_or_default();
    let lang = row.lang.clone();
    let value = ctx.text.trim().to_string();

    if state == "points_transfer_target" {
        if !value.chars().all(|c| c.is_ascii_digit()) || value.is_empty() {
            ctx.reply(&t(lang.as_deref(), "send_points_target_invalid"))
                .await;
            return;
        }
        let recipient_id: i64 = match value.parse() {
            Ok(v) => v,
            Err(_) => return,
        };
        if recipient_id == ctx.user_id {
            ctx.reply(&t(lang.as_deref(), "send_points_self")).await;
            return;
        }
        let recipient = app.db.get_user(recipient_id);
        match recipient {
            Some(r) if !r.is_banned => {}
            _ => {
                ctx.reply(&t(lang.as_deref(), "send_points_failed")).await;
                return;
            }
        }
        let mut session = app.session(ctx.user_id);
        session.points_recipient = Some(recipient_id);
        session.state = Some("points_transfer_amount".into());
        app.save_session(ctx.user_id, session);
        let text = fill(
            &t(lang.as_deref(), "send_points_amount"),
            &[
                ("uid", recipient_id.to_string()),
                ("points", row.points.to_string()),
            ],
        );
        ctx.reply(&text).await;
        return;
    }

    if state == "points_transfer_amount" {
        let amount: i64 = match value.parse() {
            Ok(v) if v > 0 && v <= 1_000_000_000 => v,
            _ => {
                ctx.reply(&t(lang.as_deref(), "send_points_amount_invalid"))
                    .await;
                return;
            }
        };
        let session = app.session(ctx.user_id);
        let recipient_id = session.points_recipient;
        let ok = match recipient_id {
            Some(id) => {
                let request_key = format!("bot:{}:update:{}", app.tg.id, ctx.update_id);
                let request_hash = format!("{id}:{amount}");
                match app.db.transfer_points_idempotent(
                    ctx.user_id,
                    id,
                    amount,
                    &request_key,
                    &request_hash,
                ) {
                    Ok(success) => success,
                    Err(error) => {
                        log::error!("Points transfer idempotency failed: {}", error);
                        false
                    }
                }
            }
            None => false,
        };
        // Persist the cleared state only after the transaction commits. If the
        // process restarts in between, replaying this update returns the cached
        // transfer result instead of moving the balance a second time.
        let mut cleaned = session;
        cleaned.state = None;
        cleaned.points_recipient = None;
        app.save_session(ctx.user_id, cleaned);
        if ok {
            let text = fill(
                &t(lang.as_deref(), "send_points_success"),
                &[
                    ("amount", amount.to_string()),
                    ("uid", recipient_id.unwrap_or(0).to_string()),
                ],
            );
            ctx.reply(&text).await;
            if let Some(id) = recipient_id {
                let recipient_lang = app.lang_of(id);
                let notice = fill(
                    &t(recipient_lang.as_deref(), "send_points_received"),
                    &[
                        ("amount", amount.to_string()),
                        ("uid", ctx.user_id.to_string()),
                    ],
                );
                let _ = app.tg.send_message(&json!(id), &notice, None).await;
            }
        } else {
            ctx.reply(&t(lang.as_deref(), "send_points_failed")).await;
        }
    }
}

/// Used by the Mini App OTP webhook flow: a small copy-code keyboard.
pub fn copy_keyboard(code: Option<&str>, number: &str) -> Value {
    let mut rows = Vec::new();
    if let Some(code) = code {
        rows.push(vec![crate::buttons::render_button(
            "copy_code",
            None,
            &[("code", code.to_string())],
        )
        .unwrap_or_else(|| {
            ib(
                &format!("🔐  {}", t(None, "copy_code")),
                Some("success"),
                &[("copy_text", json!({"text": code}))],
            )
        })]);
    }
    rows.push(vec![crate::buttons::render_button(
        "copy_number",
        None,
        &[("flag", "📞".to_string()), ("number", number.to_string())],
    )
    .unwrap_or_else(|| {
        ib(
            &format!("📞  {}", t(None, "copy_number")),
            Some("success"),
            &[("copy_text", json!({"text": number}))],
        )
    })]);
    json!({"inline_keyboard": rows})
}

#[allow(dead_code)]
fn unused(_: &TgError) {}
