//! Authenticated Telegram Mini App API, static UI, health check and provider webhook.
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{middleware, Json, Router};
use hmac::{Hmac, KeyInit, Mac};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::app::SharedApp;
use crate::crypto;
use crate::db::{digits, CryptoInvoice, User};
use crate::handlers::crypto_pay::{self, InvoiceError};
use crate::i18n::DEFAULT_OTP_TEMPLATE;
use crate::ui::html_escape;

type HmacSha256 = Hmac<Sha256>;
const MAX_INIT_AGE_SECONDS: u64 = 60 * 60 * 24;

fn json_response(status: StatusCode, value: Value) -> (StatusCode, Json<Value>) {
    (status, Json(value))
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Validate Telegram WebApp initData according to Telegram's HMAC procedure.
pub fn validate_init_data(init_data: &str, bot_token: &str) -> Result<(Value, i64), String> {
    if init_data.trim().is_empty() || bot_token.is_empty() {
        return Err("Missing Telegram WebApp authentication data.".into());
    }
    let pairs: Vec<(String, String)> = url::form_urlencoded::parse(init_data.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        return Err("Malformed Telegram WebApp authentication data.".into());
    }
    let mut values: HashMap<String, String> = HashMap::new();
    for (k, v) in &pairs {
        values.insert(k.clone(), v.clone());
    }
    let received_hash = match values.remove("hash") {
        Some(h) if h.len() == 64 => h,
        _ => return Err("Missing or invalid Telegram WebApp signature.".into()),
    };
    if values.len() != pairs.len() - 1 {
        return Err("Duplicate Telegram WebApp fields are not allowed.".into());
    }
    let mut keys: Vec<&String> = values.keys().collect();
    keys.sort();
    let check_string = keys
        .iter()
        .map(|k| format!("{k}={}", values[*k]))
        .collect::<Vec<_>>()
        .join("\n");

    let mut secret = HmacSha256::new_from_slice(b"WebAppData").map_err(|e| e.to_string())?;
    secret.update(bot_token.as_bytes());
    let secret_key = secret.finalize().into_bytes();
    let mut mac = HmacSha256::new_from_slice(&secret_key).map_err(|e| e.to_string())?;
    mac.update(check_string.as_bytes());
    let supplied_hash = hex::decode(&received_hash)
        .map_err(|_| "Invalid Telegram WebApp signature.".to_string())?;
    if mac.verify_slice(&supplied_hash).is_err() {
        return Err("Telegram WebApp signature verification failed.".into());
    }

    let auth_date: u64 = values
        .get("auth_date")
        .and_then(|v| v.parse().ok())
        .ok_or("Telegram WebApp user data is incomplete.")?;
    let user: Value = values
        .get("user")
        .and_then(|v| serde_json::from_str(v).ok())
        .ok_or("Telegram WebApp user data is incomplete.")?;
    let user_id = user
        .get("id")
        .and_then(|v| v.as_i64())
        .ok_or("Telegram WebApp user data is incomplete.")?;
    let current = now_seconds();
    if auth_date > current + 60 || current.saturating_sub(auth_date) > MAX_INIT_AGE_SECONDS {
        return Err("Telegram WebApp session expired. Reopen the Mini App from Telegram.".into());
    }
    if user_id <= 0 {
        return Err("Invalid Telegram user.".into());
    }
    Ok((user, user_id))
}

struct MiniSession {
    auth: Value,
    row: User,
}

async fn telegram_user(
    app: &SharedApp,
    headers: &HeaderMap,
) -> Result<MiniSession, (StatusCode, Json<Value>)> {
    let init_data = headers
        .get("X-Telegram-Init-Data")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let (auth, user_id) = validate_init_data(init_data, &app.settings.bot_token)
        .map_err(|e| json_response(StatusCode::UNAUTHORIZED, json!({"ok": false, "error": e})))?;
    let Some(row) = app.db.get_user(user_id) else {
        return Err(json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Open the bot and press /start before using the Mini App."}),
        ));
    };
    if row.is_banned {
        return Err(json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "This account is restricted."}),
        ));
    }
    // Administrators keep the console during maintenance, matching the bot guard.
    if app.db.get_setting("maintenance", "") == "1" && !app.is_admin(user_id) {
        return Err(json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"ok": false, "error": "The service is temporarily under maintenance."}),
        ));
    }
    let api_limit = if app.is_admin(user_id) { 300 } else { 90 };
    if !app.api_rate_ok(user_id, Duration::from_secs(60), api_limit) {
        crate::observability::record_rate_limited(user_id);
        return Err(json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({"ok": false, "error": "Too many requests. Wait a moment and try again."}),
        ));
    }
    Ok(MiniSession { auth, row })
}

/// Same identity check, then require the administrator role. Every
/// `/api/admin/*` route goes through this, so hiding a control in the UI is
/// never what protects it.
async fn require_admin(
    app: &SharedApp,
    headers: &HeaderMap,
) -> Result<MiniSession, (StatusCode, Json<Value>)> {
    let session = telegram_user(app, headers).await?;
    if !app.is_admin(session.row.id) {
        return Err(json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Administrator access required."}),
        ));
    }
    Ok(session)
}

fn session_json(row: &User) -> Value {
    crate::db::Db::user_json(row)
}

fn build_router(app: SharedApp) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/api/admin/metrics", get(admin_metrics))
        .route("/webhooks/ksiiprn", post(ksi_webhook))
        .route("/api/me", get(me))
        .route("/api/lang", post(set_language))
        .route("/api/catalog", get(catalog))
        .route("/api/sessions", get(sessions))
        .route("/api/crypto", get(crypto_overview))
        .route("/api/crypto/invoice", post(crypto_create_invoice))
        .route("/api/crypto/check", post(crypto_check_invoice))
        .route("/api/bots", get(tenant_bots))
        .route("/api/bots/menu", get(tenant_menu).post(save_tenant_menu))
        .route("/api/bots/orders", get(tenant_orders))
        .route("/api/bots/connect", post(connect_tenant_bot))
        .route("/api/bots/channel", post(connect_tenant_channel))
        .route("/api/admin/tenants", get(admin_tenant_bots))
        .route("/api/admin/tenants/action", post(admin_tenant_bot_action))
        .route("/api/number", post(request_number))
        .route("/api/number/release", post(release_number))
        .route(
            "/api/admin/broadcast",
            get(admin_broadcast).post(admin_broadcast_action),
        )
        .route(
            "/api/admin/buttons",
            get(admin_buttons).post(admin_save_buttons),
        )
        .route("/api/admin/overview", get(admin_overview))
        .route("/api/admin/user", get(admin_user).post(admin_update_user))
        .route(
            "/api/admin/settings",
            get(admin_settings).post(admin_save_settings),
        )
        .route("/api/admin/provider-sync", post(admin_provider_sync))
        .route("/api/admin/number", post(admin_add_number))
        .route("/api/admin/service", post(admin_toggle_service))
        .route("/api/admin/services", post(admin_create_service))
        // Bound request bodies so a huge payload cannot exhaust memory. The
        // button editor sends the whole layout, which is larger than a normal
        // request, so the cap is 256 KB rather than the 64 KB used elsewhere.
        .layer(axum::extract::DefaultBodyLimit::max(256 * 1024))
        .layer(middleware::from_fn(crate::observability::track_request))
        .with_state(app)
}

pub async fn run(app: SharedApp) -> Result<(), String> {
    let router = build_router(app.clone());

    let address = format!("{}:{}", app.settings.web_host, app.settings.port);
    let listener = tokio::net::TcpListener::bind(&address)
        .await
        .map_err(|e| format!("Cannot bind {address}: {e}"))?;
    log::info!("Mini App web server listening on {address}");
    axum::serve(listener, router)
        .await
        .map_err(|e| e.to_string())
}

async fn admin_metrics(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    json_response(StatusCode::OK, crate::observability::snapshot())
}

async fn index() -> Html<&'static str> {
    Html(include_str!("../webapp/index.html"))
}

async fn health() -> impl IntoResponse {
    Json(json!({"ok": true, "service": "telegram-mini-app", "status": "alive"}))
}

