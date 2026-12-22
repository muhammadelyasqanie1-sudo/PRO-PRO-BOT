//! Crypto deposits: invoice creation, provider status checks and the rules
//! that decide how many Buy Coin a payment is worth.
//!
//! Security rules enforced here:
//! * The price always comes from a server-side package list. A user cannot
//!   choose an arbitrary amount, and the amount is never taken from the chat.
//! * A payment is credited only when the provider itself reports it as paid and
//!   the paid crypto amount covers the invoice amount (0.5% rounding tolerance).
//! * The provider payment id is validated before it is used in a URL, so it
//!   cannot change the request path.
//! * The API key comes from the environment, is sent only to the provider and
//!   is never logged, stored in the database or echoed in an error message.
use std::time::Duration;

use once_cell::sync::Lazy;
use serde_json::{json, Value};

use crate::config::Settings;

pub const DEFAULT_API_BASE: &str = "https://api.nowpayments.io/v1";
/// Minutes an invoice stays payable before the poller closes it.
pub const TTL_MINUTES: i64 = 60;
/// Minimum wait between two invoice creations of the same user.
pub const CREATE_COOLDOWN_SECONDS: i64 = 45;
/// How many unpaid invoices one user may hold at the same time.
pub const MAX_OPEN_INVOICES: i64 = 2;
pub const MIN_PRICE_CENTS: i64 = 100;
pub const MAX_PRICE_CENTS: i64 = 100_000;
/// Underpayment tolerance, to absorb provider rounding of the paid amount.
const AMOUNT_TOLERANCE: f64 = 0.995;

static HTTP: Lazy<reqwest::Client> = Lazy::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .connect_timeout(Duration::from_secs(10))
        .build()
        .unwrap_or_default()
});

#[derive(Clone, Debug, Default)]
pub struct NewPayment {
    pub payment_id: String,
    pub pay_address: String,
    pub pay_amount: String,
    pub pay_currency: String,
}

#[derive(Clone, Debug, Default)]
pub struct PaymentStatus {
    pub state: String,
    pub actually_paid: f64,
    pub pay_amount: f64,
}

pub fn enabled(settings: &Settings) -> bool {
    !settings.crypto_api_key.trim().is_empty()
}

pub fn api_base(settings: &Settings) -> String {
    let base = settings.crypto_api_base.trim();
    if base.is_empty() {
        DEFAULT_API_BASE.to_string()
    } else {
        base.trim_end_matches('/').to_string()
    }
}

/// Dollar prices such as `"5,10,25,50"` become whole cents, de-duplicated and
/// clamped to a sane range. Anything unreadable is skipped, never guessed.
pub fn parse_packages(raw: &str) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for part in raw.split(',') {
        let cleaned = part.trim().trim_start_matches('$').replace(' ', "");
        let Ok(usd) = cleaned.parse::<f64>() else {
            continue;
        };
        if !usd.is_finite() {
            continue;
        }
        let cents = (usd * 100.0).round() as i64;
        if (MIN_PRICE_CENTS..=MAX_PRICE_CENTS).contains(&cents) && !out.contains(&cents) {
            out.push(cents);
        }
        if out.len() >= 6 {
            break;
        }
    }
    out.sort_unstable();
    out
}

pub fn price_usd(price_cents: i64) -> String {
    format!("{}.{:02}", price_cents / 100, (price_cents % 100).abs())
}

/// Provider ids are compared and used in a URL path, so keep them in a strict
/// character set instead of trusting the response body.
pub fn valid_payment_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn as_text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn as_amount(value: &Value, key: &str) -> f64 {
    let text = as_text(value, key).replace(',', "");
    text.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.0)
}

pub async fn create_payment(
    settings: &Settings,
    reference: &str,
    price_cents: i64,
    description: &str,
) -> Result<NewPayment, String> {
    if !enabled(settings) {
        return Err("Crypto payments are not configured.".into());
    }
    if !(MIN_PRICE_CENTS..=MAX_PRICE_CENTS).contains(&price_cents) {
        return Err("Unsupported deposit amount.".into());
    }
    if reference.is_empty() || reference.len() > 64 {
        return Err("Invalid invoice reference.".into());
    }
    let currency = settings.crypto_pay_currency.trim().to_lowercase();
    if currency.is_empty()
        || currency.len() > 32
        || !currency
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("Invalid pay currency setting.".into());
    }

    let url = format!("{}/payment", api_base(settings));
    let body = json!({
        "price_amount": price_cents as f64 / 100.0,
        "price_currency": "usd",
        "pay_currency": currency.clone(),
        "order_id": reference,
        "order_description": description.chars().take(120).collect::<String>(),
        "is_fixed_rate": true,
        "is_fee_paid_by_user": true,
    });
    let response = HTTP
        .post(&url)
        .header("x-api-key", settings.crypto_api_key.trim())
        .json(&body)
        .send()
        .await
        .map_err(|_| "The payment provider is unreachable.".to_string())?;

    let code = response.status();
    let text = response.text().await.unwrap_or_default();
    if !code.is_success() {
        // The status code is enough for support. Do not copy provider output
        // into a chat message or the logs.
        log::warn!("Crypto invoice creation rejected with HTTP {code}");
        return Err(format!(
            "The payment provider rejected the request (HTTP {}).",
            code.as_u16()
        ));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|_| "Invalid provider response.".to_string())?;
    let payment = NewPayment {
        payment_id: {
            let id = as_text(&value, "payment_id");
            if id.is_empty() {
                as_text(&value, "id")
            } else {
                id
            }
        },
        pay_address: as_text(&value, "pay_address"),
        pay_amount: as_text(&value, "pay_amount"),
        pay_currency: {
            let asset = as_text(&value, "pay_currency");
            if asset.is_empty() {
                currency
            } else {
                asset
            }
        },
    };
    if !valid_payment_id(&payment.payment_id) || payment.pay_address.is_empty() {
        return Err("The provider did not return a deposit address.".into());
    }
    Ok(payment)
}

