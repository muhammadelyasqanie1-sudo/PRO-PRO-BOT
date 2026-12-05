//! Premium (animated) custom emoji support: unicode emoji -> custom emoji id.
use once_cell::sync::Lazy;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::RwLock;

pub const SETTING_MAP: &str = "premium_emoji_map";
pub const SETTING_ON: &str = "premium_emoji_on";

fn is_emoji_char(c: char) -> bool {
    matches!(c as u32,
        0x1F000..=0x1FAFF
        | 0x2600..=0x27BF
        | 0x2B00..=0x2BFF
        | 0x2190..=0x21FF
        | 0x2300..=0x23EF
        | 0x25A0..=0x25FF
        | 0x2900..=0x297F
        | 0x3030 | 0x303D | 0x3297 | 0x3299
        | 0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139
    )
}

fn is_regional(c: char) -> bool {
    matches!(c as u32, 0x1F1E6..=0x1F1FF)
}

fn is_skin(c: char) -> bool {
    matches!(c as u32, 0x1F3FB..=0x1F3FF)
}

fn is_keycap_base(c: char) -> bool {
    c.is_ascii_digit() || c == '#' || c == '*'
}

/// Byte ranges of emoji sequences in `text`.
pub fn emoji_spans(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let (start, c) = chars[i];
        let mut end = start + c.len_utf8();
        let mut consumed = false;
        if is_regional(c) && i + 1 < chars.len() && is_regional(chars[i + 1].1) {
            end = chars[i + 1].0 + chars[i + 1].1.len_utf8();
            i += 2;
            consumed = true;
        } else if is_keycap_base(c) {
            let mut j = i + 1;
            if j < chars.len() && chars[j].1 == '\u{FE0F}' {
                j += 1;
            }
            if j < chars.len() && chars[j].1 == '\u{20E3}' {
                end = chars[j].0 + chars[j].1.len_utf8();
                i = j + 1;
                consumed = true;
            }
        } else if is_emoji_char(c) {
            let mut j = i + 1;
            if j < chars.len() && chars[j].1 == '\u{FE0F}' {
                j += 1;
            }
            if j < chars.len() && is_skin(chars[j].1) {
                j += 1;
            }
            end = chars[j - 1].0 + chars[j - 1].1.len_utf8();
            // ZWJ sequences (e.g. ❤️‍🔥).
            while j + 1 < chars.len() && chars[j].1 == '\u{200D}' {
                let mut k = j + 1;
                if !is_emoji_char(chars[k].1) && chars[k].1 != '\u{2764}' {
                    break;
                }
                k += 1;
                if k < chars.len() && chars[k].1 == '\u{FE0F}' {
                    k += 1;
                }
                if k < chars.len() && is_skin(chars[k].1) {
                    k += 1;
                }
                end = chars[k - 1].0 + chars[k - 1].1.len_utf8();
                j = k;
            }
            i = j;
            consumed = true;
        }
        if consumed {
            spans.push((start, end));
        } else {
            i += 1;
        }
    }
    spans
}

pub fn norm(emoji: &str) -> String {
    emoji.replace('\u{FE0F}', "")
}

/// Extract (plain emoji, custom_emoji_id) from a Telegram sticker object.
/// Animated custom emoji are often sent as a sticker rather than as text.
pub fn sticker_emoji(sticker: &Value) -> Option<(String, String)> {
    let id = sticker.get("custom_emoji_id").and_then(|v| v.as_str())?;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let emoji = sticker.get("emoji").and_then(|v| v.as_str())?;
    if emoji.is_empty() {
        return None;
    }
    Some((norm(emoji), id.to_string()))
}

pub fn extract_emoji(text: &str) -> Vec<String> {
    emoji_spans(text)
        .into_iter()
        .map(|(s, e)| text[s..e].to_string())
        .collect()
}

pub fn strip_leading_emoji(text: &str) -> String {
    let mut s = text.trim().to_string();
    loop {
        let spans = emoji_spans(&s);
        match spans.first() {
            Some((start, end)) if *start == 0 => {
                s = s[*end..].trim_start().to_string();
            }
            _ => break,
        }
    }
    s
}

#[derive(Default)]
pub struct PremiumEmoji {
    pub map: HashMap<String, String>,
    pub enabled: bool,
}

impl PremiumEmoji {
    pub fn active(&self) -> bool {
        self.enabled && !self.map.is_empty()
    }

    pub fn load(&mut self, raw_map: &str, raw_on: &str) {
        self.map.clear();
        if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(raw_map) {
            for (k, v) in obj {
                if let Some(id) = v.as_str() {
                    if id.chars().all(|c| c.is_ascii_digit()) {
                        self.map.insert(norm(&k), id.to_string());
                    }
                }
            }
        }
        self.enabled = raw_on != "0";
    }

    pub fn dump(&self) -> String {
        serde_json::to_string(&self.map).unwrap_or_else(|_| "{}".into())
    }