async fn ready(State(app): State<SharedApp>) -> impl IntoResponse {
    match app.db.ping() {
        Ok(()) => (StatusCode::OK, Json(json!({"ok": true, "database": "ok"}))),
        Err(error) => (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"ok": false, "database": error})),
        ),
    }
}

async fn me(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    match telegram_user(&app, &headers).await {
        Ok(session) => {
            let mut user = session_json(&session.row);
            user["is_admin"] = json!(
                session.auth.get("id").and_then(|v| v.as_i64()) == Some(app.settings.owner_id)
                    || app.is_admin(session.row.id)
            );
            user["is_owner"] = json!(session.row.id == app.settings.owner_id);
            json_response(StatusCode::OK, json!({"ok": true, "user": user}))
        }
        Err(error) => error,
    }
}

/// Change the signed-in user's interface language from the Mini App. The
/// selected code is stored in the same user row the bot reads, so the bot and
/// Mini App stay on one language.
async fn set_language(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(session) => session,
        Err(error) => return error,
    };
    let code = body.get("lang").and_then(|v| v.as_str()).unwrap_or("");
    if !crate::i18n::LANGUAGE_NAMES.iter().any(|(c, _)| *c == code) {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Unsupported language."}),
        );
    }
    app.db.set_lang(session.row.id, code);
    json_response(
        StatusCode::OK,
        json!({"ok": true, "lang": code, "user": session_json(&session.row)}),
    )
}

async fn catalog(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    if let Err(error) = telegram_user(&app, &headers).await {
        return error;
    }
    let active_services = app.db.list_active_services();
    if active_services.is_empty() {
        return json_response(
            StatusCode::OK,
            json!({"ok": true, "services": [], "total_available": 0}),
        );
    }
    let rows = app.db.catalog_counts(&active_services);
    let mut counts: HashMap<String, HashMap<String, i64>> = HashMap::new();
    let mut total_available = 0;
    for (service, country, count) in rows {
        total_available += count;
        counts
            .entry(service.to_lowercase())
            .or_default()
            .insert(country, count);
    }
    let mut services = Vec::new();
    for name in &active_services {
        let Some(country_counts) = counts.get(&name.to_lowercase()) else {
            continue;
        };
        let mut countries: Vec<(&String, &i64)> = country_counts
            .iter()
            .filter(|(_, count)| **count > 0)
            .collect();
        countries.sort_by_key(|(country, _)| country.to_lowercase());
        if countries.is_empty() {
            continue;
        }
        let list: Vec<Value> = countries
            .iter()
            .map(|(country, count)| json!({"country": country, "count": count}))
            .collect();
        let sum: i64 = countries.iter().map(|(_, c)| **c).sum();
        services.push(json!({"name": name, "countries": list, "count": sum}));
    }
    json_response(
        StatusCode::OK,
        json!({"ok": true, "services": services, "total_available": total_available}),
    )
}

async fn sessions(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let assigned = app.db.assigned_sessions(session.row.id, 100);
    let otps = app.db.recent_otps(500);
    let mut out = Vec::new();
    for item in assigned {
        let normalized = digits(&item.number);
        let otp = otps
            .iter()
            .find(|o| !normalized.is_empty() && digits(&o.number) == normalized);
        out.push(json!({
            "id": item.id,
            "service": item.service,
            "country": item.country,
            "number": item.number,
            "created_at": item.created_at,
            "otp_message": otp.map(|o| o.message.clone()),
            "otp_received_at": otp.map(|o| o.received_at.clone()),
        }));
    }
    json_response(StatusCode::OK, json!({"ok": true, "sessions": out}))
}

fn body_json(body: &Bytes) -> Option<Value> {
    serde_json::from_slice::<Value>(body).ok()
}

fn crypto_invoice_json(app: &SharedApp, invoice: &CryptoInvoice) -> Value {
    let rate = crypto_pay::points_per_usd(app);
    json!({
        "reference": invoice.reference,
        "status": invoice.status,
        "price_cents": invoice.price_cents,
        "price_usd": crypto::price_usd(invoice.price_cents),
        "points": crypto_pay::expected_points(invoice.price_cents, rate),
        "credited_points": invoice.credited_points,
        "pay_amount": invoice.pay_amount,
        "pay_currency": invoice.pay_currency,
        "pay_address": invoice.pay_address,
        "created_at": invoice.created_at,
        "expires_at": invoice.expires_at,
    })
}

fn user_balance(app: &SharedApp, user_id: i64) -> i64 {
    app.db.get_user(user_id).map(|u| u.points).unwrap_or(0)
}

/// Public crypto top-up settings for the signed-in user: packages, the current
/// rate and the user's own unpaid invoices.
async fn crypto_overview(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(session) => session,
        Err(error) => return error,
    };
    let rate = crypto_pay::points_per_usd(&app);
    let packages: Vec<Value> = crypto_pay::packages(&app)
        .iter()
        .map(|cents| {
            json!({
                "price_cents": cents,
                "usd": crypto::price_usd(*cents),
                "points": crypto_pay::expected_points(*cents, rate),
            })
        })
        .collect();
    let invoices: Vec<Value> = app
        .db
        .client_crypto_invoices(session.row.id, 5)
        .iter()
        .map(|invoice| crypto_invoice_json(&app, invoice))
        .collect();
    json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "enabled": crypto::enabled(&app.settings),
            "pay_currency": app.settings.crypto_pay_currency.trim().to_lowercase(),
            "points_per_usd": rate,
            "packages": packages,
            "invoices": invoices,
            "balance": user_balance(&app, session.row.id),
        }),
    )
}

/// Create a crypto deposit invoice for the signed-in user. The amount must be
/// one of the server-side packages; all limits match the Telegram bot flow.
async fn crypto_create_invoice(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(session) => session,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "code": "bad_request", "error": "Invalid request body."}),
        );
    };
    let Some(price_cents) = payload.get("price_cents").and_then(Value::as_i64) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "code": "invalid_amount", "error": "Unsupported deposit amount."}),
        );
    };
    match crypto_pay::create_invoice(&app, session.row.id, price_cents).await {
        Ok(invoice) => json_response(
            StatusCode::OK,
            json!({
                "ok": true,
                "invoice": crypto_invoice_json(&app, &invoice),
                "balance": user_balance(&app, session.row.id),
            }),
        ),
        Err(InvoiceError::Unavailable) => json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"ok": false, "code": "unavailable", "error": "Crypto top-up is not available."}),
        ),
        Err(InvoiceError::InvalidAmount) => json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "code": "invalid_amount", "error": "Unsupported deposit amount."}),
        ),
        Err(InvoiceError::Cooldown { seconds }) => json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "ok": false,
                "code": "cooldown",
                "seconds": seconds,
                "error": "Please wait before creating another invoice.",
            }),
        ),
        Err(InvoiceError::OpenLimit { count }) => json_response(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "ok": false,
                "code": "open_limit",
                "count": count,
                "error": "You already have open invoices.",
            }),
        ),
        Err(InvoiceError::Provider) => json_response(
            StatusCode::BAD_GATEWAY,
            json!({"ok": false, "code": "provider", "error": "The payment provider did not create the invoice."}),
        ),
        Err(InvoiceError::Storage) => {
            log::error!(
                "Could not create a crypto invoice for user {}",
                session.row.id
            );
            json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({"ok": false, "code": "failed", "error": "Could not create the invoice."}),
            )
        }
    }
}