pub async fn fetch_payment_status(
    settings: &Settings,
    payment_id: &str,
) -> Result<PaymentStatus, String> {
    if !enabled(settings) {
        return Err("Crypto payments are not configured.".into());
    }
    if !valid_payment_id(payment_id) {
        return Err("Invalid provider payment id.".into());
    }
    let url = format!("{}/payment/{}", api_base(settings), payment_id);
    let response = HTTP
        .get(&url)
        .header("x-api-key", settings.crypto_api_key.trim())
        .send()
        .await
        .map_err(|_| "The payment provider is unreachable.".to_string())?;
    let code = response.status();
    let text = response.text().await.unwrap_or_default();
    if !code.is_success() {
        return Err(format!(
            "The payment provider answered HTTP {}.",
            code.as_u16()
        ));
    }
    let value: Value =
        serde_json::from_str(&text).map_err(|_| "Invalid provider response.".to_string())?;
    Ok(PaymentStatus {
        state: as_text(&value, "payment_status").to_lowercase(),
        actually_paid: as_amount(&value, "actually_paid"),
        pay_amount: as_amount(&value, "pay_amount"),
    })
}

/// Buy Coin that a paid invoice is worth, or `None` when the paid amount does
/// not cover the invoice. Only the provider-reported `actually_paid` value is
/// used; nothing comes from the chat.
pub fn points_for_payment(
    price_cents: i64,
    invoiced_amount: f64,
    actually_paid: f64,
    points_per_usd: i64,
) -> Option<i64> {
    if !(MIN_PRICE_CENTS..=MAX_PRICE_CENTS).contains(&price_cents) {
        return None;
    }
    if !(1..=1_000_000).contains(&points_per_usd) {
        return None;
    }
    if !invoiced_amount.is_finite() || invoiced_amount <= 0.0 {
        return None;
    }
    if !actually_paid.is_finite() || actually_paid < invoiced_amount * AMOUNT_TOLERANCE {
        return None;
    }
    let usd = actually_paid / invoiced_amount * (price_cents as f64 / 100.0);
    if !usd.is_finite() || usd <= 0.0 {
        return None;
    }
    let requested = usd * points_per_usd as f64;
    // A sane ceiling: the invoice price, 5% up, at the current rate.
    let ceiling = (price_cents as f64 / 100.0) * points_per_usd as f64 * 1.05;
    // The small epsilon absorbs binary-float rounding (4.98 must not become 497).
    let points = (requested.min(ceiling) + 1e-6).floor() as i64;
    if points <= 0 {
        None
    } else {
        Some(points.min(1_000_000_000))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_whitelisted_and_deduplicated() {
        assert_eq!(parse_packages("5,10,10,0,1000"), vec![500, 1000, 100_000]);
        assert_eq!(parse_packages("1000.01,5000"), Vec::<i64>::new());
        assert_eq!(parse_packages("$5, abc, 25"), vec![500, 2500]);
        assert!(parse_packages("").is_empty());
        assert!(parse_packages("-5,0.001").is_empty());
    }

    #[test]
    fn payment_ids_are_restricted_to_a_safe_set() {
        assert!(valid_payment_id("5077123456"));
        assert!(valid_payment_id("abc-DEF_1"));
        assert!(!valid_payment_id(""));
        assert!(!valid_payment_id("../admin"));
        assert!(!valid_payment_id("id?x=1"));
        assert!(!valid_payment_id(&"9".repeat(65)));
    }

    #[test]
    fn full_and_rounded_payments_are_credited() {
        assert_eq!(points_for_payment(500, 10.0, 10.0, 100), Some(500));
        assert_eq!(points_for_payment(500, 10.0, 10.2, 100), Some(510));
        // 0.5% rounding slack is accepted.
        assert_eq!(points_for_payment(500, 10.0, 9.96, 100), Some(498));
    }

    #[test]
    fn short_or_broken_payments_are_not_credited() {
        assert_eq!(points_for_payment(500, 10.0, 9.0, 100), None);
        assert_eq!(points_for_payment(500, 0.0, 10.0, 100), None);
        assert_eq!(points_for_payment(500, 10.0, 0.0, 100), None);
        assert_eq!(points_for_payment(500, 10.0, 10.0, 0), None);
        assert_eq!(points_for_payment(1, 10.0, 10.0, 100), None);
        assert_eq!(points_for_payment(500, 10.0, f64::NAN, 100), None);
        assert_eq!(points_for_payment(500, 10.0, f64::INFINITY, 100), None);
    }

    #[test]
    fn overpayment_is_capped_near_the_invoice_value() {
        assert_eq!(points_for_payment(500, 10.0, 100.0, 100), Some(525));
    }

    #[test]
    fn prices_render_with_two_decimals() {
        assert_eq!(price_usd(500), "5.00");
        assert_eq!(price_usd(2505), "25.05");
    }
}
