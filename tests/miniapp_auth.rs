use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

use proprob::miniapp::validate_init_data;

type HmacSha256 = Hmac<Sha256>;

const TOKEN: &str = "123456:unit-test-token";

fn signed_init_data(user_id: i64, auth_date: u64) -> String {
    let user = format!(r#"{{"id":{user_id},"first_name":"Test"}}"#);
    let values = [("auth_date", auth_date.to_string()), ("user", user)];
    let check_string = values
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut secret = HmacSha256::new_from_slice(b"WebAppData").unwrap();
    secret.update(TOKEN.as_bytes());
    let secret_key = secret.finalize().into_bytes();
    let mut mac = HmacSha256::new_from_slice(&secret_key).unwrap();
    mac.update(check_string.as_bytes());
    let hash = hex::encode(mac.finalize().into_bytes());
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("auth_date", &auth_date.to_string())
        .append_pair("user", &values[1].1)
        .append_pair("hash", &hash)
        .finish()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

#[test]
fn accepts_valid_signed_data() {
    let (user, user_id) = validate_init_data(&signed_init_data(123, now()), TOKEN).expect("valid");
    assert_eq!(user_id, 123);
    assert_eq!(
        user.get("first_name").and_then(|v| v.as_str()),
        Some("Test")
    );
}

#[test]
fn rejects_tampered_data() {
    let tampered = signed_init_data(123, now()).replace("first_name", "last_name");
    assert!(validate_init_data(&tampered, TOKEN).is_err());
}

#[test]
fn rejects_expired_sessions() {
    let error = validate_init_data(&signed_init_data(123, 1_600_000_000), TOKEN).unwrap_err();
    assert!(error.to_lowercase().contains("expired"));
}

#[test]
fn rejects_duplicate_fields() {
    let duplicated = format!("{}&auth_date={}", signed_init_data(123, now()), now());
    assert!(validate_init_data(&duplicated, TOKEN).is_err());
}

#[test]
fn rejects_missing_signature() {
    assert!(validate_init_data("", TOKEN).is_err());
    assert!(validate_init_data("auth_date=1&user=%7B%7D", TOKEN).is_err());
}

#[test]
fn accepts_valid_signature_encoded_with_uppercase_hex() {
    let data = signed_init_data(456, now());
    let (prefix, signature) = data.rsplit_once("hash=").expect("hash field");
    let uppercase = format!("{prefix}hash={}", signature.to_uppercase());
    let (user, user_id) = validate_init_data(&uppercase, TOKEN).expect("uppercase hex is valid");
    assert_eq!(user_id, 456);
    assert_eq!(
        user.get("first_name").and_then(|value| value.as_str()),
        Some("Test")
    );
}