/// Ask the provider about one of the user's own invoices and settle it when it
/// is paid. A missing invoice and another user's invoice get the same answer.
async fn crypto_check_invoice(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(session) => session,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "code": "bad_request", "error": "Invalid request body."}),
        );
    };
    let reference = payload
        .get("reference")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if reference.is_empty() || reference.len() > 64 {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "code": "bad_request", "error": "Invalid invoice reference."}),
        );
    }
    let not_found = || {
        json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "code": "expired", "error": "This invoice is expired or unknown."}),
        )
    };
    let Some(invoice) = app.db.crypto_invoice(reference) else {
        return not_found();
    };
    if invoice.user_id != session.row.id {
        return not_found();
    }
    if !crypto::enabled(&app.settings) {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"ok": false, "code": "unavailable", "error": "Crypto top-up is not available."}),
        );
    }
    let settled = matches!(
        invoice.status.as_str(),
        "credited" | "failed" | "expired" | "held"
    );
    if !settled {
        let now = chrono::Utc::now();
        let expired = chrono::DateTime::parse_from_rfc3339(&invoice.expires_at)
            .map(|at| at.with_timezone(&chrono::Utc) < now)
            .unwrap_or(false);
        if expired || invoice.status == "expired" {
            app.db
                .set_crypto_invoice_status(&invoice.reference, "expired");
        } else if !invoice.provider_payment_id.is_empty() {
            match crypto::fetch_payment_status(&app.settings, &invoice.provider_payment_id).await {
                Ok(status) => {
                    crypto_pay::settle_invoice(&app, &invoice, &status).await;
                }
                Err(error) => {
                    log::warn!("Mini App crypto check failed for {reference}: {error}");
                    return json_response(
                        StatusCode::BAD_GATEWAY,
                        json!({
                            "ok": false,
                            "code": "provider",
                            "error": "Could not check the payment status right now.",
                        }),
                    );
                }
            }
        }
    }
    let Some(invoice) = app.db.crypto_invoice(reference) else {
        return not_found();
    };
    json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "invoice": crypto_invoice_json(&app, &invoice),
            "balance": user_balance(&app, session.row.id),
        }),
    )
}

/// List only the caller's customer-owned bots. Bot tokens are never serialized.
async fn tenant_bots(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    json_response(
        StatusCode::OK,
        json!({"ok": true, "bots": app.db.tenant_bots_for_owner(session.row.id)}),
    )
}

/// Read the caller's own customer-bot menu configuration.
async fn tenant_menu(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if app.db.tenant_bots_for_owner(session.row.id).is_empty() {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "Connect a customer bot before editing its menu."}),
        );
    }
    json_response(
        StatusCode::OK,
        json!({"ok": true, "menu": app.db.tenant_menu_for_owner(session.row.id)}),
    )
}

/// Update safe display labels only; action callback identifiers are never user supplied.
async fn save_tenant_menu(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let menu = payload.get("menu").unwrap_or(&payload);
    match app.db.save_tenant_menu(session.row.id, menu) {
        Ok(saved) => json_response(StatusCode::OK, json!({"ok": true, "menu": saved})),
        Err(error) => {
            let status = if error.contains("Only the platform owner") {
                StatusCode::FORBIDDEN
            } else {
                StatusCode::BAD_REQUEST
            };
            json_response(status, json!({"ok": false, "error": error}))
        }
    }
}

/// Tenant owners can see order metadata for their own bots, but never OTP contents.
async fn tenant_orders(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let orders = app
        .db
        .tenant_orders_for_owner(session.row.id, 100)
        .into_iter()
        .map(|mut order| {
            let number = order
                .get("number")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            order["number"] = json!(crate::ui::mask_number(&number));
            order
        })
        .collect::<Vec<_>>();
    json_response(StatusCode::OK, json!({"ok": true, "orders": orders}))
}

/// Validate a BotFather token with getMe and encrypt it at rest before storing.
async fn connect_tenant_bot(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if app.settings.bot_token_encryption_key.trim().is_empty() {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({
                "ok": false,
                "error": "Platform encryption is not configured. Set BOT_TOKEN_ENCRYPTION_KEY before connecting customer bots."
            }),
        );
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let token = payload
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if token.is_empty() || token.len() > 256 || !token.contains(':') {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Enter a valid BotFather token."}),
        );
    }
    let bot = match crate::api::Tg::new_with_base(
        token.to_string(),
        app.settings.telegram_api_base.clone(),
    )
    .await
    {
        Ok(bot) => bot,
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "error": "Telegram could not validate this bot token. Check it in BotFather and try again."
                }),
            )
        }
    };
    if bot.id == app.tg.id {
        return json_response(
            StatusCode::CONFLICT,
            json!({
                "ok": false,
                "error": "The platform's main bot cannot be registered as a customer bot."
            }),
        );
    }
    let encrypted = match crate::secrets::encrypt_bot_token(
        &app.settings.bot_token_encryption_key,
        token,
    ) {
        Ok(value) => value,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"ok": false, "error": "The platform could not securely store this token."}),
            )
        }
    };
    let record_id = match app.db.register_tenant_bot(
        session.row.id,
        &session.row.first_name,
        bot.id,
        &bot.username,
        &encrypted,
    ) {
        Ok(id) => id,
        Err(message) => {
            let status = if message.contains("already connected") {
                StatusCode::CONFLICT
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            return json_response(status, json!({"ok": false, "error": message}));
        }
    };
    let Some(tenant_id) = app.db.tenant_id_for_owner(session.row.id) else {
        return json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"ok": false, "error": "Customer account could not be initialized."}),
        );
    };
    crate::tenant_runtime::start(app.clone(), record_id, tenant_id, bot.clone());

    let instructions = format!(
        "Your bot @{username} has been validated and its basic runtime is starting.\n\nNext: create an OTP channel, add @{username} as an administrator, and grant permission to post messages. Then connect the channel in the Mini App.\n\nNumber requests are handled by this bot. OTP messages are delivered privately to the order owner; the channel receives only a masked-number notification.",
        username = bot.username
    );
    let _ = app
        .tg
        .send_message(&json!(session.row.id), &instructions, None)
        .await;
    json_response(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "bot": {
                "id": record_id,
                "telegram_bot_id": bot.id,
                "username": bot.username,
                "status": "runtime_starting"
            },
            "next_step": "Create a channel, add this bot as administrator with post permission, then connect the channel."
        }),
    )
}

/// Verify that the customer's registered bot can post in the selected channel.
async fn connect_tenant_channel(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let bot_record_id = match payload.get("bot_id").and_then(|v| v.as_i64()) {
        Some(id) if id > 0 => id,
        _ => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": "Choose a registered bot."}),
            )
        }
    };
    let target = payload
        .get("channel")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    if target.is_empty() || target.len() > 200 {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": "Enter the channel @username or numeric chat ID."
            }),
        );
    }
    let (telegram_bot_id, encrypted) = match app
        .db
        .tenant_bot_secret_for_owner(session.row.id, bot_record_id)
    {
        Some(record) => record,
        None => {
            return json_response(
                StatusCode::NOT_FOUND,
                json!({"ok": false, "error": "Bot not found in your account."}),
            )
        }
    };
    let token = match crate::secrets::decrypt_bot_token(
        &app.settings.bot_token_encryption_key,
        &encrypted,
    ) {
        Ok(token) => token,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "ok": false,
                    "error": "Could not decrypt the saved bot token. Check BOT_TOKEN_ENCRYPTION_KEY."
                }),
            )
        }
    };
    let bot =
        match crate::api::Tg::new_with_base(token, app.settings.telegram_api_base.clone()).await {
            Ok(bot) if bot.id == telegram_bot_id => bot,
            _ => {
                return json_response(
                    StatusCode::BAD_GATEWAY,
                    json!({"ok": false, "error": "The connected bot token could not be verified."}),
                )
            }
        };
    let chat = match bot.get_chat(target).await {
        Ok(chat) => chat,
        Err(_) => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({
                    "ok": false,
                    "error": "The bot cannot access this channel. Add it to the channel and try again."
                }),
            )
        }
    };
    let chat_id = chat.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
    let title = chat
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("OTP channel");
    if chat_id == 0 || chat.get("type").and_then(|v| v.as_str()) != Some("channel") {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "The selected chat is not a Telegram channel."}),
        );
    }
    let member = match bot
        .call(
            "getChatMember",
            json!({"chat_id": chat_id, "user_id": telegram_bot_id}),
        )
        .await
    {
        Ok(member) => member,
        Err(_) => {
            return json_response(
                StatusCode::FORBIDDEN,
                json!({"ok": false, "error": "Could not verify the bot's channel permissions."}),
            )
        }
    };
    let member_status = member.get("status").and_then(|v| v.as_str()).unwrap_or("");
    let can_post = member_status == "creator"
        || (member_status == "administrator"
            && member
                .get("can_post_messages")
                .and_then(|v| v.as_bool())
                .unwrap_or(false));
    if !can_post {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "error": "Make the connected bot an administrator and enable permission to post messages."
            }),
        );
    }
    let invite_link = chat
        .get("invite_link")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if let Err(message) =
        app.db
            .save_tenant_channel(session.row.id, bot_record_id, chat_id, title, invite_link)
    {
        return json_response(StatusCode::CONFLICT, json!({"ok": false, "error": message}));
    }
    json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "channel": {"chat_id": chat_id, "title": title, "status": "verified"},
            "bot": {
                "id": bot_record_id,
                "username": bot.username,
                "status": "connected_pending_runtime"
            }
        }),
    )
}

