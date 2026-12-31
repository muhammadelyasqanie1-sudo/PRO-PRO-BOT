//! Keyboard builders returning raw Bot API JSON markup.
use once_cell::sync::Lazy;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::RwLock;

use crate::i18n::{lang_display, t, LANGUAGE_NAMES};

pub const CLOSE_CALLBACK: &str = "ui:close";

pub static BUTTON_CUSTOM: Lazy<RwLock<HashMap<String, Value>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));

pub fn set_button_customizations(value: &Value) {
    let mut store = BUTTON_CUSTOM.write().unwrap_or_else(|e| e.into_inner());
    store.clear();
    if let Some(obj) = value.as_object() {
        for (k, v) in obj {
            store.insert(k.clone(), v.clone());
        }
    }
}

pub fn button_styles_enabled() -> bool {
    !matches!(
        std::env::var("BUTTON_STYLES")
            .unwrap_or_else(|_| "1".into())
            .trim()
            .to_lowercase()
            .as_str(),
        "0" | "false" | "no" | "off"
    )
}

pub fn ib(text: &str, style: Option<&str>, props: &[(&str, Value)]) -> Value {
    let mut map = Map::new();
    map.insert("text".into(), json!(text));
    if let Some(style) = style {
        if button_styles_enabled() {
            map.insert("style".into(), json!(style));
        }
    }
    for (key, value) in props {
        map.insert((*key).to_string(), value.clone());
    }
    Value::Object(map)
}

pub fn kb(text: &str, style: Option<&str>) -> Value {
    let mut map = Map::new();
    map.insert("text".into(), json!(text));
    if let Some(style) = style {
        if button_styles_enabled() {
            map.insert("style".into(), json!(style));
        }
    }
    Value::Object(map)
}

pub fn inline(rows: Vec<Vec<Value>>) -> Value {
    json!({"inline_keyboard": rows})
}

pub fn reply(rows: Vec<Vec<Value>>) -> Value {
    json!({
        "keyboard": rows,
        "resize_keyboard": true,
        "is_persistent": true,
    })
}

fn custom_button(key: &str, lang: Option<&str>, fallback: &str, style: Option<&str>) -> Value {
    let store = BUTTON_CUSTOM.read().unwrap_or_else(|e| e.into_inner());
    let item = store.get(key);
    let lang_key = match crate::i18n::norm_lang(lang) {
        "dr" => "dr",
        "fa" => "fa",
        _ => "en",
    };
    let label = item
        .and_then(|v| v.get(lang_key))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| fallback.to_string());
    let mut button = ib(
        &label,
        style,
        &[("callback_data", json!(format!("bm:text:{key}")))],
    );
    if let Some(emoji_id) = item
        .and_then(|v| v.get("emoji_id"))
        .and_then(|v| v.as_str())
        .filter(|s| s.chars().all(|c| c.is_ascii_digit()) && !s.is_empty())
    {
        button["icon_custom_emoji_id"] = json!(emoji_id);
    }
    button
}

pub fn close_button(lang: Option<&str>, label: Option<&str>) -> Value {
    if let Some(button) = crate::buttons::first_inline_button("close", lang) {
        return button;
    }
    let text = format!("❌ {}", label.unwrap_or(&t(lang, "close")));
    ib(
        &text,
        Some("danger"),
        &[("callback_data", json!(CLOSE_CALLBACK))],
    )
}

