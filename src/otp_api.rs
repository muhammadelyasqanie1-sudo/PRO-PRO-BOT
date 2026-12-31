//! IVASMS inventory sync. Newly discovered numbers are staged for owner approval.
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::app::SharedApp;

const MIN_SYNC_INTERVAL_SECONDS: u64 = 55;
const PAGE_SIZE: u64 = 100;
const MAX_PAGES: u64 = 8;

fn endpoint(app: &SharedApp) -> String {
    let base = app.settings.augestel_api_base.trim_end_matches('/');
    let path = app.settings.augestel_messages_path.trim();
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

fn country_from_number(number: &str) -> &'static str {
    let digits: String = number.chars().filter(|c| c.is_ascii_digit()).collect();
    // Longest international prefixes first. Unknown prefixes remain explicitly unknown.
    for (prefix, country) in [
        ("93", "Afghanistan"),
        ("971", "United Arab Emirates"),
        ("966", "Saudi Arabia"),
        ("98", "Iran"),
        ("92", "Pakistan"),
        ("91", "India"),
        ("90", "Turkey"),
        ("44", "United Kingdom"),
        ("49", "Germany"),
        ("33", "France"),
        ("1", "United States/Canada"),
        ("61", "Australia"),
        ("62", "Indonesia"),
        ("63", "Philippines"),
        ("64", "New Zealand"),
        ("65", "Singapore"),
        ("81", "Japan"),
        ("82", "South Korea"),
        ("86", "China"),
        ("880", "Bangladesh"),
        ("977", "Nepal"),
        ("94", "Sri Lanka"),
        ("20", "Egypt"),
        ("27", "South Africa"),
        ("234", "Nigeria"),
        ("254", "Kenya"),
        ("255", "Tanzania"),
        ("256", "Uganda"),
        ("258", "Mozambique"),
        ("351", "Portugal"),
        ("352", "Luxembourg"),
        ("353", "Ireland"),
        ("354", "Iceland"),
        ("358", "Finland"),
        ("370", "Lithuania"),
        ("371", "Latvia"),
        ("372", "Estonia"),
        ("380", "Ukraine"),
        ("381", "Serbia"),
        ("385", "Croatia"),
        ("420", "Czechia"),
        ("421", "Slovakia"),
        ("852", "Hong Kong"),
        ("853", "Macau"),
        ("855", "Cambodia"),
        ("856", "Laos"),
        ("886", "Taiwan"),
        ("960", "Maldives"),
        ("961", "Lebanon"),
        ("962", "Jordan"),
        ("963", "Syria"),
        ("964", "Iraq"),
        ("965", "Kuwait"),
        ("967", "Yemen"),
        ("968", "Oman"),
        ("970", "Palestine"),
        ("972", "Israel"),
        ("973", "Bahrain"),
        ("974", "Qatar"),
        ("975", "Bhutan"),
        ("976", "Mongolia"),
        ("992", "Tajikistan"),
        ("993", "Turkmenistan"),
        ("994", "Azerbaijan"),
        ("995", "Georgia"),
        ("996", "Kyrgyzstan"),
        ("998", "Uzbekistan"),
    ] {
        if digits.starts_with(prefix) {
            return country;
        }
    }
    "Unknown"
}

fn extract_records(payload: &Value) -> Vec<Value> {
    let items = payload
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| payload.get("numbers").and_then(Value::as_array))
        .or_else(|| payload.get("items").and_then(Value::as_array))
        .or_else(|| payload.get("results").and_then(Value::as_array))
        .or_else(|| {
            payload
                .get("data")
                .and_then(|v| v.get("data"))
                .and_then(Value::as_array)
        })
        .or_else(|| {
            payload
                .get("data")
                .and_then(|v| v.get("items"))
                .and_then(Value::as_array)
        })
        .or_else(|| payload.as_array());

    let Some(items) = items else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let pick = |keys: &[&str]| {
                keys.iter()
                    .find_map(|key| {
                        obj.get(*key)
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|v| !v.is_empty())
                    })
                    .unwrap_or("")
            };

            let number = pick(&["number", "phone_number", "phone", "msisdn", "did"]);
            if number.is_empty() {
                return None;
            }

            let range_name = pick(&["range_name", "range", "name"]);
            let explicit_country = pick(&["country", "country_name", "countryName"]);
            let country = if explicit_country.is_empty() {
                country_from_number(number)
            } else {
                explicit_country
            };

            Some(serde_json::json!({
                "number": number,
                "country": country,
                "range_name": range_name
            }))
        })
        .collect()
}

async fn fetch_page(
    app: &SharedApp,
    url: &str,
    api_key: &str,
    page: u64,
) -> Result<Vec<Value>, String> {
    let response = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|_| "Could not initialize the IVASMS API client.".to_string())?
        .get(url)
        .bearer_auth(api_key)
        .header("Accept", "application/json")
        .header("User-Agent", "SEDRAVOX/1.0")
        .query(&[
            ("per_page", PAGE_SIZE.to_string()),
            ("page", page.to_string()),
        ])
        .send()
        .await
        .map_err(|_| "Could not reach the IVASMS API.".to_string())?;

    let status = response.status().as_u16();
    if status == 401 || status == 403 {
        return Err("IVASMS rejected the configured API key (401/403).".into());
    }
    if status == 429 {
        return Err("IVASMS rate limit reached. Wait before syncing again.".into());
    }
    if status >= 400 {
        return Err(format!("IVASMS API returned HTTP {status}."));
    }

    let payload: Value = response
        .json()
        .await
        .map_err(|_| "IVASMS returned invalid JSON.".to_string())?;
    if payload.get("success").and_then(Value::as_bool) == Some(false) {
        return Err("IVASMS reported that the numbers request failed.".into());
    }

    let _ = app;
    Ok(extract_records(&payload))
}

/// Fetch the account's assigned numbers, stage new entries, and never publish them automatically.
pub async fn sync_ivasms_numbers(app: &SharedApp) -> Result<Value, String> {
    let key = app.settings.augestel_api_key.trim();
    if key.is_empty() {
        return Err("IVASMS_API_KEY is not configured in Railway Variables.".into());
    }

    let url = endpoint(app);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let last = app.db.get_setting("last_provider_sync", "");
    if let Ok(last) = last.parse::<u64>() {
        if now.saturating_sub(last) < MIN_SYNC_INTERVAL_SECONDS {
            return Err(format!(
                "Please wait {} seconds before the next IVASMS sync.",
                MIN_SYNC_INTERVAL_SECONDS - now.saturating_sub(last)
            ));
        }
    }

    let mut records = Vec::new();
    for page in 1..=MAX_PAGES {
        let found = fetch_page(app, &url, key, page).await?;
        let count = found.len();
        records.extend(found);
        if count < PAGE_SIZE as usize {
            break;
        }
    }

    let fetched = records.len();
    let (added, duplicates) = app.db.add_pending_provider_numbers(&records);
    app.db.set_setting("last_provider_sync", &now.to_string());
    Ok(serde_json::json!({
        "provider": "IVASMS",
        "fetched": fetched,
        "added": added,
        "duplicates": duplicates,
        "pending_approval": true
    }))
}

/// Backwards-compatible entry point used by the admin panel.
pub async fn sync_augestel_numbers(app: &SharedApp) -> Result<Value, String> {
    sync_ivasms_numbers(app).await
}
