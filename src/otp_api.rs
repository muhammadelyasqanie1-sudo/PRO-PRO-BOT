//! Provider inventory sync (numbers land in the pending-review queue).
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::app::SharedApp;

const MIN_SYNC_INTERVAL_SECONDS: u64 = 30;

fn endpoint(app: &SharedApp) -> String {
    let base = app.settings.augestel_api_base.trim_end_matches('/');
    let path = app.settings.augestel_messages_path.trim();
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

fn api_keys(app: &SharedApp) -> Vec<String> {
    let mut keys: Vec<String> = app
        .db
        .list_active_api_keys()
        .into_iter()
        .map(|k| k.api_key.trim().to_string())
        .filter(|k| !k.is_empty())
        .collect();
    let fallback = app.settings.augestel_api_key.trim();
    if !fallback.is_empty() && !keys.iter().any(|k| k == fallback) {
        keys.push(fallback.to_string());
    }
    keys
}

fn extract_records(payload: &Value) -> Vec<Value> {
    let mut current = payload.clone();
    if let Some(obj) = payload.as_object() {
        let mut found = false;
        for key in ["data", "items", "numbers", "results", "records"] {
            match obj.get(key) {
                Some(Value::Array(items)) => {
                    current = Value::Array(items.clone());
                    found = true;
                    break;
                }
                Some(Value::Object(inner)) => {
                    current = inner
                        .get("items")
                        .or_else(|| inner.get("data"))
                        .cloned()
                        .unwrap_or(Value::Array(vec![]));
                    found = true;
                    break;
                }
                _ => {}
            }
        }
        if !found {
            current = Value::Array(vec![Value::Object(obj.clone())]);
        }
    }
    let Some(items) = current.as_array() else {
        return Vec::new();
    };
    let mut records = Vec::new();
    for item in items {
        if let Some(text) = item.as_str() {
            records.push(serde_json::json!({"number": text, "country": "", "range_name": ""}));
            continue;
        }
        let Some(obj) = item.as_object() else {
            continue;
        };
        let pick = |keys: &[&str]| -> String {
            keys.iter()
                .find_map(|k| obj.get(*k).and_then(|v| v.as_str()))
                .unwrap_or("")
                .trim()
                .to_string()
        };
        let number = pick(&["number", "phone_number", "phone", "msisdn", "did"]);
        if number.is_empty() {
            continue;
        }
        let country = pick(&["country", "country_name", "countryCode"]);
        let range_name = pick(&["range", "range_name", "name"]);
        records.push(serde_json::json!({
            "number": number,
            "country": country,
            "range_name": range_name,
        }));
    }
    records
}

async fn call_provider(app: &SharedApp, url: &str, api_key: &str) -> Result<Vec<Value>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client
        .get(url)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("X-API-Key", api_key)
        .header("Accept", "application/json")
        .header("User-Agent", "num-bot/1.0")
        .query(&[("api_key", api_key)])
        .send()
        .await
        .map_err(|_| "Could not reach the provider API.".to_string())?;
    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err("The provider rejected every configured API key.".into());
    }
    if status == 429 {
        return Err("The provider is rate limiting requests. Wait at least a minute.".into());
    }
    if status >= 400 {
        return Err(format!("The provider API answered HTTP {status}."));
    }
    let payload: Value = response
        .json()
        .await
        .map_err(|_| "The provider returned a response that is not JSON.".to_string())?;
    if payload.get("success").and_then(|v| v.as_bool()) == Some(false) {
        return Err("The provider reported a failure for this request.".into());
    }
    let _ = app;
    Ok(extract_records(&payload))
}

/// Fetch the provider catalogue into the pending review queue.
pub async fn sync_augestel_numbers(app: &SharedApp) -> Result<Value, String> {
    let keys = api_keys(app);
    if keys.is_empty() {
        return Err(
            "No provider API key is configured. Add one under API keys or set AUGESTEL_API_KEY."
                .into(),
        );
    }
    let url = endpoint(app);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = app.db.get_setting("last_provider_sync", "");
    if let Ok(last) = last.parse::<u64>() {
        if now.saturating_sub(last) < MIN_SYNC_INTERVAL_SECONDS {
            let wait = MIN_SYNC_INTERVAL_SECONDS - now.saturating_sub(last);
            return Err(format!(
                "Please wait at least {} seconds between provider syncs.",
                wait.max(1)
            ));
        }
    }
    app.db.set_setting("last_provider_sync", &now.to_string());

    let mut records = Vec::new();
    let mut last_error: Option<String> = None;
    for key in &keys {
        match call_provider(app, &url, key).await {
            Ok(found) => {
                records = found;
                last_error = None;
                break;
            }
            Err(err) => last_error = Some(err),
        }
    }
    if let Some(err) = last_error {
        return Err(err);
    }
    if records.is_empty() {
        return Ok(serde_json::json!({"fetched": 0, "added": 0, "duplicates": 0}));
    }
    let (added, duplicates) = app.db.add_pending_provider_numbers(&records);
    Ok(serde_json::json!({
        "fetched": records.len(),
        "added": added,
        "duplicates": duplicates,
    }))
}