/// Platform-owner inventory across all tenants; credential fields are excluded.
async fn admin_tenant_bots(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if session.row.id != app.settings.owner_id {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Platform owner access required."}),
        );
    }
    json_response(
        StatusCode::OK,
        json!({"ok": true, "bots": app.db.all_tenant_bots()}),
    )
}

/// Platform-owner lifecycle controls for customer bot connections.
async fn admin_tenant_bot_action(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if session.row.id != app.settings.owner_id {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Platform owner access required."}),
        );
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let bot_id = payload.get("bot_id").and_then(Value::as_i64).unwrap_or(0);
    let action = payload.get("action").and_then(Value::as_str).unwrap_or("");
    if bot_id <= 0 || !matches!(action, "enable" | "disable" | "revoke") {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid bot action."}),
        );
    }
    let Some((_tenant_id, telegram_bot_id, current_status)) = app.db.tenant_bot_identity(bot_id)
    else {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "Customer bot not found."}),
        );
    };

    match action {
        "disable" => {
            if current_status == "revoked" {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "This connection has already been revoked."}),
                );
            }
            if let Err(error) = app.db.set_tenant_bot_status_checked(bot_id, "disabled") {
                log::error!("Could not disable customer bot {bot_id}: {error}");
                return json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({"ok": false, "error": "Customer bot status could not be saved."}),
                );
            }
            app.tenant_bot_clients
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&telegram_bot_id);
            json_response(
                StatusCode::OK,
                json!({"ok": true, "bot_id": bot_id, "status": "disabled"}),
            )
        }
        "enable" => {
            if current_status == "revoked" {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "Revoked connections cannot be re-enabled. The customer must connect the bot again."}),
                );
            }
            if current_status != "disabled" {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "Only a disabled bot can be re-enabled."}),
                );
            }
            if app
                .tenant_bots_running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&bot_id)
            {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "The bot runtime is still stopping. Wait a few seconds, refresh, and enable it again."}),
                );
            }
            let Some((saved_tenant_id, saved_bot_id, encrypted_token)) =
                app.db.enable_tenant_bot(bot_id)
            else {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "The bot state changed. Refresh and try again."}),
                );
            };
            let token = match crate::secrets::decrypt_bot_token(
                &app.settings.bot_token_encryption_key,
                &encrypted_token,
            ) {
                Ok(value) => value,
                Err(_) => {
                    if let Err(status_error) = app.db.set_tenant_bot_status_checked(bot_id, "error")
                    {
                        log::error!(
                            "Could not mark customer bot {bot_id} as error: {status_error}"
                        );
                    }
                    return json_response(
                        StatusCode::SERVICE_UNAVAILABLE,
                        json!({"ok": false, "error": "Saved bot credentials could not be decrypted. Reconnect the bot."}),
                    );
                }
            };
            let bot = match crate::api::Tg::new_with_base(
                token,
                app.settings.telegram_api_base.clone(),
            )
            .await
            {
                Ok(bot) if bot.id == saved_bot_id => bot,
                _ => {
                    app.db.set_tenant_bot_status(bot_id, "error");
                    return json_response(
                        StatusCode::BAD_GATEWAY,
                        json!({"ok": false, "error": "Telegram could not verify the saved bot. Reconnect it in My bots."}),
                    );
                }
            };
            crate::tenant_runtime::start(app.clone(), bot_id, saved_tenant_id, bot);
            json_response(
                StatusCode::OK,
                json!({"ok": true, "bot_id": bot_id, "status": "runtime_starting"}),
            )
        }
        "revoke" => {
            let Some(revoked_bot_id) = app.db.revoke_tenant_bot(bot_id) else {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "This connection has already been revoked."}),
                );
            };
            app.tenant_bot_clients
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&revoked_bot_id);
            json_response(
                StatusCode::OK,
                json!({"ok": true, "bot_id": bot_id, "status": "revoked", "cancelled_orders": true}),
            )
        }
        _ => json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Unsupported action."}),
        ),
    }
}

async fn request_number(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let service = payload
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(40)
        .collect::<String>();
    let country = payload
        .get("country")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(60)
        .collect::<String>();
    let key = headers
        .get("Idempotency-Key")
        .and_then(|v| v.to_str().ok())
        .or_else(|| payload.get("idempotency_key").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    if key.len() < 8
        || key.len() > 128
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c))
    {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "A valid Idempotency-Key is required. Retry the same request with the same key."}),
        );
    }
    if service.is_empty() || country.is_empty() {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Choose a service and country."}),
        );
    }
    let active = app.db.list_active_services();
    let canonical = active
        .iter()
        .find(|s| s.eq_ignore_ascii_case(&service))
        .cloned();
    let Some(canonical_service) = canonical else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "This service is not currently enabled."}),
        );
    };
    let uid = session.row.id;
    let request_hash = format!(
        "{}|{}|2",
        canonical_service.to_lowercase(),
        country.to_lowercase()
    );
    match app
        .db
        .idempotent_number_result(uid, "miniapp_number", key, &request_hash)
    {
        Ok(Some(assigned)) => {
            let first = assigned.first().cloned().unwrap_or(Value::Null);
            return json_response(
                StatusCode::CREATED,
                json!({
                    "ok": true, "numbers": assigned, "number": first,
                    "message": format!("{} number(s) assigned. OTP messages will appear here when the provider delivers them.", assigned.len()),
                    "replayed": true
                }),
            );
        }
        Err(error) => {
            return json_response(StatusCode::CONFLICT, json!({"ok": false, "error": error}))
        }
        Ok(None) => {}
    }

    let lock = {
        let mut locks = app.request_locks.lock().unwrap_or_else(|e| e.into_inner());
        locks
            .entry(uid)
            .or_insert_with(|| std::sync::Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    };
    let _guard = lock.lock().await;
    // Another identical request may have completed while this one waited
    // for the per-user lock. Re-check before enforcing the cooldown.
    match app
        .db
        .idempotent_number_result(uid, "miniapp_number", key, &request_hash)
    {
        Ok(Some(assigned)) => {
            let first = assigned.first().cloned().unwrap_or(Value::Null);
            return json_response(
                StatusCode::CREATED,
                json!({
                    "ok": true, "numbers": assigned, "number": first,
                    "message": format!("{} number(s) assigned. OTP messages will appear here when the provider delivers them.", assigned.len()),
                    "replayed": true
                }),
            );
        }
        Err(error) => {
            return json_response(StatusCode::CONFLICT, json!({"ok": false, "error": error}))
        }
        Ok(None) => {}
    }

    let elapsed = {
        let times = app.request_times.lock().unwrap_or_else(|e| e.into_inner());
        times.get(&uid).map(|t| t.elapsed())
    };
    if let Some(elapsed) = elapsed {
        if elapsed < Duration::from_secs(5) {
            let remaining = 5.0 - elapsed.as_secs_f64();
            return json_response(
                StatusCode::TOO_MANY_REQUESTS,
                json!({
                    "ok": false,
                    "error": format!("Please wait {} seconds before requesting another number.", (remaining.ceil() as i64).max(1))
                }),
            );
        }
    }
    app.request_times
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(uid, Instant::now());
    let assigned = match app.db.assign_phone_numbers_idempotent(
        uid,
        "miniapp_number",
        &canonical_service,
        &country,
        key,
        &request_hash,
        2,
    ) {
        Ok(rows) => rows,
        Err(error) => {
            return json_response(StatusCode::CONFLICT, json!({"ok": false, "error": error}))
        }
    };
    if assigned.is_empty() {
        return json_response(
            StatusCode::CONFLICT,
            json!({"ok": false, "error": "No numbers are available for this selection right now."}),
        );
    }
    let first = assigned[0].clone();
    json_response(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "numbers": assigned,
            "number": first,
            "message": format!("{} number(s) assigned. OTP messages will appear here when the provider delivers them.", assigned.len()),
            "replayed": false
        }),
    )
}

