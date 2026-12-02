use std::env;

#[derive(Clone)]
pub struct Config {
    pub database_url: String,
    pub jwt_secret: String,
    pub encryption_key: [u8; 32],
    pub github_client_id: Option<String>,
    pub github_client_secret: Option<String>,
    pub web_host: String,
    pub web_port: u16,
    pub frontend_dir: String,
    pub data_dir: String,
    pub owner_email: Option<String>,
}

impl Config {
    pub fn from_env() -> Self {
        dotenvy::dotenv().ok();
        let jwt_secret = env::var("JWT_SECRET").unwrap_or_else(|_| {
            // Derive a stable-ish secret; in production set JWT_SECRET.
            "afg-cloud-dev-jwt-secret-change-me".to_string()
        });
        let enc_raw = env::var("ENCRYPTION_KEY").unwrap_or_else(|_| jwt_secret.clone());
        let mut key = [0u8; 32];
        let bytes = enc_raw.as_bytes();
        for (i, b) in bytes.iter().enumerate().take(32) {
            key[i] = *b;
        }
        // pad
        if bytes.len() < 32 {
            for i in bytes.len()..32 {
                key[i] = (i as u8).wrapping_mul(31);
            }
        }
        Self {
            database_url: env::var("DB_PATH").unwrap_or_else(|_| "afg-cloud.db".to_string()),
            jwt_secret,
            encryption_key: key,
            github_client_id: env::var("GITHUB_CLIENT_ID").ok(),
            github_client_secret: env::var("GITHUB_CLIENT_SECRET").ok(),
            web_host: env::var("WEB_HOST").unwrap_or_else(|_| "0.0.0.0".to_string()),
            web_port: env::var("WEB_PORT")
                .or_else(|_| env::var("PORT"))
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(3000),
            frontend_dir: env::var("FRONTEND_DIR").unwrap_or_else(|_| "frontend/dist".to_string()),
            data_dir: env::var("DATA_DIR").unwrap_or_else(|_| "data".to_string()),
            owner_email: env::var("OWNER_EMAIL").ok(),
        }
    }
}