    /// Wrap mapped emoji in `<tg-emoji>` outside tags/code/pre blocks.
    pub fn decorate_text(&self, html_text: &str) -> String {
        if !self.active() || html_text.is_empty() {
            return html_text.to_string();
        }
        let mut out = String::with_capacity(html_text.len() + 64);
        let mut depth = 0i32;
        let mut rest = html_text;
        while let Some(pos) = rest.find('<') {
            let plain = &rest[..pos];
            if depth == 0 {
                out.push_str(&self.decorate_plain(plain));
            } else {
                out.push_str(plain);
            }
            let Some(close) = rest[pos..].find('>') else {
                out.push_str(&self.decorate_plain(&rest[pos..]));
                rest = "";
                break;
            };
            let tag = &rest[pos..pos + close + 1];
            let lower = tag.to_lowercase();
            let is_open = lower.starts_with("<tg-emoji")
                || lower.starts_with("<code")
                || lower.starts_with("<pre");
            let is_close = lower.starts_with("</tg-emoji")
                || lower.starts_with("</code")
                || lower.starts_with("</pre");
            if is_open {
                depth += 1;
            } else if is_close {
                depth = (depth - 1).max(0);
            }
            out.push_str(tag);
            rest = &rest[pos + close + 1..];
        }
        if depth == 0 {
            out.push_str(&self.decorate_plain(rest));
        } else {
            out.push_str(rest);
        }
        out
    }

    fn decorate_plain(&self, text: &str) -> String {
        let spans = emoji_spans(text);
        if spans.is_empty() {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len() + 32);
        let mut last = 0;
        for (start, end) in spans {
            out.push_str(&text[last..start]);
            let emoji = &text[start..end];
            match self.map.get(&norm(emoji)) {
                Some(id) => {
                    out.push_str(&format!("<tg-emoji emoji-id=\"{id}\">{emoji}</tg-emoji>"))
                }
                None => out.push_str(emoji),
            }
            last = end;
        }
        out.push_str(&text[last..]);
        out
    }

    /// Return (custom_emoji_id, label without that emoji) for a button label.
    pub fn button_icon(&self, label: &str) -> (Option<String>, String) {
        if !self.active() {
            return (None, label.to_string());
        }
        let spans = emoji_spans(label);
        let Some((start, end)) = spans.first().copied() else {
            return (None, label.to_string());
        };
        if start != 0 {
            return (None, label.to_string());
        }
        let emoji = &label[..end];
        match self.map.get(&norm(emoji)) {
            Some(id) => (Some(id.clone()), label[end..].trim_start().to_string()),
            None => (None, label.to_string()),
        }
    }

    /// Decorate every keyboard button in an inline / reply markup object.
    pub fn decorate_markup(&self, markup: &mut Value) {
        if !self.active() {
            return;
        }
        if let Some(rows) = markup
            .get_mut("inline_keyboard")
            .and_then(|v| v.as_array_mut())
        {
            for row in rows {
                if let Some(buttons) = row.as_array_mut() {
                    for btn in buttons {
                        self.decorate_button(btn);
                    }
                }
            }
        }
        if let Some(rows) = markup.get_mut("keyboard").and_then(|v| v.as_array_mut()) {
            for row in rows {
                if let Some(buttons) = row.as_array_mut() {
                    for btn in buttons {
                        self.decorate_button(btn);
                    }
                }
            }
        }
    }

    fn decorate_button(&self, btn: &mut Value) {
        let Some(label) = btn.get("text").and_then(|v| v.as_str()) else {
            return;
        };
        let (icon, rest) = self.button_icon(label);
        if let Some(id) = icon {
            if !rest.is_empty() {
                btn["text"] = json!(rest);
                btn["icon_custom_emoji_id"] = json!(id);
            }
        }
    }
}

pub static REGISTRY: Lazy<RwLock<PremiumEmoji>> = Lazy::new(|| {
    RwLock::new(PremiumEmoji {
        map: HashMap::new(),
        enabled: true,
    })
});

pub fn reload(db: &crate::db::Db) {
    let raw_map = db.get_setting(SETTING_MAP, "{}");
    let raw_on = db.get_setting(SETTING_ON, "1");
    REGISTRY
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .load(&raw_map, &raw_on);
}

pub fn is_active() -> bool {
    REGISTRY.read().unwrap_or_else(|e| e.into_inner()).active()
}

pub fn decorate_text(text: &str) -> String {
    REGISTRY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .decorate_text(text)
}

pub fn decorate_markup(markup: &mut Value) {
    REGISTRY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .decorate_markup(markup)
}

pub fn save(db: &crate::db::Db) {
    let registry = REGISTRY.read().unwrap_or_else(|e| e.into_inner());
    db.set_setting(SETTING_MAP, &registry.dump());
    db.set_setting(SETTING_ON, if registry.enabled { "1" } else { "0" });
}