/// Give one of the caller's own assigned numbers back to the pool.
async fn release_number(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match telegram_user(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let Some(id) = payload.get("id").and_then(|v| v.as_i64()) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Missing number id."}),
        );
    };
    if !app.db.release_number(id, session.row.id) {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "That number is no longer assigned to you."}),
        );
    }
    json_response(
        StatusCode::OK,
        json!({"ok": true, "message": "Number released."}),
    )
}

async fn admin_buttons(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    let layout = crate::buttons::snapshot();
    match serde_json::to_value(&layout) {
        Ok(value) => json_response(StatusCode::OK, json!({"ok": true, "layout": value})),
        Err(error) => json_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({"ok": false, "error": error.to_string()}),
        ),
    }
}

/// Save the whole button/menu layout after server-side validation.
async fn admin_save_buttons(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let Some(layout) = payload.get("layout") else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Missing layout."}),
        );
    };
    match crate::buttons::replace_layout_with_role_policy(
        &app.db,
        layout,
        session.row.id == app.settings.owner_id,
    ) {
        Ok(count) => {
            app.db.log_action(
                session.row.id,
                "api:buttons_save",
                &format!("{count} buttons saved from the Mini App"),
            );
            let saved = crate::buttons::snapshot();
            json_response(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "message": "Button layout saved.",
                    "layout": serde_json::to_value(&saved).unwrap_or(Value::Null),
                }),
            )
        }
        Err(error) => json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": error}),
        ),
    }
}

async fn admin_broadcast(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    let queue = app
        .db
        .latest_background_job("broadcast", "running")
        .or_else(|| app.db.latest_background_job("broadcast", "queued"))
        .or_else(|| app.db.latest_background_job("broadcast", "paused"))
        .or_else(|| app.db.latest_background_job("broadcast", "failed"));
    match app.db.broadcast_job() {
        Some(job) => json_response(
            StatusCode::OK,
            json!({
                "ok": true,
                "job": {
                    "status": job.status,
                    "sent": job.sent,
                    "blocked": job.blocked,
                    "failed": job.failed,
                    "remaining": app.db.broadcast_targets_after(job.cursor).len(),
                    "queue": queue.map(|queued| json!({
                        "status": queued.status,
                        "attempts": queued.attempts,
                        "max_attempts": queued.max_attempts,
                        "progress_current": queued.progress_current,
                        "progress_total": queued.progress_total,
                        "progress_message": queued.progress_message,
                        "last_error": queued.last_error
                    }))
                }
            }),
        ),
        None => json_response(StatusCode::OK, json!({"ok": true, "job": Value::Null})),
    }
}

/// Pause, resume or discard the running broadcast from the Mini App.
async fn admin_broadcast_action(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let action = payload.get("action").and_then(|v| v.as_str()).unwrap_or("");
    match action {
        "pause" => {
            if app.db.broadcast_job().is_none() {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "There is no broadcast to pause."}),
                );
            }
            app.request_broadcast_pause();
            app.db
                .log_action(session.row.id, "api:broadcast_pause", "mini app");
            json_response(
                StatusCode::OK,
                json!({"ok": true, "message": "Pausing after the current message."}),
            )
        }
        "resume" => {
            let Some(mut job) = app.db.broadcast_job() else {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "Nothing to resume."}),
                );
            };
            if !job.paused() {
                return json_response(
                    StatusCode::CONFLICT,
                    json!({"ok": false, "error": "The broadcast is not paused."}),
                );
            }
            app.clear_broadcast_pause();
            let resumed = app
                .db
                .latest_background_job("broadcast", "paused")
                .filter(|queued| app.db.resume_background_job(queued.id))
                .map(|queued| queued.id);
            if resumed.is_none() {
                let nonce = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                let key = format!("broadcast-resume-api:{}:{nonce}", job.admin_chat);
                if let Err(error) = app.db.enqueue_background_job("broadcast", &key, "{}", 5) {
                    log::error!("Mini App could not resume broadcast queue: {error}");
                    return json_response(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        json!({"ok": false, "error": "The broadcast could not be resumed."}),
                    );
                }
            }
            job.status = crate::db::Db::BROADCAST_RUNNING.to_string();
            app.db.save_broadcast_job(&job);
            app.db
                .log_action(session.row.id, "api:broadcast_resume", "mini app");
            json_response(
                StatusCode::OK,
                json!({"ok": true, "message": "Broadcast resumed."}),
            )
        }
        "discard" => {
            for status in ["paused", "queued", "failed"] {
                if let Some(queued) = app.db.latest_background_job("broadcast", status) {
                    app.db.cancel_background_job(queued.id);
                }
            }
            app.db.clear_broadcast_job();
            app.clear_broadcast_pause();
            app.db
                .log_action(session.row.id, "api:broadcast_discard", "mini app");
            json_response(
                StatusCode::OK,
                json!({"ok": true, "message": "Broadcast job discarded."}),
            )
        }
        _ => json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Unknown broadcast action."}),
        ),
    }
}

async fn admin_provider_sync(
    State(app): State<SharedApp>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    match crate::otp_api::sync_augestel_numbers(&app).await {
        Ok(result) => json_response(StatusCode::OK, json!({"ok": true, "sync": result})),
        Err(message) => {
            let status = if message.to_lowercase().contains("wait at least") {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::BAD_GATEWAY
            };
            let text = if status == StatusCode::TOO_MANY_REQUESTS {
                message
            } else {
                "Provider API sync failed. Check the active API key and provider API status."
                    .to_string()
            };
            json_response(status, json!({"ok": false, "error": text}))
        }
    }
}

async fn admin_overview(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if session.row.id != app.settings.owner_id && !app.is_admin(session.row.id) {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Administrator access required."}),
        );
    }
    let stats = app.db.stats();
    let inventory = app.db.inventory_counts();
    let inventory_json: Vec<Value> = inventory
        .iter()
        .map(|(service, country, count)| {
            json!({"service": service, "country": country, "count": count})
        })
        .collect();
    let available: i64 = inventory.iter().map(|(_, _, c)| *c).sum();
    let mut services: Vec<String> = app
        .db
        .get_setting("custom_services", "")
        .split('\n')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    for name in app.db.list_phone_number_services() {
        if !services.contains(&name) {
            services.push(name);
        }
    }
    json_response(
        StatusCode::OK,
        json!({
            "ok": true,
            "stats": {
                "users": stats.total,
                "active_users": stats.active,
                "banned_users": stats.banned,
                "available_numbers": available,
                "pending_provider_numbers": app.db.pending_count(),
            },
            "active_services": app.db.list_active_services(),
            "services": services,
            "inventory": inventory_json,
        }),
    )
}

async fn admin_user(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    let q = query
        .get("q")
        .cloned()
        .unwrap_or_default()
        .trim()
        .to_string();
    if q.is_empty() {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Enter a Telegram user ID or username."}),
        );
    }
    let Some(user) = app.db.find_user(&q) else {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "User not found. They may need to start the bot first."}),
        );
    };
    json_response(
        StatusCode::OK,
        json!({"ok": true, "user": session_json(&user)}),
    )
}

