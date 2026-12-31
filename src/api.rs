//! Minimal async Telegram Bot API client (raw JSON, so newer button fields work).
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct TgError {
    pub status: u16,
    pub description: String,
    pub retry_after: Option<u64>,
}

impl TgError {
    pub fn is_not_modified(&self) -> bool {
        self.description.to_lowercase().contains("not modified")
    }
}

impl std::fmt::Display for TgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.description, self.status)
    }
}

fn emoji_rejected(err: &TgError) -> bool {
    let message = err.description.to_lowercase();
    ["emoji", "entit", "icon", "button", "can't parse", "premium"]
        .iter()
        .any(|word| message.contains(word))
}

#[derive(Clone)]
pub struct Tg {
    http: reqwest::Client,
    token: String,
    base: String,
    pub id: i64,
    pub username: String,
}

impl Tg {
    pub async fn new(token: String) -> Result<Self, String> {
        Self::new_with_base(token, "https://api.telegram.org".into()).await
    }

    /// Build a client against another Bot API base. The local smoke test points
    /// this at a fake API server so updates can be replayed without a token.
    pub async fn new_with_base(token: String, base: String) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(70))
            .build()
            .map_err(|e| e.to_string())?;
        let mut bot = Tg {
            http,
            token,
            base: base.trim_end_matches('/').to_string(),
            id: 0,
            username: String::new(),
        };
        let me = bot
            .call("getMe", json!({}))
            .await
            .map_err(|e| e.to_string())?;
        bot.id = me.get("id").and_then(|v| v.as_i64()).unwrap_or(0);
        bot.username = me
            .get("username")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        Ok(bot)
    }

    fn url(&self, method: &str) -> String {
        format!("{}/bot{}/{}", self.base, self.token, method)
    }

    /// Errors from the HTTP client embed the request URL, which carries the bot
    /// token. Keep it out of logs, admin messages and error reports.
    fn redact(&self, text: String) -> String {
        if self.token.is_empty() {
            return text;
        }
        text.replace(&self.token, "<bot-token>")
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, TgError> {
        let response = self
            .http
            .post(self.url(method))
            .json(&params)
            .send()
            .await
            .map_err(|e| TgError {
                status: 0,
                description: self.redact(e.to_string()),
                retry_after: None,
            })?;
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        let payload: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
        let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if !ok {
            let retry_after = payload
                .get("parameters")
                .and_then(|p| p.get("retry_after"))
                .and_then(|v| v.as_u64());
            return Err(TgError {
                status,
                description: self.redact(
                    payload
                        .get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Telegram API error")
                        .to_string(),
                ),
                retry_after,
            });
        }
        Ok(payload.get("result").cloned().unwrap_or(Value::Null))
    }

    pub async fn send_message(
        &self,
        chat_id: &Value,
        text: &str,
        markup: Option<&Value>,
    ) -> Result<i64, TgError> {
        let decorated = crate::emoji::decorate_text(text);
        let mut changed = decorated != text;
        let mut body = json!({
            "chat_id": chat_id,
            "text": decorated,
            "parse_mode": "HTML",
            "link_preview_options": {"is_disabled": true},
        });
        if let Some(markup) = markup {
            let mut decorated_markup = markup.clone();
            crate::emoji::decorate_markup(&mut decorated_markup);
            changed |= &decorated_markup != markup;
            body["reply_markup"] = decorated_markup;
        }
        let result = match self.call("sendMessage", body).await {
            Ok(result) => result,
            Err(err) if changed && emoji_rejected(&err) => {
                // The bot owner may not have Premium: resend the plain message.
                log::warn!(
                    "Premium emoji rejected ({}); falling back to plain emoji",
                    err
                );
                let mut plain = json!({
                    "chat_id": chat_id,
                    "text": text,
                    "parse_mode": "HTML",
                    "link_preview_options": {"is_disabled": true},
                });
                if let Some(markup) = markup {
                    plain["reply_markup"] = markup.clone();
                }
                self.call("sendMessage", plain).await?
            }
            Err(err) => return Err(err),
        };
        Ok(result
            .get("message_id")
            .and_then(|v| v.as_i64())
            .unwrap_or(0))
    }

    pub async fn edit_text(
        &self,
        chat_id: &Value,
        message_id: i64,
        text: &str,
        markup: Option<&Value>,
    ) -> Result<(), TgError> {
        let decorated = crate::emoji::decorate_text(text);
        let mut changed = decorated != text;
        let mut body = json!({
            "chat_id": chat_id,
            "message_id": message_id,
            "text": decorated,
            "parse_mode": "HTML",
            "link_preview_options": {"is_disabled": true},
        });
        if let Some(markup) = markup {
            let mut decorated_markup = markup.clone();
            crate::emoji::decorate_markup(&mut decorated_markup);
            changed |= &decorated_markup != markup;
            body["reply_markup"] = decorated_markup;
        }
        match self.call("editMessageText", body).await {
            Ok(_) => Ok(()),
            Err(err) if changed && emoji_rejected(&err) => {
                log::warn!(
                    "Premium emoji rejected ({}); falling back to plain emoji",
                    err
                );
                let mut plain = json!({
                    "chat_id": chat_id,
                    "message_id": message_id,
                    "text": text,
                    "parse_mode": "HTML",
                    "link_preview_options": {"is_disabled": true},
                });
                if let Some(markup) = markup {
                    plain["reply_markup"] = markup.clone();
                }
                self.call("editMessageText", plain).await.map(|_| ())
            }
            Err(err) => Err(err),
        }
    }

    pub async fn delete_message(&self, chat_id: &Value, message_id: i64) -> Result<(), TgError> {
        self.call(
            "deleteMessage",
            json!({"chat_id": chat_id, "message_id": message_id}),
        )
        .await
        .map(|_| ())
    }

    pub async fn answer_callback(
        &self,
        callback_id: &str,
        text: Option<&str>,
        alert: bool,
    ) -> Result<(), TgError> {
        let mut body = json!({"callback_query_id": callback_id});
        if let Some(text) = text {
            body["text"] = json!(text);
            body["show_alert"] = json!(alert);
        }
        self.call("answerCallbackQuery", body).await.map(|_| ())
    }

    pub async fn copy_message(
        &self,
        to: &Value,
        from: &Value,
        message_id: i64,
    ) -> Result<(), TgError> {
        self.call(
            "copyMessage",
            json!({"chat_id": to, "from_chat_id": from, "message_id": message_id}),
        )
        .await
        .map(|_| ())
    }

    pub async fn get_chat(&self, target: &str) -> Result<Value, TgError> {
        let chat_id: Value = match target.parse::<i64>() {
            Ok(n) => json!(n),
            Err(_) => json!(target),
        };
        self.call("getChat", json!({"chat_id": chat_id})).await
    }

    pub async fn chat_member(&self, chat_id: i64, user_id: i64) -> Result<(String, bool), TgError> {
        let result = self
            .call(
                "getChatMember",
                json!({"chat_id": chat_id, "user_id": user_id}),
            )
            .await?;
        Ok((
            result
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            result
                .get("is_member")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        ))
    }

    pub async fn get_file_path(&self, file_id: &str) -> Result<String, TgError> {
        let result = self.call("getFile", json!({"file_id": file_id})).await?;
        Ok(result
            .get("file_path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string())
    }

    pub async fn download_file(&self, file_path: &str) -> Result<Vec<u8>, String> {
        let url = format!("{}/file/bot{}/{}", self.base, self.token, file_path);
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| self.redact(e.to_string()))?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()));
        }
        response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| self.redact(e.to_string()))
    }

    pub async fn get_sticker_set(&self, name: &str) -> Result<Value, TgError> {
        self.call("getStickerSet", json!({"name": name})).await
    }

    pub async fn get_forum_topic_icon_stickers(&self) -> Result<Value, TgError> {
        self.call("getForumTopicIconStickers", json!({})).await
    }

    pub async fn set_my_commands(&self) -> Result<(), TgError> {
        self.call(
            "setMyCommands",
            json!({
                "commands": [
                    {"command": "start", "description": "Start / menu"},
                    {"command": "app", "description": "Open Mini App"},
                    {"command": "help", "description": "Help"},
                    {"command": "admin", "description": "Admin panel"},
                    {"command": "cancel", "description": "Cancel current action"}
                ]
            }),
        )
        .await
        .map(|_| ())
    }

    /// Client for unit tests: no network call, only a placeholder base URL.
    #[cfg(test)]
    pub(crate) fn test_bot(token: &str) -> Tg {
        Tg {
            http: reqwest::Client::new(),
            token: token.into(),
            base: "http://127.0.0.1:1".into(),
            id: 1,
            username: "test_bot".into(),
        }
    }

    pub async fn get_updates(&self, offset: i64) -> Result<Vec<Value>, TgError> {
        let result = self
            .call(
                "getUpdates",
                json!({
                    "offset": offset,
                    "timeout": 30,
                    "allowed_updates": ["message", "callback_query"]
                }),
            )
            .await?;
        Ok(result.as_array().cloned().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(token: &str) -> Tg {
        Tg {
            http: reqwest::Client::new(),
            token: token.into(),
            base: "https://api.telegram.org".into(),
            id: 0,
            username: String::new(),
        }
    }

    #[test]
    fn client_errors_never_carry_the_bot_token() {
        let tg = bot("123456:SECRET-TOKEN");
        let raw =
            "error sending request for url (https://api.telegram.org/bot123456:SECRET-TOKEN/getMe)";
        let safe = tg.redact(raw.to_string());
        assert!(!safe.contains("SECRET-TOKEN"), "token leaked: {safe}");
        assert!(safe.contains("<bot-token>"), "no redaction marker: {safe}");
        assert_eq!(tg.redact("nothing to hide".into()), "nothing to hide");
        assert_eq!(bot("").redact("plain".into()), "plain");
    }
}