pub fn menu_keyboard(lang: Option<&str>, admin: bool) -> Value {
    if let Some(markup) = crate::buttons::render_inline("main", lang, admin, false, &[]) {
        return markup;
    }
    let mut rows = vec![
        vec![custom_button(
            "menu_numbers",
            lang,
            &t(lang, "menu_numbers"),
            Some("danger"),
        )],
        vec![
            custom_button("menu_app", lang, &t(lang, "menu_app"), Some("primary")),
            custom_button(
                "menu_sessions",
                lang,
                &t(lang, "menu_sessions"),
                Some("primary"),
            ),
        ],
        vec![
            custom_button(
                "menu_language",
                lang,
                &t(lang, "menu_language"),
                Some("success"),
            ),
            custom_button(
                "menu_support",
                lang,
                &t(lang, "menu_support"),
                Some("success"),
            ),
        ],
        vec![
            custom_button(
                "menu_profile",
                lang,
                &t(lang, "menu_profile"),
                Some("primary"),
            ),
            custom_button("menu_about", lang, &t(lang, "menu_about"), Some("primary")),
        ],
    ];
    if admin {
        rows.push(vec![custom_button(
            "menu_admin",
            lang,
            &t(lang, "menu_admin"),
            Some("danger"),
        )]);
    }
    inline(rows)
}

pub fn profile_keyboard(lang: Option<&str>) -> Value {
    if let Some(markup) = crate::buttons::render_inline("profile", lang, false, false, &[]) {
        return markup;
    }
    inline(vec![
        vec![
            ib(
                &t(lang, "menu_points"),
                Some("success"),
                &[("callback_data", json!("bm:text:menu_points"))],
            ),
            ib(
                &t(lang, "menu_invite"),
                Some("success"),
                &[("callback_data", json!("bm:text:menu_invite"))],
            ),
        ],
        vec![ib(
            &t(lang, "menu_wallet_back"),
            Some("danger"),
            &[("callback_data", json!("bm:text:menu_wallet_back"))],
        )],
    ])
}

pub fn wallet_keyboard(lang: Option<&str>) -> Value {
    if let Some(markup) = crate::buttons::render_inline("wallet", lang, false, false, &[]) {
        return markup;
    }
    inline(vec![
        vec![
            ib(
                &t(lang, "menu_daily_points"),
                Some("success"),
                &[("callback_data", json!("bm:text:menu_daily_points"))],
            ),
            ib(
                &t(lang, "menu_invite"),
                Some("primary"),
                &[("callback_data", json!("bm:text:menu_invite"))],
            ),
        ],
        vec![ib(
            &t(lang, "menu_send_points"),
            Some("primary"),
            &[("callback_data", json!("bm:text:menu_send_points"))],
        )],
        vec![ib(
            &t(lang, "menu_wallet_back"),
            Some("danger"),
            &[("callback_data", json!("bm:text:menu_wallet_back"))],
        )],
    ])
}

