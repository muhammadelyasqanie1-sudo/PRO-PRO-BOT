//! Authenticated Telegram Mini App API, static UI, health check and provider webhook.
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::extract::{Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{middleware, Json, Router};
use hmac::{Hmac, KeyInit, Mac};
use regex::Regex;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::app::SharedApp;
use crate::db::{digits, User};
use crate::i18n::DEFAULT_OTP_TEMPLATE;
use crate::ui::html_escape;

type HmacSha256 = Hmac<Sha256>;
const MAX_INIT_AGE_SECONDS: u64 = 60 * 60 * 24;

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b2 & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// CSP hash source for each plain `<tag>...</tag>` block in the embedded page.
fn inline_element_hashes(html: &str, tag: &str) -> Vec<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let mut hashes = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else {
            break;
        };
        let digest = Sha256::digest(after[..end].as_bytes());
        hashes.push(format!("'sha256-{}'", base64_encode(&digest)));
        rest = &after[end + close.len()..];
    }
    hashes
}

/// Content Security Policy for the Mini App page. The inline script and style
/// blocks are allowed by their SHA-256 hashes, so an injected script or style
/// tag does not run even if an XSS bug appears. Telegram's SDK script is the
/// only remote script allowed. The page still uses inline style attributes for
/// layout, so those stay allowed through `style-src-attr`; they cannot run
/// script. The page may be framed by Telegram Web, so that origin is listed in
/// `frame-ancestors`.
static CONTENT_SECURITY_POLICY: once_cell::sync::Lazy<String> = once_cell::sync::Lazy::new(|| {
    let html = include_str!("../webapp/index.html");
    let styles = inline_element_hashes(html, "style");
    let scripts = inline_element_hashes(html, "script");
    let mut style_sources = vec!["'self'".to_string()];
    style_sources.extend(styles);
    let mut script_sources = vec!["'self'".to_string(), "https://telegram.org".to_string()];
    script_sources.extend(scripts);
    format!(
        "default-src 'self'; script-src {}; style-src {}; style-src-attr 'unsafe-inline'; img-src 'self' data: https:; font-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self' https://web.telegram.org https://*.telegram.org",
        script_sources.join(" "),
        style_sources.join(" ")
    )
});

/// Add hardening headers to every response and keep API responses out of any
/// browser or proxy cache, since they carry account data.
async fn security_headers(request: Request, next: Next) -> Response {
    let is_api = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if let Ok(value) = HeaderValue::from_str(CONTENT_SECURITY_POLICY.as_str()) {
        headers.insert(header::CONTENT_SECURITY_POLICY, value);
    }
    if is_api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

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
        .layer(middleware::from_fn(security_headers))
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

fn readiness_response(result: Result<(), String>) -> (StatusCode, Json<Value>) {
    match result {
        Ok(()) => (StatusCode::OK, Json(json!({"ok": true, "database": "ok"}))),
        Err(error) => {
            // Keep database details in the log, not in a public response.
            log::error!("Readiness check failed: {error}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"ok": false, "database": "unavailable"})),
            )
        }
    }
}

async fn ready(State(app): State<SharedApp>) -> impl IntoResponse {
    readiness_response(app.db.ping())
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
    // Only the owner may change another administrator's account.
    if app.db.is_admin(user_id) && session.row.id != app.settings.owner_id {
        return json_response(
            StatusCode::FORBIDDEN,
            json!({"ok": false, "error": "Only the owner can modify administrator accounts."}),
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

    #[test]
    fn csp_uses_hashes_for_inline_blocks_and_no_unsafe_inline_for_elements() {
        let csp = CONTENT_SECURITY_POLICY.as_str();
        let directives: Vec<&str> = csp.split(';').map(|part| part.trim()).collect();
        let script_src = directives
            .iter()
            .find(|part| part.starts_with("script-src "))
            .expect("script-src directive");
        let style_src = directives
            .iter()
            .find(|part| part.starts_with("style-src "))
            .expect("style-src directive");
        assert!(!script_src.contains("'unsafe-inline'"), "{script_src}");
        assert!(!style_src.contains("'unsafe-inline'"), "{style_src}");
        assert!(style_src.contains("'sha256-"), "{style_src}");
        assert!(script_src.contains("'sha256-"), "{script_src}");
        let html = include_str!("../webapp/index.html");
        for hash in inline_element_hashes(html, "script") {
            assert!(script_src.contains(&hash), "missing script hash {hash}");
        }
        for hash in inline_element_hashes(html, "style") {
            assert!(style_src.contains(&hash), "missing style hash {hash}");
        }
    }

    #[tokio::test]
    async fn hardening_headers_are_set_and_api_responses_are_not_cached() {
        let (_dir, app) = test_app();
        let router = build_router(app);

        let response = router
            .clone()
            .oneshot(
                HttpRequest::builder()
                    .uri("/")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers();
        assert_eq!(
            headers
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            headers
                .get(header::REFERRER_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some("no-referrer")
        );
        assert_eq!(
            headers
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some(CONTENT_SECURITY_POLICY.as_str())
        );
        assert!(headers.get(header::CACHE_CONTROL).is_none());

        // An unauthenticated API call is rejected and must not be cached.
        let response = router
            .oneshot(
                HttpRequest::builder()
                    .uri("/api/me")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .and_then(|v| v.to_str().ok()),
            Some("no-store")
        );
    }

    #[tokio::test]
    async fn readiness_hides_database_error_details() {
        let (_status, body) = readiness_response(Err(
            "unable to open database file /secret/path/bot.db".to_string(),
        ));
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["database"], json!("unavailable"));
        assert!(!body.to_string().contains("/secret/path"));
        assert!(!body.to_string().to_lowercase().contains("unable"));
        let (status, body) = readiness_response(Ok(()));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["database"], json!("ok"));
    }

    #[tokio::test]
    async fn only_the_owner_can_modify_administrator_accounts() {
        let (_dir, app) = test_app();
        for id in [1_i64, 2, 3, 4] {
            app.db.touch_user(id, "Test", "test", None);
        }
        app.db.add_admin(2);
        app.db.add_admin(3);
        let router = build_router(app);

        let update = |actor: i64, target: i64| {
            HttpRequest::builder()
                .method("POST")
                .uri("/api/admin/user")
                .header("content-type", "application/json")
                .header("X-Telegram-Init-Data", signed_init_data(actor))
                .body(Body::from(
                    json!({"user_id": target, "banned": true}).to_string(),
                ))
                .expect("request")
        };

        // A non-owner admin cannot modify another admin.
        let response = router
            .clone()
            .oneshot(update(2, 3))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("Only the owner"), "{text}");

        // The same admin can still modify a regular user.
        let response = router
            .clone()
            .oneshot(update(2, 4))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);

        // The owner can modify an admin account.
        let response = router
            .clone()
            .oneshot(update(1, 3))
            .await
            .expect("response");
        assert_eq!(response.status(), StatusCode::OK);
    }
}
