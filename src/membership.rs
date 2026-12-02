//! Force-join membership checks with a short positive cache.
use std::time::{Duration, Instant};

use crate::app::SharedApp;
use crate::db::Channel;

async fn is_member(app: &SharedApp, chat_id: i64, user_id: i64) -> bool {
    match app.tg.chat_member(chat_id, user_id).await {
        Ok((status, is_member_flag)) => {
            matches!(status.as_str(), "member" | "administrator" | "creator")
                || (status == "restricted" && is_member_flag)
        }
        Err(err) => {
            // Fail open: a misconfigured channel must never lock everyone out.
            log::warn!("Cannot check membership in {chat_id} (is the bot an admin there?): {err}");
            true
        }
    }
}

pub async fn missing_channels(app: &SharedApp, user_id: i64) -> Vec<Channel> {
    {
        let cache = app.join_cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(expiry) = cache.get(&user_id) {
            if *expiry > Instant::now() {
                return Vec::new();
            }
        }
    }
    let channels = app.db.list_channels();
    let mut missing = Vec::new();
    for channel in channels {
        if !is_member(app, channel.chat_id, user_id).await {
            missing.push(channel);
        }
    }
    if missing.is_empty() {
        let mut cache = app.join_cache.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if cache.len() > 5000 {
            cache.retain(|_, expiry| *expiry > now);
        }
        cache.insert(
            user_id,
            now + Duration::from_secs(app.settings.join_cache_seconds.max(1) as u64),
        );
    }
    missing
}

pub fn forget(app: &SharedApp, user_id: i64) {
    app.join_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&user_id);
}
