//! Minimal customer-bot runtime for tenant-isolated users and shared number stock.
//! Full legacy feature parity is intentionally not claimed by this first runtime stage.
use std::time::Duration;

use futures::FutureExt;
use serde_json::{json, Value};

use crate::api::Tg;
use crate::app::SharedApp;
use crate::ui::html_escape;

const TENANT_CALLBACK_WINDOW: Duration = Duration::from_secs(5);
const TENANT_CALLBACK_LIMIT: u32 = 20;
const TENANT_MESSAGE_WINDOW: Duration = Duration::from_secs(10);
const TENANT_MESSAGE_LIMIT: u32 = 20;

pub fn start(app: SharedApp, bot_record_id: i64, tenant_id: i64, bot: Tg) {
    if matches!(
        app.db.tenant_bot_status(bot_record_id).as_deref(),
        Some("disabled" | "revoked")
    ) {
        return;
    }
    let telegram_bot_id = bot.id;
    let inserted = app
        .tenant_bots_running
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(bot_record_id);
    if !inserted {
        return;
    }
    app.tenant_bot_clients
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(bot.id, bot.clone());

    app.db
        .set_tenant_bot_status(bot_record_id, "runtime_starting");

    tokio::spawn(async move {
        let _ = bot
            .call("deleteWebhook", json!({"drop_pending_updates": false}))
            .await;
        let _ = bot
            .call(
                "setMyCommands",
                json!({
                    "commands": [
                        {"command": "start", "description": "Start / شروع"},
                        {"command": "number", "description": "Get a number / دریافت شماره"},
                        {"command": "help", "description": "Help / راهنما"},
                        {"command": "orders", "description": "My orders / سفارش‌های من"}
                    ]
                }),
            )
            .await;

        run_polling(app.clone(), bot_record_id, tenant_id, bot).await;
        app.tenant_bots_running
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&bot_record_id);
        app.tenant_bot_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&telegram_bot_id);
        if !matches!(
            app.db.tenant_bot_status(bot_record_id).as_deref(),
            Some("disabled" | "revoked")
        ) {
            app.db.set_tenant_bot_status(bot_record_id, "error");
        }
    });
}

