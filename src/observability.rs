//! Low-cardinality HTTP observability and admin-only abuse counters.
use axum::extract::Request;
use axum::http::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static REQUESTS: AtomicU64 = AtomicU64::new(0);
static ERRORS: AtomicU64 = AtomicU64::new(0);
static RATE_LIMITED: AtomicU64 = AtomicU64::new(0);
static DURATION_MS: AtomicU64 = AtomicU64::new(0);
static SEQUENCE: AtomicU64 = AtomicU64::new(1);
static ABUSERS: Lazy<Mutex<HashMap<i64, u64>>> = Lazy::new(|| Mutex::new(HashMap::new()));

pub async fn track_request(request: Request, next: Next) -> Response {
    let method = request.method().to_string();
    let path = request.uri().path().to_string();
    let request_id = format!(
        "req-{}-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let started = std::time::Instant::now();
    let mut response = next.run(request).await;
    let elapsed = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    let status = response.status().as_u16();

    REQUESTS.fetch_add(1, Ordering::Relaxed);
    DURATION_MS.fetch_add(elapsed, Ordering::Relaxed);
    if status >= 500 {
        ERRORS.fetch_add(1, Ordering::Relaxed);
    }
    if status == 429 {
        RATE_LIMITED.fetch_add(1, Ordering::Relaxed);
    }
    if let Ok(value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", value);
    }
    log::info!(
        "http_request request_id={} method={} path={} status={} duration_ms={}",
        request_id,
        method,
        path,
        status,
        elapsed
    );
    response
}

pub fn record_rate_limited(user_id: i64) {
    let mut users = ABUSERS.lock().unwrap_or_else(|error| error.into_inner());
    if users.len() >= 10_000 && !users.contains_key(&user_id) {
        if let Some(oldest) = users
            .iter()
            .min_by_key(|(_, count)| *count)
            .map(|(id, _)| *id)
        {
            users.remove(&oldest);
        }
    }
    *users.entry(user_id).or_insert(0) += 1;
}

pub fn snapshot() -> Value {
    let mut top: Vec<(i64, u64)> = ABUSERS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .iter()
        .map(|(id, count)| (*id, *count))
        .collect();
    top.sort_by(|left, right| right.1.cmp(&left.1));
    top.truncate(10);

    json!({
        "ok": true,
        "http": {
            "requests_total": REQUESTS.load(Ordering::Relaxed),
            "server_errors_total": ERRORS.load(Ordering::Relaxed),
            "rate_limited_total": RATE_LIMITED.load(Ordering::Relaxed),
            "duration_ms_total": DURATION_MS.load(Ordering::Relaxed)
        },
        "rate_limit_abuse": {
            "tracked_users": top.len(),
            "top_users": top.into_iter().map(|(user_id, blocked_requests)| {
                json!({"telegram_user_id": user_id, "blocked_requests": blocked_requests})
            }).collect::<Vec<_>>()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abuse_counters_are_aggregated_and_snapshot_is_json() {
        record_rate_limited(9_876_543);
        let value = snapshot();
        assert!(value["ok"].as_bool().unwrap_or(false));
        assert!(
            value["rate_limit_abuse"]["tracked_users"]
                .as_u64()
                .unwrap_or(0)
                >= 1
        );
    }
}