/// Dollar packages for the crypto top-up. Each button carries only the amount
/// in cents; the price itself is checked against the server-side list again.
pub fn crypto_packages_keyboard(
    packages: &[i64],
    lang: Option<&str>,
    points_per_usd: i64,
) -> Value {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut row: Vec<Value> = Vec::new();
    for cents in packages {
        let dollars = *cents as f64 / 100.0;
        let points = (dollars * points_per_usd as f64).floor() as i64;
        row.push(ib(
            &format!("💳  ${dollars:.0}  ·  🪙 {points}"),
            Some("success"),
            &[("callback_data", json!(format!("crypto:pack:{cents}")))],
        ));
        if row.len() == 2 {
            rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows.push(vec![ib(
        &t(lang, "menu_wallet_back"),
        Some("danger"),
        &[("callback_data", json!("bm:text:menu_wallet_back"))],
    )]);
    inline(rows)
}

pub fn crypto_invoice_keyboard(lang: Option<&str>, reference: &str, address: &str) -> Value {
    inline(vec![
        vec![ib(
            &t(lang, "crypto_copy_address"),
            Some("primary"),
            &[("copy_text", json!({"text": address}))],
        )],
        vec![ib(
            &t(lang, "crypto_check_btn"),
            Some("success"),
            &[("callback_data", json!(format!("crypto:check:{reference}")))],
        )],
        vec![ib(
            &t(lang, "menu_wallet_back"),
            Some("danger"),
            &[("callback_data", json!("crypto:menu"))],
        )],
    ])
}

pub fn refer_keyboard(lang: Option<&str>, link: &str) -> Value {
    if let Some(markup) =
        crate::buttons::render_inline("refer", lang, false, false, &[("link", link.to_string())])
    {
        return markup;
    }
    inline(vec![
        vec![ib(
            &format!("📋 {}", t(lang, "copy_link")),
            Some("success"),
            &[("copy_text", json!({"text": link}))],
        )],
        vec![close_button(lang, Some(&t(lang, "close")))],
    ])
}

pub fn language_keyboard(prefix: &str) -> Value {
    if let Some(markup) = crate::buttons::render_inline("language", None, false, false, &[]) {
        return markup;
    }
    inline(vec![LANGUAGE_NAMES
        .iter()
        .map(|(code, name)| {
            ib(
                name,
                Some("primary"),
                &[("callback_data", json!(format!("{prefix}:{code}")))],
            )
        })
        .collect()])
}

pub fn join_keyboard(
    lang: Option<&str>,
    channels: &[crate::db::Channel],
    bilingual: bool,
) -> Value {
    let mut rows: Vec<Vec<Value>> = channels
        .iter()
        .filter(|c| !c.link.is_empty())
        .map(|c| {
            vec![ib(
                &format!("📢 {}", c.title),
                Some("primary"),
                &[("url", json!(c.link))],
            )]
        })
        .collect();
    if let Some(extra) = crate::buttons::inline_rows("join", lang, false, false, &[]) {
        rows.extend(extra);
        return inline(rows);
    }
    let label = if bilingual {
        LANGUAGE_NAMES
            .iter()
            .map(|(code, _)| t(Some(code), "verify"))
            .collect::<Vec<_>>()
            .join(" / ")
    } else {
        t(lang, "verify")
    };
    rows.push(vec![ib(
        &label,
        Some("success"),
        &[("callback_data", json!("verify_join"))],
    )]);
    inline(rows)
}

pub fn url_keyboard(lang: Option<&str>, url: &str) -> Value {
    if let Some(markup) =
        crate::buttons::render_inline("url_link", lang, false, false, &[("url", url.to_string())])
    {
        return markup;
    }
    inline(vec![vec![ib(
        &t(lang, "open_link"),
        Some("primary"),
        &[("url", json!(url))],
    )]])
}

fn admin_style(data: &str) -> Option<&'static str> {
    match data {
        "adm:unban" | "adm:bc_yes" => Some("success"),
        "adm:ban" | "adm:bc_no" | "adm:maint" | "adm:close" => Some("danger"),
        _ => Some("primary"),
    }
}

pub fn btn(text: &str, data: &str) -> Value {
    ib(text, admin_style(data), &[("callback_data", json!(data))])
}

pub fn admin_panel_keyboard(maintenance: bool, owner: bool, lang: Option<&str>) -> Value {
    let state = if maintenance { "ON 🔴" } else { "OFF 🟢" };
    if let Some(markup) = crate::buttons::render_inline(
        "admin_home",
        lang,
        true,
        owner,
        &[("maint", state.to_string())],
    ) {
        return markup;
    }
    let mut rows: Vec<Vec<Value>> = vec![
        vec![
            btn("📊 Statistics", "adm:stats"),
            btn("📢 Broadcast", "adm:broadcast"),
        ],
        vec![
            btn("🔍 User details", "adm:user_info"),
            btn("📢 Join channels", "adm:channels"),
        ],
        vec![btn("🚫 Ban", "adm:ban"), btn("✅ Unban", "adm:unban")],
        vec![
            btn("📱 Number stock", "adm:num_stock"),
            btn("🧩 Services", "adm:services"),
        ],
        vec![
            btn("🌐 Countries", "adm:countries"),
            btn("📥 Pending numbers", "adm:provider_pending"),
        ],
        vec![btn("📜 Audit log", "adm:audit")],
    ];
    if owner {
        rows.push(vec![
            btn("🔑 API keys", "adm:api_keys"),
            btn("🪙 Buy Coin", "adm:points"),
        ]);
        rows.push(vec![btn("✏️ Edit buttons", "adm:button_custom")]);
        rows.push(vec![
            btn("📝 OTP template", "adm:otp_template"),
            btn("🔘 OTP buttons", "adm:otp_buttons"),
        ]);
        rows.push(vec![
            btn("👤 Admins", "adm:admins"),
            btn("📝 OTP settings", "adm:otp_settings"),
        ]);
        rows.push(vec![btn("✨ Premium emoji", "adm:pe")]);
        rows.push(vec![btn("₿ Crypto", "adm:crypto")]);
    }
    rows.push(vec![btn(
        &format!(
            "🛠 Maintenance: {}",
            if maintenance { "ON 🔴" } else { "OFF 🟢" }
        ),
        "adm:maint",
    )]);
    rows.push(vec![
        btn("🔗 Support", "adm:support"),
        btn("📢 Official channel", "adm:official"),
    ]);
    rows.push(vec![btn("✕ Close", "adm:close")]);
    inline(rows)
}

pub fn back_keyboard() -> Value {
    if let Some(markup) = crate::buttons::render_inline("back", None, true, true, &[]) {
        return markup;
    }
    inline(vec![vec![btn("⬅️ Admin dashboard", "adm:home")]])
}

/// Put pause (running) or resume/discard (paused) in front of an existing
/// broadcast screen keyboard.
pub fn with_broadcast_controls(mut markup: Value, status: &str) -> Value {
    let Some(rows) = markup
        .get_mut("inline_keyboard")
        .and_then(|value| value.as_array_mut())
    else {
        return markup;
    };
    let controls = if status == "paused" {
        vec![
            btn("▶️ Resume / ادامه", "adm:bc_resume"),
            btn("🗑️ Discard / حذف", "adm:bc_discard"),
        ]
    } else {
        vec![btn("⏸ Pause / توقف", "adm:bc_pause")]
    };
    rows.insert(0, Value::Array(controls));
    markup
}

pub fn confirm_broadcast_keyboard() -> Value {
    if let Some(markup) = crate::buttons::render_inline("confirm", None, true, true, &[]) {
        return markup;
    }
    inline(vec![vec![
        btn("✅ Send / ارسال", "adm:bc_yes"),
        btn("❌ Cancel / لغو", "adm:bc_no"),
    ]])
}

pub fn number_service_keyboard(services: &[String]) -> Value {
    // Each service row is generated from the database, but an admin can give it
    // a custom label, emoji or style by adding a button to the `admin_number_add`
    // menu whose callback is `adm:num_service:<service>`.
    let mut rows: Vec<Vec<Value>> = services
        .iter()
        .map(|s| {
            let data = format!("adm:num_service:{s}");
            vec![
                crate::buttons::menu_button_with_value("admin_number_add", &data, None)
                    .unwrap_or_else(|| InlineSpec::new(s, "primary", data).build()),
            ]
        })
        .collect();
    rows.extend(crate::buttons::sub_rows(
        "admin_number_add",
        None,
        true,
        &[],
        vec![
            vec![btn("➕ Add service", "adm:service_add")],
            vec![btn("✕ Cancel", "adm:home")],
        ],
    ));
    inline(rows)
}

struct InlineSpec<'a> {
    text: &'a str,
    style: &'a str,
    data: String,
}

