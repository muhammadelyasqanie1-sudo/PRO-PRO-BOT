//! Auto-fill the premium emoji map from animated sticker packs.
use crate::app::SharedApp;
use crate::emoji::{self, norm, REGISTRY};

const DEFAULT_PACKS: &str = "NewsEmoji";

/// Fill the emoji map from the configured packs (default: NewsEmoji).
pub async fn autoseed(app: &SharedApp) -> usize {
    let mut added = 0usize;
    let packs: Vec<String> = app
        .db
        .get_setting("premium_emoji_packs", DEFAULT_PACKS)
        .split(',')
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect();

    let mut stickers: Vec<serde_json::Value> = Vec::new();
    if !packs.is_empty() {
        for name in &packs {
            match app.tg.get_sticker_set(name).await {
                Ok(payload) => {
                    if let Some(items) = payload.get("stickers").and_then(|v| v.as_array()) {
                        stickers.extend(items.iter().cloned());
                    }
                }
                Err(err) => log::warn!("Could not load emoji pack {name}: {err}"),
            }
        }
        if stickers.is_empty() {
            // A configured pack can be missing or private. Fall back to the
            // official animated emoji instead of silently doing nothing.
            log::warn!(
                "Emoji packs {} unreadable; using official animated emoji",
                packs.join(",")
            );
            if let Ok(items) = app.tg.get_forum_topic_icon_stickers().await {
                if let Some(array) = items.as_array() {
                    stickers.extend(array.iter().cloned());
                }
            }
        }
        let signature = packs.join(",");
        if !stickers.is_empty() && app.db.get_setting("premium_emoji_packs_synced", "") != signature
        {
            REGISTRY
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .map
                .clear();
            app.db.set_setting("premium_emoji_packs_synced", &signature);
            log::info!("Premium emoji: replaced with pack(s) {signature}");
        }
    } else {
        match app.tg.get_forum_topic_icon_stickers().await {
            Ok(items) => {
                if let Some(array) = items.as_array() {
                    stickers.extend(array.iter().cloned());
                }
            }
            Err(err) => log::warn!("Could not load official animated emoji: {err}"),
        }
    }

    {
        let mut registry = REGISTRY.write().unwrap_or_else(|e| e.into_inner());
        for sticker in &stickers {
            let id = sticker
                .get("custom_emoji_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let emoji = sticker.get("emoji").and_then(|v| v.as_str()).unwrap_or("");
            if !id.is_empty() && !emoji.is_empty() {
                let key = norm(emoji);
                if let std::collections::hash_map::Entry::Vacant(slot) = registry.map.entry(key) {
                    slot.insert(id.to_string());
                    added += 1;
                }
            }
        }
    }
    if added > 0 || !packs.is_empty() {
        emoji::save(&app.db);
    }
    added
}