async fn admin_update_user(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid user update."}),
        );
    };
    let user_id = match payload.get("user_id").and_then(|v| v.as_i64()) {
        Some(id) => id,
        None => {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": "Invalid user update."}),
            )
        }
    };
    if app.db.get_user(user_id).is_none() {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "User not found."}),
        );
    }
    if user_id == app.settings.owner_id {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "The owner account cannot be modified here."}),
        );
    }
    if let Some(banned) = payload.get("banned").and_then(|v| v.as_bool()) {
        app.db.set_banned(user_id, banned);
        app.db.set_active(user_id, !banned);
    }
    if let Some(delta_value) = payload.get("points_delta") {
        let delta = match delta_value.as_i64() {
            Some(d) => d,
            None => {
                return json_response(
                    StatusCode::BAD_REQUEST,
                    json!({"ok": false, "error": "Buy Coin adjustment must be an integer."}),
                )
            }
        };
        if delta == 0 || delta.abs() > 1_000_000 {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": "Buy Coin adjustment must be between -1000000 and 1000000, excluding zero."}),
            );
        }
        if !app
            .db
            .adjust_points(user_id, delta, "admin_adjustment", Some(session.row.id))
        {
            return json_response(
                StatusCode::CONFLICT,
                json!({"ok": false, "error": "Could not update Buy Coin balance. Check the balance and try again."}),
            );
        }
    }
    let updated = app.db.get_user(user_id).unwrap_or_default();
    json_response(
        StatusCode::OK,
        json!({"ok": true, "user": session_json(&updated)}),
    )
}

const SETTING_KEYS: &[&str] = &[
    "maintenance",
    "otp_template",
    "button_customizations",
    "support_url",
    "official_url",
    "custom_services",
];

async fn admin_settings(State(app): State<SharedApp>, headers: HeaderMap) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    let mut values = serde_json::Map::new();
    for key in SETTING_KEYS {
        values.insert((*key).to_string(), json!(app.db.get_setting(key, "")));
    }
    json_response(StatusCode::OK, json!({"ok": true, "settings": values}))
}

async fn admin_save_settings(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(error) = require_admin(&app, &headers).await {
        return error;
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let Some(obj) = payload.as_object() else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    for (key, value) in obj {
        if !SETTING_KEYS.contains(&key.as_str()) {
            continue;
        }
        let Some(value) = value.as_str() else {
            continue;
        };
        if value.chars().count() > 10000 {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": format!("Setting {key} is too long.")}),
            );
        }
        if (key == "support_url" || key == "official_url")
            && !value.is_empty()
            && value != "-"
            && !crate::app::valid_url(value)
        {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": format!("Invalid URL for {key}.")}),
            );
        }
        if key == "maintenance" && value != "0" && value != "1" {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": "maintenance must be 0 or 1."}),
            );
        }
        if key == "button_customizations"
            && !serde_json::from_str::<Value>(if value.is_empty() { "{}" } else { value })
                .map(|v| v.is_object())
                .unwrap_or(false)
        {
            return json_response(
                StatusCode::BAD_REQUEST,
                json!({"ok": false, "error": "Button configuration must be valid JSON."}),
            );
        }
        app.db.set_setting(key, value);
    }
    if obj.contains_key("button_customizations") {
        if let Ok(value) =
            serde_json::from_str::<Value>(&app.db.get_setting("button_customizations", "{}"))
        {
            crate::keyboards::set_button_customizations(&value);
            crate::i18n::apply_button_customizations(&value);
        }
    }
    json_response(
        StatusCode::OK,
        json!({"ok": true, "message": "Settings saved."}),
    )
}

async fn admin_add_number(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if session.row.id != app.settings.owner_id && !app.is_admin(session.row.id) {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Administrator access required."}),
        );
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let service = payload
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(40)
        .collect::<String>();
    let country = payload
        .get("country")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(60)
        .collect::<String>();
    let raw_number = payload
        .get("number")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let activate = payload.get("activate").and_then(|v| v.as_bool()) != Some(false);

    let number: String = raw_number
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '(' | ')' | '.' | '-'))
        .collect();
    let mut known: Vec<String> = app
        .db
        .get_setting("custom_services", "")
        .split('\n')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    for name in app.db.list_phone_number_services() {
        if !known.contains(&name) {
            known.push(name);
        }
    }
    let canonical = known
        .iter()
        .find(|name| name.eq_ignore_ascii_case(&service))
        .cloned();
    let valid_number = Regex::new(r"^\+?\d{7,20}$")
        .map(|re| re.is_match(&number))
        .unwrap_or(false);
    let Some(canonical) = canonical else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Enter a service, country and valid international number."}),
        );
    };
    if country.is_empty() || !valid_number {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Enter a service, country and valid international number."}),
        );
    }
    if !app.db.add_phone_number(&canonical, &country, &number) {
        return json_response(
            StatusCode::CONFLICT,
            json!({"ok": false, "error": "This number already exists in the inventory."}),
        );
    }
    if activate {
        let active = app.db.list_active_services();
        if !active.iter().any(|s| s.eq_ignore_ascii_case(&canonical)) {
            app.db.toggle_service_active(&canonical);
        }
    }
    json_response(
        StatusCode::CREATED,
        json!({"ok": true, "message": "Number added to inventory.", "number": number}),
    )
}

async fn admin_create_service(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if session.row.id != app.settings.owner_id && !app.is_admin(session.row.id) {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Administrator access required."}),
        );
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let service = payload
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if service.is_empty()
        || service.chars().count() > 40
        || service.chars().any(|c| (c as u32) < 32)
    {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Service name must be 1–40 characters."}),
        );
    }
    let mut existing: Vec<String> = app
        .db
        .get_setting("custom_services", "")
        .split('\n')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    for name in app.db.list_phone_number_services() {
        if !existing.contains(&name) {
            existing.push(name);
        }
    }
    if existing
        .iter()
        .any(|name| name.eq_ignore_ascii_case(&service))
    {
        return json_response(
            StatusCode::CONFLICT,
            json!({"ok": false, "error": "That service already exists."}),
        );
    }
    existing.push(service.clone());
    app.db.set_setting("custom_services", &existing.join("\n"));
    json_response(
        StatusCode::CREATED,
        json!({"ok": true, "service": service, "active": false}),
    )
}

async fn admin_toggle_service(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let session = match require_admin(&app, &headers).await {
        Ok(s) => s,
        Err(error) => return error,
    };
    if session.row.id != app.settings.owner_id && !app.is_admin(session.row.id) {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Administrator access required."}),
        );
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid request body."}),
        );
    };
    let service = payload
        .get("service")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(40)
        .collect::<String>();
    let mut services: Vec<String> = app
        .db
        .get_setting("custom_services", "")
        .split('\n')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    for name in app.db.list_phone_number_services() {
        if !services.contains(&name) {
            services.push(name);
        }
    }
    let Some(canonical) = services
        .iter()
        .find(|item| item.eq_ignore_ascii_case(&service))
        .cloned()
    else {
        return json_response(
            StatusCode::NOT_FOUND,
            json!({"ok": false, "error": "Service not found in inventory."}),
        );
    };
    let active = app.db.toggle_service_active(&canonical);
    json_response(
        StatusCode::OK,
        json!({"ok": true, "service": canonical, "active": active}),
    )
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