impl<'a> InlineSpec<'a> {
    fn new(text: &'a str, style: &'a str, data: String) -> Self {
        InlineSpec { text, style, data }
    }
    fn build(self) -> Value {
        ib(
            self.text,
            Some(self.style),
            &[("callback_data", json!(self.data))],
        )
    }
}

/// Two-column service/country grid with pagination, a Refresh button and a
/// blue Back button, styled like the Nexus number bot.
pub fn number_choice_keyboard(
    items: &[String],
    prefix: &str,
    page: usize,
    page_size: usize,
    lang: Option<&str>,
    counts: Option<&HashMap<String, i64>>,
) -> Value {
    let _ = counts;
    let start = page * page_size;
    let shown: Vec<&String> = items.iter().skip(start).take(page_size).collect();
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut index = 0;
    while index < shown.len() {
        let mut row = Vec::new();
        for offset in 0..2 {
            if index + offset >= shown.len() {
                break;
            }
            let item = shown[index + offset];
            let style: Option<&str>;
            let label = if prefix == "service" {
                let lower = item.to_lowercase();
                let icon = [
                    ("whatsapp", "💬"),
                    ("telegram", "✈️"),
                    ("facebook", "🌐"),
                    ("instagram", "📸"),
                    ("tiktok", "🎵"),
                    ("gmail", "✉️"),
                    ("google", "🔍"),
                    ("gaming", "🎮"),
                    ("other services", "🧩"),
                ]
                .iter()
                .find(|(name, _)| lower.contains(name))
                .map(|(_, emoji)| *emoji)
                .unwrap_or("📱");
                style = if lower.contains("facebook") || lower.contains("telegram") {
                    Some("danger")
                } else {
                    Some("primary")
                };
                let name: String = item.trim().chars().take(24).collect();
                let mut chars = name.chars();
                let name = match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                };
                format!("{icon} {name}")
            } else {
                style = None;
                let name: String = item.trim().chars().take(22).collect();
                format!("{} {}", crate::ui::country_flag(item), name)
            };
            let label: String = label.chars().take(60).collect();
            row.push(ib(
                &label,
                style,
                &[(
                    "callback_data",
                    json!(format!("number:{prefix}:{}", start + index + offset)),
                )],
            ));
        }
        rows.push(row);
        index += 2;
    }
    let pages = items.len().div_ceil(page_size);
    let pages = pages.max(1);
    if pages > 1 {
        let nav_menu = crate::buttons::find_menu("number_nav");
        let nav =
            |key: &str, vars: &[(&str, String)], fallback: Value| match crate::buttons::button_in(
                "number_nav",
                key,
                lang,
                vars,
            ) {
                Some(button) => Some(button),
                // The menu exists but the button is disabled: hide it.
                None if nav_menu.is_some() => None,
                None => Some(fallback),
            };
        let mut navigation = Vec::new();
        if start > 0 {
            let vars = [
                ("prefix", prefix.to_string()),
                ("prev", (page - 1).to_string()),
            ];
            let fallback = ib(
                "⬅️",
                Some("primary"),
                &[(
                    "callback_data",
                    json!(format!("number:{prefix}_page:{}", page - 1)),
                )],
            );
            if let Some(button) = nav("num_prev", &vars, fallback) {
                navigation.push(button);
            }
        }
        let vars = [
            ("prefix", prefix.to_string()),
            ("page", page.to_string()),
            ("pages", pages.to_string()),
        ];
        let fallback = ib(
            &format!("{}/{}", page + 1, pages),
            Some("primary"),
            &[(
                "callback_data",
                json!(format!("number:{prefix}_page:{page}")),
            )],
        );
        if let Some(button) = nav("num_pages", &vars, fallback) {
            navigation.push(button);
        }
        if start + page_size < items.len() {
            let vars = [
                ("prefix", prefix.to_string()),
                ("next", (page + 1).to_string()),
            ];
            let fallback = ib(
                "➡️",
                Some("primary"),
                &[(
                    "callback_data",
                    json!(format!("number:{prefix}_page:{}", page + 1)),
                )],
            );
            if let Some(button) = nav("num_next", &vars, fallback) {
                navigation.push(button);
            }
        }
        if !navigation.is_empty() {
            rows.push(navigation);
        }
    }
    let back_data = if prefix == "country" {
        "number:back:services"
    } else {
        "bm:open:main"
    };
    rows.push(vec![
        ib(
            &t(lang, "refresh_btn"),
            Some("primary"),
            &[(
                "callback_data",
                json!(format!("number:{prefix}_page:{page}")),
            )],
        ),
        ib(
            &t(lang, "back_btn"),
            Some("primary"),
            &[("callback_data", json!(back_data))],
        ),
    ]);
    inline(rows)
}

/// Language display helper re-exported for handlers.
pub fn language_name(lang: Option<&str>) -> String {
    lang_display(lang)
}
