use std::path::PathBuf;

fn env_nonempty(key: &str) -> String {
    std::env::var(key).unwrap_or_default().trim().to_string()
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub bot_token: String,
    pub telegram_api_base: String,
    pub owner_id: i64,
    pub db_path: PathBuf,
    pub log_level: String,
    pub broadcast_rate: f64,
    pub join_cache_seconds: i64,
    pub port: u16,
    pub web_host: String,
    pub mini_app_url: String,
    pub augestel_api_base: String,
    pub augestel_api_key: String,
    pub augestel_messages_path: String,
    pub otp_channel_id: String,
    pub ksi_webhook_secret: String,
    /// 32-byte hex key used to encrypt customer bot tokens at rest.
    pub bot_token_encryption_key: String,
    /// Crypto deposit provider (NOWPayments-compatible API).
    pub crypto_api_base: String,
    pub crypto_api_key: String,
    /// Asset the customer pays in, for example `usdttrc20`.
    pub crypto_pay_currency: String,
}

impl Settings {
    pub fn load() -> Result<Self, String> {
        let _ = dotenvy::dotenv();

        let bot_token = env_nonempty("BOT_TOKEN");
        if bot_token.is_empty() {
            return Err("BOT_TOKEN is not set. Add it in Railway -> Variables.".into());
        }
        let owner_id: i64 = env_nonempty("OWNER_ID").parse().unwrap_or(0);
        if owner_id <= 0 {
            return Err("OWNER_ID must be your numeric Telegram user ID.".into());
        }

        let db_path = PathBuf::from(if env_nonempty("DB_PATH").is_empty() {
            "data/bot.db".to_string()
        } else {
            env_nonempty("DB_PATH")
        });
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let broadcast_rate = env_nonempty("BROADCAST_RATE")
            .parse::<f64>()
            .unwrap_or(20.0)
            .clamp(1.0, 30.0);

        let port = env_nonempty("PORT")
            .parse::<u16>()
            .or_else(|_| env_nonempty("WEB_PORT").parse::<u16>())
            .unwrap_or(8080);

        Ok(Settings {
            bot_token,
            telegram_api_base: {
                let v = env_nonempty("TELEGRAM_API_BASE");
                if v.is_empty() {
                    "https://api.telegram.org".into()
                } else {
                    v
                }
            },
            owner_id,
            db_path,
            log_level: if env_nonempty("LOG_LEVEL").is_empty() {
                "INFO".into()
            } else {
                env_nonempty("LOG_LEVEL").to_uppercase()
            },
            broadcast_rate,
            join_cache_seconds: 120,
            port,
            web_host: if env_nonempty("WEB_HOST").is_empty() {
                "0.0.0.0".into()
            } else {
                env_nonempty("WEB_HOST")
            },
            mini_app_url: env_nonempty("MINI_APP_URL"),
            augestel_api_base: {
                let v = {
                    let current = env_nonempty("IVASMS_BASE_URL");
                    if current.is_empty() {
                        env_nonempty("AUGESTEL_API_BASE")
                    } else {
                        current
                    }
                };
                if v.is_empty() {
                    "https://www.ivasms.com/api/v1".into()
                } else {
                    v
                }
            },
            augestel_api_key: {
                let current = env_nonempty("IVASMS_API_KEY");
                if current.is_empty() {
                    env_nonempty("AUGESTEL_API_KEY")
                } else {
                    current
                }
            },
            augestel_messages_path: {
                let v = {
                    let current = env_nonempty("IVASMS_NUMBERS_PATH");
                    if current.is_empty() {
                        env_nonempty("AUGESTEL_MESSAGES_PATH")
                    } else {
                        current
                    }
                };
                if v.is_empty() {
                    "/numbers".into()
                } else {
                    v
                }
            },
            otp_channel_id: env_nonempty("OTP_CHANNEL_ID"),
            ksi_webhook_secret: env_nonempty("KSI_WEBHOOK_SECRET"),
            bot_token_encryption_key: env_nonempty("BOT_TOKEN_ENCRYPTION_KEY"),
            crypto_api_base: {
                let v = env_nonempty("CRYPTO_PAY_API_BASE");
                if v.is_empty() {
                    crate::crypto::DEFAULT_API_BASE.to_string()
                } else {
                    v
                }
            },
            crypto_api_key: env_nonempty("CRYPTO_PAY_API_KEY"),
            crypto_pay_currency: {
                let v = env_nonempty("CRYPTO_PAY_CURRENCY");
                if v.is_empty() {
                    "usdttrc20".to_string()
                } else {
                    v.to_lowercase()
                }
            },
        })
    }
}