async fn run_polling(app: SharedApp, bot_record_id: i64, tenant_id: i64, bot: Tg) {
    let mut offset = app.db.tenant_bot_update_offset(bot_record_id);
    let mut runtime_confirmed = false;
    'polling: loop {
        if matches!(
            app.db.tenant_bot_status(bot_record_id).as_deref(),
            Some("disabled" | "revoked")
        ) {
            break;
        }
        match bot.get_updates(offset).await {
            Ok(updates) => {
                if !runtime_confirmed {
                    app.db
                        .set_tenant_bot_status(bot_record_id, "runtime_running");
                    runtime_confirmed = true;
                }
                for update in updates {
                    let update_id = update.get("update_id").and_then(Value::as_i64);
                    if let Some(id) = update_id {
                        if app.db.telegram_update_processed(bot.id, id) {
                            offset = offset.max(id.saturating_add(1));
                            app.db.save_tenant_bot_update_offset(bot_record_id, offset);
                            continue;
                        }
                    }
                    if matches!(
                        app.db.tenant_bot_status(bot_record_id).as_deref(),
                        Some("disabled" | "revoked")
                    ) {
                        break 'polling;
                    }

                    // Only advance the durable offset after the customer update
                    // handler completes. A panic leaves it available for retry.
                    let handled = std::panic::AssertUnwindSafe(handle_update(
                        &app,
                        &bot,
                        bot_record_id,
                        tenant_id,
                        update_id.unwrap_or(0),
                        update,
                    ))
                    .catch_unwind()
                    .await;
                    if handled.is_err() {
                        log::error!(
                            "Customer bot update handler panicked for bot record {}; leaving offset unchanged",
                            bot_record_id
                        );
                        break;
                    }

                    if let Some(id) = update_id {
                        app.db.mark_telegram_update_processed(bot.id, id);
                        offset = offset.max(id.saturating_add(1));
                        app.db.save_tenant_bot_update_offset(bot_record_id, offset);
                    }
                }
            }
            Err(error) => {
                log::warn!(
                    "Customer bot runtime polling failed for bot record {}: {}",
                    bot_record_id,
                    error
                );
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}

async fn handle_update(
    app: &SharedApp,
    bot: &Tg,
    bot_record_id: i64,
    tenant_id: i64,
    update_id: i64,
    update: Value,
) {
    if matches!(
        app.db.tenant_bot_status(bot_record_id).as_deref(),
        Some("disabled" | "revoked")
    ) {
        return;
    }
    if let Some(query) = update.get("callback_query") {
        let Some(from) = query.get("from") else {
            return;
        };
        if from.get("is_bot").and_then(Value::as_bool).unwrap_or(false) {
            return;
        }
        let user_id = from.get("id").and_then(Value::as_i64).unwrap_or(0);
        let Some(message) = query.get("message") else {
            return;
        };
        let Some(chat) = message.get("chat") else {
            return;
        };
        if chat.get("type").and_then(Value::as_str) != Some("private") {
            return;
        }
        let chat_id = chat.get("id").and_then(Value::as_i64).unwrap_or(0);
        let callback_id = query.get("id").and_then(Value::as_str).unwrap_or("");
        let data = query.get("data").and_then(Value::as_str).unwrap_or("");
        let first_name = from.get("first_name").and_then(Value::as_str).unwrap_or("");
        let username = from.get("username").and_then(Value::as_str).unwrap_or("");
        if user_id <= 0 || chat_id <= 0 {
            return;
        }
        // Number-selection callbacks must reach the transactional idempotency
        // lookup even when Telegram redelivers an update after a partial failure.
        // The database enforces the active-order cap and returns the original
        // result for a replayed update key. Other callbacks remain rate-limited.
        let is_idempotent_number_request = data.starts_with("tn:c:");
        if !is_idempotent_number_request {
            // Keep each customer's bot and tenant on an independent user budget.
            let (allowed, first_refusal) = app.tenant_rate_ok(
                bot_record_id,
                tenant_id,
                "callback",
                user_id,
                TENANT_CALLBACK_WINDOW,
                TENANT_CALLBACK_LIMIT,
            );
            if !allowed {
                if first_refusal {
                    let _ = bot
                        .answer_callback(
                            callback_id,
                            Some("Too many taps. Wait a moment and try again."),
                            true,
                        )
                        .await;
                }
                return;
            }
        }
        app.db
            .touch_tenant_user(tenant_id, user_id, first_name, username);
        let _ = bot.answer_callback(callback_id, None, false).await;
        handle_callback(
            app,
            bot,
            bot_record_id,
            tenant_id,
            user_id,
            chat_id,
            update_id,
            data,
        )
        .await;
        return;
    }

    let Some(message) = update.get("message") else {
        return;
    };
    let Some(from) = message.get("from") else {
        return;
    };
    if from.get("is_bot").and_then(Value::as_bool).unwrap_or(false) {
        return;
    }
    let Some(chat) = message.get("chat") else {
        return;
    };
    if chat.get("type").and_then(Value::as_str) != Some("private") {
        return;
    }

    let user_id = from.get("id").and_then(Value::as_i64).unwrap_or(0);
    let chat_id = chat.get("id").and_then(Value::as_i64).unwrap_or(0);
    if user_id <= 0 || chat_id <= 0 {
        return;
    }
    let first_name = from.get("first_name").and_then(Value::as_str).unwrap_or("");
    let username = from.get("username").and_then(Value::as_str).unwrap_or("");
    if !app
        .tenant_rate_ok(
            bot_record_id,
            tenant_id,
            "message",
            user_id,
            TENANT_MESSAGE_WINDOW,
            TENANT_MESSAGE_LIMIT,
        )
        .0
    {
        return;
    }
    app.db
        .touch_tenant_user(tenant_id, user_id, first_name, username);

    let text = message
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let command = text.split_whitespace().next().unwrap_or("");
    match command.split('@').next().unwrap_or(command) {
        "/start" | "/help" => send_welcome(app, bot, bot_record_id, chat_id).await,
        "/number" => send_services(app, bot, chat_id).await,
        "/orders" => send_tenant_orders(app, bot, tenant_id, user_id, chat_id).await,
        _ => {
            let _ = bot
                .send_message(
                    &json!(chat_id),
                    "Use /number to request a number or /help to see the available commands.",
                    None,
                )
                .await;
        }
    }

    let _ = bot_record_id;
}

fn tenant_menu_markup(menu: &Value, menu_id: &str) -> Value {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    if let Some(buttons) = menu.get("buttons").and_then(Value::as_array) {
        for (index, button) in buttons.iter().enumerate() {
            if !button
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true)
            {
                continue;
            }
            let label = button
                .get("label_en")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .or_else(|| button.get("label_dr").and_then(Value::as_str))
                .unwrap_or("Open");
            let action = button.get("action").and_then(Value::as_str).unwrap_or("");
            let value = button.get("value").and_then(Value::as_str).unwrap_or("");
            let item = match action {
                "url" => json!({"text": label, "url": value}),
                "get_numbers" => json!({"text": label, "callback_data": "tn:get"}),
                "help" => json!({"text": label, "callback_data": "tn:help"}),
                "orders" => json!({"text": label, "callback_data": "tn:orders"}),
                "submenu" => {
                    json!({"text": label, "callback_data": format!("tn:m:{value}")})
                }
                "text" => {
                    json!({"text": label, "callback_data": format!("tn:t:{menu_id}:{index}")})
                }
                _ => continue,
            };
            rows.push(vec![item]);
        }
    }
    json!({"inline_keyboard": rows})
}

async fn send_tenant_menu(
    app: &SharedApp,
    bot: &Tg,
    bot_record_id: i64,
    chat_id: i64,
    menu_id: &str,
    welcome: bool,
) {
    let config = app.db.tenant_menu_for_bot(bot_record_id);
    let menus = config.get("menus").and_then(Value::as_array);
    let Some(menu) = menus.and_then(|items| {
        items
            .iter()
            .find(|item| item.get("id").and_then(Value::as_str) == Some(menu_id))
    }) else {
        let _ = bot
            .send_message(&json!(chat_id), "This menu is no longer available.", None)
            .await;
        return;
    };
    let text = if welcome {
        config
            .get("welcome_text")
            .and_then(Value::as_str)
            .unwrap_or("Welcome!")
    } else {
        menu.get("title_en")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .or_else(|| menu.get("title_dr").and_then(Value::as_str))
            .unwrap_or("Choose an option:")
    };
    let markup = tenant_menu_markup(menu, menu_id);
    let _ = bot
        .send_message(&json!(chat_id), &html_escape(text), Some(&markup))
        .await;
}

async fn send_welcome(app: &SharedApp, bot: &Tg, bot_record_id: i64, chat_id: i64) {
    send_tenant_menu(app, bot, bot_record_id, chat_id, "main", true).await;
}

async fn send_tenant_orders(app: &SharedApp, bot: &Tg, tenant_id: i64, user_id: i64, chat_id: i64) {
    let orders = app.db.tenant_orders_for_user(tenant_id, user_id, 10);
    let reply = if orders.is_empty() {
        "You have no recent number requests.".to_string()
    } else {
        orders
            .iter()
            .map(|order| {
                let service = order
                    .get("service")
                    .and_then(Value::as_str)
                    .unwrap_or("Service");
                let country = order.get("country").and_then(Value::as_str).unwrap_or("");
                let number = order.get("number").and_then(Value::as_str).unwrap_or("");
                let status = order.get("status").and_then(Value::as_str).unwrap_or("");
                format!(
                    "• {} · {} · {} · {}",
                    html_escape(service),
                    html_escape(country),
                    html_escape(number),
                    html_escape(status)
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    let _ = bot.send_message(&json!(chat_id), &reply, None).await;
}

async fn send_services(app: &SharedApp, bot: &Tg, chat_id: i64) {
    let active = app.db.list_active_services();
    let inventory = app.db.inventory_counts();
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for (index, service) in active.iter().enumerate() {
        let count: i64 = inventory
            .iter()
            .filter(|(name, _, _)| name.eq_ignore_ascii_case(service))
            .map(|(_, _, count)| *count)
            .sum();
        if count <= 0 || index >= 80 {
            continue;
        }
        rows.push(vec![json!({
            "text": format!("{service} · {count}"),
            "callback_data": format!("tn:s:{index}")
        })]);
    }
    if rows.is_empty() {
        let _ = bot
            .send_message(&json!(chat_id), "No numbers are currently available.", None)
            .await;
        return;
    }
    let markup = json!({"inline_keyboard": rows});
    let _ = bot
        .send_message(&json!(chat_id), "Choose a service:", Some(&markup))
        .await;
}

async fn handle_callback(
    app: &SharedApp,
    bot: &Tg,
    _bot_record_id: i64,
    tenant_id: i64,
    user_id: i64,
    chat_id: i64,
    update_id: i64,
    data: &str,
) {
    if data == "tn:get" {
        send_services(app, bot, chat_id).await;
        return;
    }
    if data == "tn:help" {
        let _ = bot
            .send_message(
                &json!(chat_id),
                "Use /number to choose an available service and country. Your OTP is delivered privately by this bot. The linked channel receives masked-number notifications only.",
                None,
            )
            .await;
        return;
    }

    if data == "tn:orders" {
        send_tenant_orders(app, bot, tenant_id, user_id, chat_id).await;
        return;
    }

    if let Some(menu_id) = data.strip_prefix("tn:m:") {
        if menu_id.len() <= 24
            && menu_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            send_tenant_menu(app, bot, _bot_record_id, chat_id, menu_id, false).await;
        }
        return;
    }

    if let Some(rest) = data.strip_prefix("tn:t:") {
        let mut parts = rest.split(':');
        let menu_id = parts.next().unwrap_or("");
        let index = parts.next().and_then(|value| value.parse::<usize>().ok());
        if let Some(index) = index {
            let config = app.db.tenant_menu_for_bot(_bot_record_id);
            if let Some(button) = config
                .get("menus")
                .and_then(Value::as_array)
                .and_then(|menus| menus.iter().find(|menu| menu["id"] == menu_id))
                .and_then(|menu| menu.get("buttons").and_then(Value::as_array))
                .and_then(|buttons| buttons.get(index))
            {
                if button
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true)
                    && button.get("action").and_then(Value::as_str) == Some("text")
                {
                    let reply = button.get("value").and_then(Value::as_str).unwrap_or("");
                    if !reply.is_empty() {
                        let _ = bot
                            .send_message(&json!(chat_id), &html_escape(reply), None)
                            .await;
                    }
                }
            }
        }
        return;
    }

    if let Some(number_id) = data
        .strip_prefix("tn:r:")
        .and_then(|v| v.parse::<i64>().ok())
    {
        let released = app.db.release_tenant_number(number_id, user_id, tenant_id);
        let reply = if released {
            "✅ Your number was released back to the shared stock."
        } else {
            "That reservation is no longer active or does not belong to this account."
        };
        let _ = bot.send_message(&json!(chat_id), reply, None).await;
        return;
    }

    if let Some(index) = data
        .strip_prefix("tn:s:")
        .and_then(|v| v.parse::<usize>().ok())
    {
        let services = app.db.list_active_services();
        let Some(service) = services.get(index) else {
            let _ = bot
                .send_message(
                    &json!(chat_id),
                    "That service is no longer available.",
                    None,
                )
                .await;
            return;
        };
        let inventory = app.db.inventory_counts();
        let countries = app.db.country_stock(service);
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for (country_index, country) in countries.iter().enumerate() {
            let count: i64 = inventory
                .iter()
                .filter(|(name, item_country, _)| {
                    name.eq_ignore_ascii_case(service) && item_country == country
                })
                .map(|(_, _, count)| *count)
                .sum();
            if count <= 0 || country_index >= 80 {
                continue;
            }
            rows.push(vec![json!({
                "text": format!("{country} · {count}"),
                "callback_data": format!("tn:c:{index}:{country_index}")
            })]);
        }
        if rows.is_empty() {
            let _ = bot
                .send_message(
                    &json!(chat_id),
                    "No countries currently have stock for this service.",
                    None,
                )
                .await;
            return;
        }
        let markup = json!({"inline_keyboard": rows});
        let _ = bot
            .send_message(&json!(chat_id), "Choose a country:", Some(&markup))
            .await;
        return;
    }

    if let Some(rest) = data.strip_prefix("tn:c:") {
        let mut parts = rest.split(':');
        let service_index = parts.next().and_then(|v| v.parse::<usize>().ok());
        let country_index = parts.next().and_then(|v| v.parse::<usize>().ok());
        let (Some(service_index), Some(country_index)) = (service_index, country_index) else {
            return;
        };
        let services = app.db.list_active_services();
        let Some(service) = services.get(service_index) else {
            return;
        };
        let countries = app.db.country_stock(service);
        let Some(country) = countries.get(country_index) else {
            return;
        };

        let request_key = format!("bot:{}:update:{}", bot.id, update_id);
        let request_hash = format!("{}|{}", service.to_lowercase(), country.to_lowercase());
        let assigned = match app.db.assign_tenant_number_idempotent(
            user_id,
            tenant_id,
            service,
            country,
            &request_key,
            &request_hash,
        ) {
            Ok(Some(number)) => number,
            Ok(None) => {
                let _ = bot.send_message(
                    &json!(chat_id),
                    "No number is available, or you already have the maximum number of active requests.",
                    None,
                ).await;
                return;
            }
            Err(error) => {
                log::error!("Tenant number idempotency failed: {}", error);
                let _ = bot
                    .send_message(
                        &json!(chat_id),
                        "The request could not be safely completed. Please try again.",
                        None,
                    )
                    .await;
                return;
            }
        };
        let number_id = assigned.get("id").and_then(Value::as_i64).unwrap_or(0);
        let number = html_escape(assigned.get("number").and_then(Value::as_str).unwrap_or(""));
        let assigned_service = html_escape(
            assigned
                .get("service")
                .and_then(Value::as_str)
                .unwrap_or(service),
        );
        let assigned_country = html_escape(
            assigned
                .get("country")
                .and_then(Value::as_str)
                .unwrap_or(country),
        );
        let text = format!(
            "✅ <b>Number assigned</b>\n\nService: <b>{assigned_service}</b>\nCountry: <b>{assigned_country}</b>\nNumber: <code>{number}</code>\n\nOTP messages for this order will be sent privately by this bot. Its linked channel receives only a masked-number notification."
        );
        let markup = json!({
            "inline_keyboard": [[
                {"text": "↩️ Release number", "callback_data": format!("tn:r:{number_id}")}
            ]]
        });
        let _ = bot
            .send_message(&json!(chat_id), &text, Some(&markup))
            .await;
    }
}