async fn ksi_webhook(
    State(app): State<SharedApp>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let secret = app.settings.ksi_webhook_secret.trim().to_string();
    if secret.is_empty() {
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"ok": false, "error": "Webhook secret is not configured."}),
        );
    }
    let signature = headers
        .get("X-KSIIPRNTECHNOLOGY-Signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string();
    let mut mac = match HmacSha256::new_from_slice(secret.as_bytes()) {
        Ok(m) => m,
        Err(_) => {
            return json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({"ok": false, "error": "Webhook secret is not configured."}),
            )
        }
    };
    mac.update(&body);
    // Constant-time verification of the "sha256=<hex>" header, like hmac.compare_digest.
    let valid = signature
        .strip_prefix("sha256=")
        .and_then(|hex_tag| hex::decode(hex_tag).ok())
        .map(|tag| mac.verify_slice(&tag).is_ok())
        .unwrap_or(false);
    if !valid {
        return json_response(
            StatusCode::UNAUTHORIZED,
            json!({"ok": false, "error": "Invalid webhook signature."}),
        );
    }
    let Some(payload) = body_json(&body) else {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid JSON body."}),
        );
    };
    if !payload.is_object() {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Invalid event payload."}),
        );
    }
    let event = payload
        .get("event")
        .and_then(|v| v.as_str())
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            headers
                .get("X-KSIIPRNTECHNOLOGY-Event")
                .and_then(|v| v.to_str().ok())
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or("")
        .to_string();
    let data = payload.get("data").unwrap_or(&payload).clone();
    if !data.is_object() {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Missing event data."}),
        );
    }
    if event != "message.received" {
        log::info!(
            "Acknowledged KSI webhook event: {}",
            &event[..event.len().min(60)]
        );
        return json_response(StatusCode::OK, json!({"ok": true, "event": event}));
    }
    let number = data
        .get("number")
        .or_else(|| data.get("phone_number"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let message = data
        .get("message")
        .or_else(|| data.get("text"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let status = data
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if number.is_empty() || message.is_empty() {
        return json_response(
            StatusCode::BAD_REQUEST,
            json!({"ok": false, "error": "Message event is missing number or message."}),
        );
    }
    if !status.is_empty()
        && !matches!(
            status.as_str(),
            "delivered" | "received" | "success" | "successful"
        )
    {
        return json_response(
            StatusCode::OK,
            json!({"ok": true, "ignored": "message was not delivered"}),
        );
    }
    let received = data
        .get("received_at")
        .and_then(|v| v.as_str())
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            payload
                .get("timestamp")
                .and_then(|v| v.as_str())
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or("")
        .to_string();
    let source = data
        .get("source")
        .or_else(|| data.get("type"))
        .and_then(|v| v.as_str())
        .unwrap_or("SMS")
        .to_string();
    let raw_id = data
        .get("id")
        .or_else(|| data.get("message_id"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let dedupe = if raw_id.is_empty() {
        // Same key derivation as the Python implementation, so existing rows still dedupe.
        let mut hasher = Sha256::new();
        hasher.update(format!("{number}|{received}|{source}|{message}").as_bytes());
        hex::encode(hasher.finalize())
    } else {
        raw_id
    };
    if !app.db.save_otp_once(&dedupe, &number, &message, &received) {
        return json_response(StatusCode::OK, json!({"ok": true, "duplicate": true}));
    }

    let tenant_route = app.db.tenant_otp_route(&number);
    if app.db.has_tenant_number_assignment(&number) && tenant_route.is_none() {
        // Do not leave a dedupe marker when routing is temporarily unavailable:
        // the provider must be able to retry after the customer bot is restored.
        app.db.remove_otp_once(&dedupe);
        return json_response(
            StatusCode::SERVICE_UNAVAILABLE,
            json!({"ok": false, "error": "The assigned customer bot route is not currently available."}),
        );
    }

    // Resolve tenant-owned reservations first so a customer OTP is delivered
    // through that customer's bot and never crosses into another tenant.
    if let Some(route) = tenant_route {
        let token = match crate::secrets::decrypt_bot_token(
            &app.settings.bot_token_encryption_key,
            &route.encrypted_token,
        ) {
            Ok(token) => token,
            Err(error) => {
                log::error!("Could not decrypt customer bot token for OTP delivery: {error}");
                app.db.remove_otp_once(&dedupe);
                return json_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    json!({"ok": false, "error": "Customer bot credentials are temporarily unavailable."}),
                );
            }
        };
        let tenant_bot = match app.tenant_bot_client(route.telegram_bot_id) {
            Some(bot) => bot,
            None => {
                match crate::api::Tg::new_with_base(token, app.settings.telegram_api_base.clone())
                    .await
                {
                    Ok(bot) if bot.id == route.telegram_bot_id => bot,
                    _ => {
                        log::error!(
                            "Customer bot identity could not be verified for OTP delivery."
                        );
                        app.db.remove_otp_once(&dedupe);
                        return json_response(
                            StatusCode::BAD_GATEWAY,
                            json!({"ok": false, "error": "Customer bot delivery is temporarily unavailable."}),
                        );
                    }
                }
            }
        };
        let code = extract_code(&message).unwrap_or_else(|| "not detected".into());
        let masked_number = crate::ui::mask_number(&route.number);
        let private_text = if code == "not detected" {
            format!(
                "🔐 <b>New verification message</b>\n\nService: <b>{}</b>\nCountry: <b>{}</b>\nNumber: <code>{}</code>\nTime: {}\n\nMessage:\n<pre>{}</pre>",
                html_escape(&route.service),
                html_escape(&route.country),
                html_escape(&route.number),
                html_escape(if received.is_empty() { "N/A" } else { &received }),
                html_escape(&message.chars().take(1800).collect::<String>())
            )
        } else {
            format!(
                "🔐 <b>Your verification code</b>\n\nService: <b>{}</b>\nCountry: <b>{}</b>\nNumber: <code>{}</code>\nCode: <code>{}</code>\nTime: {}",
                html_escape(&route.service),
                html_escape(&route.country),
                html_escape(&route.number),
                html_escape(&code),
                html_escape(if received.is_empty() { "N/A" } else { &received })
            )
        };
        let private_delivered = match tenant_bot
            .send_message(&json!(route.telegram_user_id), &private_text, None)
            .await
        {
            Ok(_) => true,
            Err(error) => {
                log::warn!(
                    "Could not deliver tenant OTP privately to user {}: {}",
                    route.telegram_user_id,
                    error
                );
                false
            }
        };
        if !private_delivered {
            app.db.remove_otp_once(&dedupe);
            return json_response(
                StatusCode::BAD_GATEWAY,
                json!({"ok": false, "error": "OTP private delivery failed; the provider may retry this event."}),
            );
        }
        let channel_notified = if let Some(channel_id) = route.channel_id {
            let channel_text = format!(
                "🔔 <b>OTP notification</b>\n\nService: <b>{}</b>\nNumber: <code>{}</code>\n\n{}",
                html_escape(&route.service),
                html_escape(&masked_number),
                "A verification message was delivered privately to the order owner."
            );
            match tenant_bot
                .send_message(&json!(channel_id), &channel_text, None)
                .await
            {
                Ok(_) => true,
                Err(error) => {
                    log::warn!(
                        "Could not send masked OTP notification to customer channel {}: {}",
                        channel_id,
                        error
                    );
                    false
                }
            }
        } else {
            false
        };
        return json_response(
            StatusCode::OK,
            json!({
                "ok": true,
                "event": event,
                "tenant_routed": true,
                "private_delivered": private_delivered,
                "channel_notified": channel_notified
            }),
        );
    }

    let mut assigned = app.db.assigned_users_for_number(&number);
    if assigned.is_empty() {
        assigned = app
            .db
            .assigned_sessions_all()
            .into_iter()
            .filter(|(num, _)| digits(num) == digits(&number))
            .map(|(_, uid)| uid)
            .collect();
    }

    if !assigned.is_empty() {
        let code = extract_code(&message).unwrap_or_else(|| "not detected".into());
        let country = data
            .get("country")
            .or_else(|| data.get("country_name"))
            .or_else(|| data.get("range_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("N/A");
        let time = if received.is_empty() {
            "N/A".to_string()
        } else {
            received.clone()
        };
        let values: Vec<(&str, String)> = vec![
            ("language", "English / دری".into()),
            ("service", source.clone()),
            ("country", country.to_string()),
            ("number", number.clone()),
            ("code", code.clone()),
            ("time", time),
            ("message", message.chars().take(2500).collect()),
        ];
        let mut text = app.db.get_setting("otp_template", DEFAULT_OTP_TEMPLATE);
        for (key, value) in &values {
            text = text.replace(&format!("{{{key}}}"), &html_escape(value));
        }
        let markup = crate::handlers::user::copy_keyboard(
            if code == "not detected" || code.is_empty() {
                None
            } else {
                Some(&code)
            },
            &number,
        );
        let mut targets: Vec<i64> = assigned.clone();
        targets.sort_unstable();
        targets.dedup();
        for uid in targets {
            if let Err(err) = app.tg.send_message(&json!(uid), &text, Some(&markup)).await {
                log::warn!("Could not deliver OTP to user {uid}: {err}");
            }
        }
        if !app.settings.otp_channel_id.trim().is_empty() {
            if let Ok(channel_id) = app.settings.otp_channel_id.trim().parse::<i64>() {
                // Never broadcast an actual verification code to channel subscribers.
                let channel_text = format!(
                    "🔔 <b>OTP notification</b>\n\nService: <b>{}</b>\nNumber: <code>{}</code>\n\nThe verification message was delivered privately to the assigned user.",
                    html_escape(&source),
                    html_escape(&crate::ui::mask_number(&number))
                );
                let _ = app
                    .tg
                    .send_message(&json!(channel_id), &channel_text, None)
                    .await;
            }
        }
    }
    json_response(
        StatusCode::OK,
        json!({"ok": true, "event": event, "relayed": !assigned.is_empty()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request as HttpRequest;
    use axum::response::Response;
    use std::sync::Arc;
    use tower::ServiceExt;

    fn test_settings(db_path: std::path::PathBuf) -> crate::config::Settings {
        crate::config::Settings {
            bot_token: "123456:TEST".into(),
            telegram_api_base: "http://127.0.0.1:1".into(),
            owner_id: 1,
            db_path,
            log_level: "WARN".into(),
            broadcast_rate: 20.0,
            join_cache_seconds: 120,
            port: 0,
            web_host: "127.0.0.1".into(),
            mini_app_url: String::new(),
            augestel_api_base: "http://127.0.0.1:1".into(),
            augestel_api_key: String::new(),
            augestel_messages_path: "/messages".into(),
            otp_channel_id: String::new(),
            ksi_webhook_secret: String::new(),
            bot_token_encryption_key: String::new(),
            crypto_api_base: crate::crypto::DEFAULT_API_BASE.into(),
            crypto_api_key: String::new(),
            crypto_pay_currency: "usdttrc20".into(),
        }
    }

    fn test_app() -> (tempfile::TempDir, SharedApp) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("miniapp-test.db");
        let db = Arc::new(crate::db::Db::open(&path).expect("open db"));
        let tg = crate::api::Tg::test_bot("123456:TEST");
        let app: SharedApp = Arc::new(crate::app::App::new(test_settings(path), db, tg));
        (dir, app)
    }

    fn signed_init_data(user_id: i64) -> String {
        let auth_date = now_seconds();
        let user = format!(r#"{{"id":{user_id},"first_name":"Test"}}"#);
        let values = [("auth_date", auth_date.to_string()), ("user", user)];
        let check_string = values
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut secret = HmacSha256::new_from_slice(b"WebAppData").expect("hmac");
        secret.update(b"123456:TEST");
        let secret_key = secret.finalize().into_bytes();
        let mut mac = HmacSha256::new_from_slice(&secret_key).expect("hmac");
        mac.update(check_string.as_bytes());
        let hash = hex::encode(mac.finalize().into_bytes());
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("auth_date", &auth_date.to_string())
            .append_pair("user", &values[1].1)
            .append_pair("hash", &hash)
            .finish()
    }

    fn test_app_with_provider(base: &str) -> (tempfile::TempDir, SharedApp) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("miniapp-crypto.db");
        let mut settings = test_settings(path.clone());
        settings.crypto_api_base = base.to_string();
        settings.crypto_api_key = "test-key".into();
        let db = Arc::new(crate::db::Db::open(&path).expect("open db"));
        let tg = crate::api::Tg::test_bot("123456:TEST");
        let app: SharedApp = Arc::new(crate::app::App::new(settings, db, tg));
        (dir, app)
    }

    async fn fake_provider_create() -> Json<Value> {
        Json(json!({
            "payment_id": "50771234",
            "pay_address": "TXyzTestAddress",
            "pay_amount": "10.0",
            "pay_currency": "usdttrc20",
        }))
    }

    async fn fake_provider_status() -> Json<Value> {
        Json(json!({
            "payment_status": "finished",
            "actually_paid": 10.0,
            "pay_amount": 10.0,
            "pay_currency": "usdttrc20",
        }))
    }

    async fn fake_provider() -> (String, tokio::task::JoinHandle<()>) {
        let router = Router::new()
            .route("/v1/payment", post(fake_provider_create))
            .route("/v1/payment/{id}", get(fake_provider_status));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind fake provider");
        let addr = listener.local_addr().expect("local addr");
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, router).await;
        });
        (format!("http://{addr}/v1"), handle)
    }

    fn get_auth(uri: &str, user_id: i64) -> HttpRequest<Body> {
        HttpRequest::builder()
            .uri(uri)
            .header("X-Telegram-Init-Data", signed_init_data(user_id))
            .body(Body::empty())
            .expect("request")
    }

    fn post_auth(uri: &str, user_id: i64, body: Value) -> HttpRequest<Body> {
        HttpRequest::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json")
            .header("X-Telegram-Init-Data", signed_init_data(user_id))
            .body(Body::from(body.to_string()))
            .expect("request")
    }

    async fn response_json(response: Response) -> Value {
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        serde_json::from_slice(&bytes).expect("json body")
    }

    #[tokio::test]
    async fn crypto_topup_api_requires_login_and_is_off_without_a_key() {
        let (_dir, app) = test_app();
        app.db.touch_user(42, "Test", "test", None);
        let router = build_router(app);

        let response = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .uri("/api/crypto")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let response = router
            .clone()
            .oneshot(get_auth("/api/crypto", 42))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(body["enabled"], json!(false));

        let response = router
            .oneshot(post_auth(
                "/api/crypto/invoice",
                42,
                json!({"price_cents": 500}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response_json(response).await["code"], json!("unavailable"));
    }

    #[tokio::test]
    async fn crypto_topup_creates_an_invoice_and_credits_it_once() {
        let (base, provider) = fake_provider().await;
        let (_dir, app) = test_app_with_provider(&base);
        app.db.touch_user(42, "Test", "test", None);
        app.db.touch_user(43, "Other", "other", None);
        let router = build_router(app.clone());

        // The overview lists packages from the server list and the current rate.
        let response = router
            .clone()
            .oneshot(get_auth("/api/crypto", 42))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(body["enabled"], json!(true));
        assert_eq!(body["points_per_usd"], json!(100));
        assert_eq!(body["packages"][0]["price_cents"], json!(500));
        assert!(body["invoices"].as_array().expect("invoices").is_empty());

        // An amount outside the package list is rejected before any provider call.
        let response = router
            .clone()
            .oneshot(post_auth(
                "/api/crypto/invoice",
                42,
                json!({"price_cents": 123}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            response_json(response).await["code"],
            json!("invalid_amount")
        );

        // A whitelisted package creates an invoice with a deposit address.
        let response = router
            .clone()
            .oneshot(post_auth(
                "/api/crypto/invoice",
                42,
                json!({"price_cents": 500}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(body["invoice"]["pay_address"], json!("TXyzTestAddress"));
        assert_eq!(body["invoice"]["points"], json!(500));
        assert_eq!(body["invoice"]["status"], json!("waiting"));
        let reference = body["invoice"]["reference"]
            .as_str()
            .expect("reference")
            .to_string();

        // The overview shows the caller's unpaid invoice.
        let response = router
            .clone()
            .oneshot(get_auth("/api/crypto", 42))
            .await
            .expect("response");
        let body = response_json(response).await;
        assert_eq!(body["invoices"][0]["reference"], json!(reference));

        // The cooldown blocks a second invoice right away.
        let response = router
            .clone()
            .oneshot(post_auth(
                "/api/crypto/invoice",
                42,
                json!({"price_cents": 500}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(response_json(response).await["code"], json!("cooldown"));

        // Another user cannot check this invoice.
        let response = router
            .clone()
            .oneshot(post_auth(
                "/api/crypto/check",
                43,
                json!({"reference": reference}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        // The owner checks it; the provider reports it paid and points are added.
        let response = router
            .clone()
            .oneshot(post_auth(
                "/api/crypto/check",
                42,
                json!({"reference": reference}),
            ))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let body = response_json(response).await;
        assert_eq!(body["invoice"]["status"], json!("credited"));
        assert_eq!(body["balance"], json!(500));
        assert_eq!(app.db.get_user(42).expect("user").points, 500);

        // Checking a credited invoice again never credits it twice.
        let response = router
            .oneshot(post_auth(
                "/api/crypto/check",
                42,
                json!({"reference": reference}),
            ))
            .await
            .expect("response");
        let body = response_json(response).await;
        assert_eq!(body["balance"], json!(500));
        assert_eq!(app.db.get_user(42).expect("user").points, 500);
        assert_eq!(app.db.get_user(43).expect("other").points, 0);
        provider.abort();
    }
}
