//! Persisted, admin-editable button layout for the bot's keyboards.
//!
//! Every keyboard is described by a menu made of buttons. Built-in menus are
//! seeded from the historical layout and kept in the `settings` table, so an
//! admin can rename, restyle, reorder, disable, move or delete any button and
//! the change survives a restart. New menus (and submenus) can be created and
//! linked with a `menu:<id>` action.
use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::sync::RwLock;

use crate::db::Db;
use crate::i18n::norm_lang;

pub const SETTING_KEY: &str = "button_layout_v1";
pub const BACK_EN: &str = "⬅️ Back";
pub const BACK_DR: &str = "⬅️ بازگشت";
pub const BACK_FA: &str = "⬅️ بازگشت";

fn default_action() -> String {
    "callback".into()
}

fn default_true() -> bool {
    true
}

fn default_kind() -> String {
    "inline".into()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Button {
    pub key: String,
    #[serde(default)]
    pub en: String,
    #[serde(default)]
    pub dr: String,
    #[serde(default)]
    pub fa: String,
    #[serde(default)]
    pub emoji: String,
    #[serde(default)]
    pub emoji_id: String,
    #[serde(default)]
    pub style: String,
    #[serde(default = "default_action")]
    pub action: String,
    #[serde(default)]
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub admin_only: bool,
    #[serde(default)]
    pub owner_only: bool,
    /// Marks the end of a keyboard row.
    #[serde(default = "default_true")]
    pub full: bool,
    #[serde(default)]
    pub custom: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Menu {
    pub id: String,
    #[serde(default)]
    pub en: String,
    #[serde(default)]
    pub dr: String,
    #[serde(default)]
    pub fa: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    #[serde(default)]
    pub parent: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub buttons: Vec<Button>,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Layout {
    #[serde(default)]
    pub menus: Vec<Menu>,
}

pub static LAYOUT: Lazy<RwLock<Layout>> = Lazy::new(|| RwLock::new(Layout::default()));

fn b(key: &str, en: &str, dr: &str, style: &str, action: &str, value: &str) -> Button {
    Button {
        key: key.into(),
        en: en.into(),
        dr: dr.into(),
        fa: dr.into(),
        emoji: String::new(),
        emoji_id: String::new(),
        style: style.into(),
        action: action.into(),
        value: value.into(),
        enabled: true,
        admin_only: false,
        owner_only: false,
        full: true,
        custom: false,
    }
}

fn pair(mut first: Button, second: Button) -> Vec<Button> {
    first.full = false;
    vec![first, second]
}

fn menu(id: &str, en: &str, dr: &str, kind: &str, buttons: Vec<Button>) -> Menu {
    Menu {
        id: id.into(),
        en: en.into(),
        dr: dr.into(),
        fa: dr.into(),
        kind: kind.into(),
        parent: String::new(),
        builtin: true,
        buttons,
    }
}

fn main_buttons(admin: bool) -> Vec<Button> {
    let mut buttons = Vec::new();
    // Red primary action first, then blue utility row, green language/help
    // row and the remaining blue shortcuts (Nexus-style layout).
    buttons.push(b(
        "menu_numbers",
        "⚡ GET NUMBER",
        "⚡ دریافت شماره",
        "danger",
        "text",
        "menu_numbers",
    ));
    buttons.extend(pair(
        b(
            "menu_app",
            "📱 Mini App",
            "📱 مینی‌اپ",
            "primary",
            "text",
            "menu_app",
        ),
        b(
            "menu_sessions",
            "📋 My Numbers",
            "📋 شماره‌های من",
            "primary",
            "text",
            "menu_sessions",
        ),
    ));
    buttons.extend(pair(
        b(
            "menu_language",
            "🌐 LANGUAGE",
            "🌐 زبان",
            "success",
            "text",
            "menu_language",
        ),
        b(
            "menu_support",
            "❓ HELP",
            "❓ راهنما",
            "success",
            "text",
            "menu_support",
        ),
    ));
    buttons.extend(pair(
        b(
            "menu_profile",
            "👤 Profile",
            "👤 پروفایل",
            "primary",
            "text",
            "menu_profile",
        ),
        b(
            "menu_about",
            "📢 Channel",
            "📢 کانال",
            "primary",
            "text",
            "menu_about",
        ),
    ));
    if admin {
        let mut admin_btn = b(
            "menu_admin",
            "🛠 Admin Panel",
            "🛠 پنل مدیریت",
            "danger",
            "text",
            "menu_admin",
        );
        admin_btn.admin_only = true;
        buttons.push(admin_btn);
    }
    buttons
}

fn profile_buttons() -> Vec<Button> {
    let mut buttons = Vec::new();
    buttons.extend(pair(
        b(
            "menu_points",
            "🪙 Buy Coin",
            "🪙 بای‌کوین",
            "success",
            "text",
            "menu_points",
        ),
        b(
            "menu_invite",
            "🎁 Invite Friends",
            "🎁 دعوت دوستان",
            "success",
            "text",
            "menu_invite",
        ),
    ));
    buttons.extend(pair(
        b(
            "menu_daily_points",
            "📅 Daily Reward",
            "📅 پاداش روزانه",
            "primary",
            "text",
            "menu_daily_points",
        ),
        b(
            "menu_traffic",
            "📊 Stock Overview",
            "📊 ترافیک",
            "primary",
            "text",
            "menu_traffic",
        ),
    ));
    buttons.push(b(
        "menu_wallet_back",
        "⌂ Main Menu",
        "🏠 منوی اصلی",
        "danger",
        "text",
        "menu_wallet_back",
    ));
    buttons
}

fn default_layout() -> Layout {
    let main_buttons = main_buttons(true);

    let mut wallet_buttons = Vec::new();
    wallet_buttons.extend(pair(
        b(
            "menu_daily_points",
            "📅 Daily Reward",
            "📅 پاداش روزانه",
            "success",
            "text",
            "menu_daily_points",
        ),
        b(
            "menu_invite",
            "🎁 Refer",
            "🎁 دعوت دوستان",
            "primary",
            "text",
            "menu_invite",
        ),
    ));
    wallet_buttons.push(b(
        "menu_send_points",
        "🔁 Transfer",
        "🔁 انتقال",
        "primary",
        "text",
        "menu_send_points",
    ));
    wallet_buttons.push(b(
        "menu_crypto",
        "💳 Add Balance",
        "💳 شارژ کیف پول",
        "success",
        "text",
        "menu_crypto",
    ));
    wallet_buttons.push(b(
        "menu_wallet_back",
        "⌂ Main Menu",
        "🏠 منوی اصلی",
        "danger",
        "text",
        "menu_wallet_back",
    ));

    let mut admin_rows: Vec<Button> = Vec::new();
    admin_rows.push(b(
        "adm_stats",
        "📊 Stats",
        "📊 آمار",
        "primary",
        "callback",
        "adm:stats",
    ));
    admin_rows.last_mut().unwrap().full = false;
    admin_rows.push(b(
        "adm_broadcast",
        "📢 Broadcast",
        "📢 پیام همگانی",
        "primary",
        "callback",
        "adm:broadcast",
    ));
    admin_rows.extend(pair(
        b(
            "adm_user_info",
            "🔍 User info",
            "🔍 معلومات کاربر",
            "primary",
            "callback",
            "adm:user_info",
        ),
        b(
            "adm_channels",
            "📢 Force join",
            "📢 عضویت اجباری",
            "primary",
            "callback",
            "adm:channels",
        ),
    ));
    admin_rows.extend(pair(
        b(
            "adm_ban",
            "🚫 Ban",
            "🚫 مسدودسازی",
            "danger",
            "callback",
            "adm:ban",
        ),
        b(
            "adm_unban",
            "✅ Unban",
            "✅ رفع مسدودی",
            "success",
            "callback",
            "adm:unban",
        ),
    ));
    admin_rows.extend(pair(
        b(
            "adm_num_stock",
            "📱 Numbers",
            "📱 شماره‌ها",
            "primary",
            "callback",
            "adm:num_stock",
        ),
        b(
            "adm_services",
            "🧩 Services",
            "🧩 سرویس‌ها",
            "primary",
            "callback",
            "adm:services",
        ),
    ));
    admin_rows.extend(pair(
        b(
            "adm_countries",
            "🌐 Countries",
            "🌐 کشورها",
            "primary",
            "callback",
            "adm:countries",
        ),
        b(
            "adm_provider_pending",
            "📥 Provider review",
            "📥 بررسی شماره‌ها",
            "primary",
            "callback",
            "adm:provider_pending",
        ),
    ));
    admin_rows.push(b(
        "adm_buttons",
        "🔘 Bot buttons",
        "🔘 دکمه‌های ربات",
        "success",
        "callback",
        "adm:buttons",
    ));
    admin_rows.push(b(
        "adm_audit",
        "📜 Audit log",
        "📜 گزارش فعالیت",
        "primary",
        "callback",
        "adm:audit",
    ));
    let mut owner_rows: Vec<Button> = Vec::new();
    owner_rows.extend(pair(
        b(
            "adm_api_keys",
            "🔑 API keys",
            "🔑 کلیدهای API",
            "primary",
            "callback",
            "adm:api_keys",
        ),
        b(
            "adm_points",
            "🪙 Buy Coin",
            "🪙 بای‌کوین",
            "primary",
            "callback",
            "adm:points",
        ),
    ));
    owner_rows.push(b(
        "adm_button_custom",
        "✏️ Button text & emoji",
        "✏️ ویرایش دکمه‌ها",
        "primary",
        "callback",
        "adm:button_custom",
    ));
    owner_rows.extend(pair(
        b(
            "adm_otp_template",
            "📝 OTP template",
            "📝 قالب کد تأیید",
            "primary",
            "callback",
            "adm:otp_template",
        ),
        b(
            "adm_otp_buttons",
            "🔘 OTP buttons",
            "🔘 دکمه‌های کد",
            "primary",
            "callback",
            "adm:otp_buttons",
        ),
    ));
    owner_rows.extend(pair(
        b(
            "adm_admins",
            "👤 Admins",
            "👤 مدیران",
            "primary",
            "callback",
            "adm:admins",
        ),
        b(
            "adm_otp_settings",
            "📝 OTP settings",
            "📝 تنظیمات کد",
            "primary",
            "callback",
            "adm:otp_settings",
        ),
    ));
    owner_rows.push(b(
        "adm_pe",
        "✨ Premium Emoji",
        "✨ ایموجی ویژه",
        "primary",
        "callback",
        "adm:pe",
    ));
    owner_rows.push(b(
        "adm_crypto",
        "₿ Crypto",
        "₿ کریپتو",
        "primary",
        "callback",
        "adm:crypto",
    ));
    for button in owner_rows.iter_mut() {
        button.owner_only = true;
    }
    admin_rows.extend(owner_rows);
    let mut maint = b(
        "adm_maint",
        "🛠 Maintenance: {maint}",
        "🛠 حالت تعمیر: {maint}",
        "danger",
        "callback",
        "adm:maint",
    );
    maint.full = true;
    admin_rows.push(maint);
    admin_rows.extend(pair(
        b(
            "adm_support",
            "🔗 Support",
            "🔗 پشتیبانی",
            "primary",
            "callback",
            "adm:support",
        ),
        b(
            "adm_official",
            "📢 Official channel",
            "📢 کانال رسمی",
            "primary",
            "callback",
            "adm:official",
        ),
    ));
    admin_rows.push(b(
        "adm_close",
        "✕ Close",
        "✕ بستن",
        "danger",
        "callback",
        "adm:close",
    ));

    let mut language_buttons = vec![
        b(
            "lang_en",
            "🇺🇸 English",
            "🇺🇸 English",
            "primary",
            "callback",
            "setlang:en",
        ),
        b(
            "lang_dr",
            "🇦🇫 دری",
            "🇦🇫 دری",
            "primary",
            "callback",
            "setlang:dr",
        ),
        b(
            "lang_fa",
            "🇮🇷 فارسی",
            "🇮🇷 فارسی",
            "primary",
            "callback",
            "setlang:fa",
        ),
    ];
    language_buttons[0].full = false;
    language_buttons[2].full = false;

    let mut refer_buttons = vec![b(
        "refer_copy",
        "📋 Copy Link",
        "📋 کاپی لینک",
        "success",
        "copy",
        "{link}",
    )];
    refer_buttons.push(b(
        "refer_close",
        "⌂ Main Menu",
        "🏠 منوی اصلی",
        "primary",
        "callback",
        "bm:open:main",
    ));

    let sub_menus = vec![
        menu(
            "admin_stats",
            "Admin · Statistics",
            "مدیریت · آمار",
            "inline",
            vec![b(
                "adm_stats_back",
                "⬅️ Admin panel / پنل مدیریت",
                "⬅️ Admin panel / پنل مدیریت",
                "primary",
                "callback",
                "adm:home",
            )],
        ),
        menu(
            "admin_broadcast",
            "Admin · Broadcast",
            "مدیریت · ارسال همگانی",
            "inline",
            vec![b(
                "adm_broadcast_back",
                "⬅️ Admin panel / پنل مدیریت",
                "⬅️ Admin panel / پنل مدیریت",
                "primary",
                "callback",
                "adm:home",
            )],
        ),
        menu(
            "admin_channels",
            "Admin · Force join",
            "مدیریت · عضویت اجباری",
            "inline",
            vec![
                b(
                    "adm_ch_add",
                    "➕ Add channel",
                    "➕ Add channel",
                    "primary",
                    "callback",
                    "adm:ch_add",
                ),
                b(
                    "adm_channels_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_admins",
            "Admin · Admins",
            "مدیریت · مدیران",
            "inline",
            vec![
                b(
                    "adm_ad_add",
                    "➕ Add admin",
                    "➕ Add admin",
                    "primary",
                    "callback",
                    "adm:ad_add",
                ),
                b(
                    "adm_admins_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_services",
            "Admin · Services",
            "مدیریت · سرویس‌ها",
            "inline",
            vec![
                b(
                    "adm_service_add",
                    "➕ Add service",
                    "➕ Add service",
                    "primary",
                    "callback",
                    "adm:service_add",
                ),
                b(
                    "adm_services_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_countries",
            "Admin · Countries",
            "مدیریت · کشورها",
            "inline",
            vec![
                b(
                    "adm_country_add",
                    "➕ Add country / افزودن کشور",
                    "➕ Add country / افزودن کشور",
                    "primary",
                    "callback",
                    "adm:country_add",
                ),
                b(
                    "adm_countries_back",
                    "⬅️ Admin panel / پنل مدیریت",
                    "⬅️ Admin panel / پنل مدیریت",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_provider",
            "Admin · Provider sync",
            "مدیریت · همگام‌سازی تأمین‌کننده",
            "inline",
            pair(
                b(
                    "adm_provider_review",
                    "📥 Review pending",
                    "📥 Review pending",
                    "primary",
                    "callback",
                    "adm:provider_pending",
                ),
                b(
                    "adm_provider_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_provider_pending",
            "Admin · Provider pending list",
            "مدیریت · فهرست انتظار تأمین‌کننده",
            "inline",
            pair(
                b(
                    "adm_provider_sync",
                    "🔄 Provider sync",
                    "🔄 Provider sync",
                    "primary",
                    "callback",
                    "adm:provider_sync",
                ),
                b(
                    "adm_provider_pending_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_provider_result",
            "Admin · Provider result",
            "مدیریت · نتیجهٔ تأمین‌کننده",
            "inline",
            pair(
                b(
                    "adm_provider_more",
                    "📥 Review more",
                    "📥 Review more",
                    "primary",
                    "callback",
                    "adm:provider_pending",
                ),
                b(
                    "adm_provider_result_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_provider_review",
            "Admin · Provider review",
            "مدیریت · بررسی تأمین‌کننده",
            "inline",
            vec![
                b(
                    "adm_provider_reject",
                    "❌ Reject number",
                    "❌ Reject number",
                    "danger",
                    "callback",
                    "adm:provider_reject:{id}",
                ),
                b(
                    "adm_provider_review_back",
                    "⬅️ Pending list",
                    "⬅️ Pending list",
                    "primary",
                    "callback",
                    "adm:provider_pending",
                ),
            ],
        ),
        menu(
            "admin_numbers",
            "Admin · Numbers",
            "مدیریت · شماره‌ها",
            "inline",
            pair(
                b(
                    "adm_num_add",
                    "➕ Add number",
                    "➕ Add number",
                    "primary",
                    "callback",
                    "adm:num_add",
                ),
                b(
                    "adm_numbers_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_number_add",
            "Admin · Add number",
            "مدیریت · افزودن شماره",
            "inline",
            pair(
                b(
                    "adm_number_add_service",
                    "➕ Add service",
                    "➕ Add service",
                    "primary",
                    "callback",
                    "adm:service_add",
                ),
                b(
                    "adm_number_add_cancel",
                    "✕ Cancel",
                    "✕ Cancel",
                    "danger",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_number_country",
            "Admin · Number country",
            "مدیریت · کشور شماره",
            "inline",
            pair(
                b(
                    "adm_number_country_add",
                    "➕ Add country / افزودن کشور",
                    "➕ Add country / افزودن کشور",
                    "primary",
                    "callback",
                    "adm:country_add",
                ),
                b(
                    "adm_number_country_back",
                    "⬅️ Admin panel / پنل مدیریت",
                    "⬅️ Admin panel / پنل مدیریت",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_otp_settings",
            "Admin · OTP settings",
            "مدیریت · تنظیمات OTP",
            "inline",
            vec![
                b(
                    "adm_otp_edit",
                    "📝 Edit OTP message",
                    "📝 Edit OTP message",
                    "primary",
                    "callback",
                    "adm:otp_template",
                ),
                b(
                    "adm_otp_copy_label",
                    "📋 Copy button label",
                    "📋 Copy button label",
                    "primary",
                    "callback",
                    "adm:otp_copy_label",
                ),
                b(
                    "adm_otp_bot_label",
                    "🤖 Bot button label",
                    "🤖 Bot button label",
                    "primary",
                    "callback",
                    "adm:otp_bot_label",
                ),
                b(
                    "adm_otp_bot_link",
                    "🔗 Bot button link",
                    "🔗 Bot button link",
                    "primary",
                    "callback",
                    "adm:otp_bot_link",
                ),
                b(
                    "adm_otp_settings_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_api_keys",
            "Admin · API keys",
            "مدیریت · کلیدهای API",
            "inline",
            pair(
                b(
                    "adm_api_add",
                    "➕ Add API key",
                    "➕ Add API key",
                    "primary",
                    "callback",
                    "adm:api_add",
                ),
                b(
                    "adm_api_keys_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ),
        ),
        menu(
            "admin_points",
            "Admin · Buy Coin",
            "مدیریت · بای‌کوین",
            "inline",
            vec![
                b(
                    "adm_points_add",
                    "➕ Add Buy Coin",
                    "➕ Add Buy Coin",
                    "primary",
                    "callback",
                    "adm:points_add",
                ),
                b(
                    "adm_points_sub",
                    "➖ Remove Buy Coin",
                    "➖ Remove Buy Coin",
                    "primary",
                    "callback",
                    "adm:points_sub",
                ),
                b(
                    "adm_points_back",
                    "⬅️ Admin panel",
                    "⬅️ Admin panel",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_emoji",
            "Admin · Premium Emoji",
            "مدیریت · ایموجی زنده",
            "inline",
            vec![
                b(
                    "adm_pe_auto",
                    "⚙️ Auto-fill official animated emoji",
                    "⚙️ Auto-fill official animated emoji",
                    "primary",
                    "callback",
                    "adm:pe_auto",
                ),
                b(
                    "adm_pe_add",
                    "➕ Add animated emoji",
                    "➕ Add animated emoji",
                    "primary",
                    "callback",
                    "adm:pe_add",
                ),
                b(
                    "adm_pe_pack",
                    "📦 Add from pack",
                    "📦 Add from pack",
                    "primary",
                    "callback",
                    "adm:pe_pack",
                ),
                b(
                    "adm_pe_preview",
                    "👁️ Preview",
                    "👁️ Preview",
                    "primary",
                    "callback",
                    "adm:pe_preview",
                ),
                b(
                    "adm_pe_list",
                    "📋 List",
                    "📋 List",
                    "primary",
                    "callback",
                    "adm:pe_list",
                ),
                b(
                    "adm_pe_toggle",
                    "Premium emoji: {state}",
                    "Premium emoji: {state}",
                    "success",
                    "callback",
                    "adm:pe_toggle",
                ),
                b(
                    "adm_pe_reset",
                    "🗑️ Reset all",
                    "🗑️ Reset all",
                    "primary",
                    "callback",
                    "adm:pe_reset",
                ),
                b(
                    "adm_pe_back",
                    "⬅️ Admin panel / پنل مدیریت",
                    "⬅️ Admin panel / پنل مدیریت",
                    "primary",
                    "callback",
                    "adm:home",
                ),
            ],
        ),
        menu(
            "admin_emoji_back",
            "Admin · Emoji back",
            "مدیریت · بازگشت ایموجی",
            "inline",
            vec![b(
                "adm_pe_back_short",
                "⬅️ Premium Emoji",
                "⬅️ Premium Emoji",
                "primary",
                "callback",
                "adm:pe",
            )],
        ),
        menu(
            "admin_emoji_reset",
            "Admin · Emoji reset confirm",
            "مدیریت · تأیید حذف ایموجی",
            "inline",
            pair(
                b(
                    "adm_pe_reset_yes",
                    "✅ Yes, reset",
                    "✅ Yes, reset",
                    "success",
                    "callback",
                    "adm:pe_reset_yes",
                ),
                b(
                    "adm_pe_reset_no",
                    "❌ Cancel",
                    "❌ Cancel",
                    "danger",
                    "callback",
                    "adm:pe",
                ),
            ),
        ),
    ];

    let mut layout = Layout {
        menus: vec![
            menu("main", "Main menu", "منوی اصلی", "inline", main_buttons),
            menu("wallet", "Wallet", "کیف پول", "inline", wallet_buttons),
            menu("profile", "Profile", "پروفایل", "inline", profile_buttons()),
            menu(
                "admin_home",
                "Admin panel",
                "پنل مدیریت",
                "inline",
                admin_rows,
            ),
            menu("language", "Language", "زبان", "inline", language_buttons),
            menu(
                "join",
                "Force join",
                "عضویت اجباری",
                "inline",
                vec![b(
                    "join_verify",
                    "✅ Verify",
                    "✅ تأیید",
                    "success",
                    "callback",
                    "verify_join",
                )],
            ),
            menu("refer", "Refer", "دعوت", "inline", refer_buttons),
            menu(
                "close",
                "Close button",
                "دکمهٔ بستن",
                "inline",
                vec![b(
                    "close",
                    "✕ Close",
                    "❌ بستن",
                    "danger",
                    "callback",
                    "ui:close",
                )],
            ),
            menu(
                "back",
                "Back button",
                "دکمهٔ بازگشت",
                "inline",
                vec![b(
                    "back",
                    "⬅️ Admin panel / پنل مدیریت",
                    "⬅️ Admin panel / پنل مدیریت",
                    "primary",
                    "callback",
                    "adm:home",
                )],
            ),
            menu(
                "confirm",
                "Broadcast confirm",
                "تأیید ارسال همگانی",
                "inline",
                vec![
                    b(
                        "bc_yes",
                        "✅ Send / ارسال",
                        "✅ Send / ارسال",
                        "success",
                        "callback",
                        "adm:bc_yes",
                    ),
                    b(
                        "bc_no",
                        "❌ Cancel / لغو",
                        "❌ Cancel / لغو",
                        "danger",
                        "callback",
                        "adm:bc_no",
                    ),
                ],
            ),
            menu(
                "copy_number",
                "Copy number",
                "کاپی شماره",
                "inline",
                vec![b(
                    "copy_number",
                    "{flag} 📋 {number}",
                    "{flag} 📋 {number}",
                    "primary",
                    "copy",
                    "{number}",
                )],
            ),
            menu(
                "copy_code",
                "Copy code",
                "کاپی کد",
                "inline",
                vec![b(
                    "copy_code",
                    "🔐 {code}",
                    "🔐 {code}",
                    "success",
                    "copy",
                    "{code}",
                )],
            ),
            menu(
                "number_change",
                "Change number",
                "تغییر شماره",
                "inline",
                vec![b(
                    "num_change",
                    "♻ Change",
                    "♻ تغییر شماره",
                    "primary",
                    "callback",
                    "number:get:0",
                )],
            ),
            menu(
                "number_back",
                "Number back buttons",
                "دکمه‌های بازگشت شماره",
                "inline",
                pair(
                    b(
                        "num_back_countries",
                        "⬅️ Back to countries",
                        "⬅️ بازگشت به کشورها",
                        "primary",
                        "callback",
                        "number:back:countries",
                    ),
                    b(
                        "num_back_services",
                        "⬅️ Back to services",
                        "⬅️ بازگشت به سرویس‌ها",
                        "primary",
                        "callback",
                        "number:back:services",
                    ),
                ),
            ),
            menu(
                "otp_links",
                "OTP links",
                "لینک‌های OTP",
                "inline",
                vec![
                    b(
                        "otp_channel_link_btn",
                        "📢 OTP Channel",
                        "📢 کانال OTP",
                        "primary",
                        "url",
                        "{otp_link}",
                    ),
                    b(
                        "num_bot_link_btn",
                        "🤖 PRO PRO BOT",
                        "🤖 NUM BOT",
                        "primary",
                        "url",
                        "{bot_link}",
                    ),
                ],
            ),
            menu(
                "url_link",
                "Open link",
                "باز کردن لینک",
                "inline",
                vec![b(
                    "open_link",
                    "🔗 Open Link",
                    "🔗 باز کردن لینک",
                    "primary",
                    "url",
                    "{url}",
                )],
            ),
            menu(
                "mini_app",
                "Mini App",
                "مینی‌اپ",
                "inline",
                vec![b(
                    "open_mini_app",
                    "📱 Open Mini App",
                    "📱 Open Mini App",
                    "success",
                    "webapp",
                    "{url}",
                )],
            ),
            menu(
                "number_nav",
                "Number list navigation",
                "ناوبری فهرست شماره‌ها",
                "inline",
                vec![
                    b(
                        "num_prev",
                        "⬅️ Previous",
                        "⬅️ قبلی",
                        "primary",
                        "callback",
                        "number:{prefix}_page:{prev}",
                    ),
                    b(
                        "num_pages",
                        "{page}/{pages}",
                        "{page}/{pages}",
                        "primary",
                        "callback",
                        "number:{prefix}_page:{page}",
                    ),
                    b(
                        "num_next",
                        "Next ➡️",
                        "بعدی ➡️",
                        "primary",
                        "callback",
                        "number:{prefix}_page:{next}",
                    ),
                ],
            ),
        ],
    };
    layout.menus.extend(sub_menus);
    seed_old_customizations(&mut layout);
    layout
}

/// The previous owner-only editor stored labels in `button_customizations`.
/// Carry them into the new layout so nothing is lost on upgrade.
fn seed_old_customizations(layout: &mut Layout) {
    let store = crate::keyboards::BUTTON_CUSTOM
        .read()
        .unwrap_or_else(|e| e.into_inner());
    if store.is_empty() {
        return;
    }
    for menu in layout.menus.iter_mut() {
        for button in menu.buttons.iter_mut() {
            let Some(item) = store.get(&button.key) else {
                continue;
            };
            if let Some(en) = item
                .get("en")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                button.en = en.to_string();
            }
            if let Some(dr) = item
                .get("dr")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                button.dr = dr.to_string();
            }
            if let Some(id) = item
                .get("emoji_id")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            {
                button.emoji_id = id.to_string();
            }
        }
    }
}

/// Built-in buttons whose label is owned by the central translation table.
fn button_i18n_key(key: &str) -> Option<String> {
    match key {
        "refer_copy" => Some("copy_link".into()),
        "refer_close" => Some("menu_wallet_back".into()),
        "open_mini_app" => Some("mini_app_open_button".into()),
        other if other.starts_with("menu_") && crate::i18n::has(None, other) => {
            Some(other.to_string())
        }
        _ => None,
    }
}

fn sync_menu_title(menu: &mut Menu) {
    let titles: Option<(&str, &str, &str)> = match menu.id.as_str() {
        "main" => Some(("Main menu", "منوی اصلی", "منوی اصلی")),
        "wallet" => Some(("Wallet", "کیف پول", "کیف پول")),
        "profile" => Some(("Profile", "پروفایل", "پروفایل")),
        "language" => Some(("Language", "زبان", "زبان")),
        "refer" => Some(("Invite friends", "دعوت دوستان", "دعوت دوستان")),
        "join" => Some(("Force join", "عضویت اجباری", "عضویت اجباری")),
        "close" => Some(("Close button", "دکمهٔ بستن", "دکمهٔ بستن")),
        "mini_app" => Some(("Mini App", "مینی‌اپ", "مینی‌اپ")),
        "url_link" => Some(("Open link", "باز کردن لینک", "باز کردن لینک")),
        _ => None,
    };
    if let Some((en, dr, fa)) = titles {
        menu.en = en.into();
        menu.dr = dr.into();
        menu.fa = fa.into();
    } else if menu.fa.trim().is_empty() && !menu.dr.trim().is_empty() {
        menu.fa = menu.dr.clone();
    }
}

/// Old emoji prefixes and the unified professional emoji that replaces them.
const EMOJI_UPGRADE: &[(&str, &str)] = &[
    ("💰", "🪙"),
    ("⭐", "🪙"),
    ("💵", "💳"),
    ("🎉", "✅"),
    ("👑", "👤"),
    ("👮", "👤"),
    ("💎", "🏅"),
    ("🥉", "🏅"),
    ("🥈", "🏅"),
    ("🥇", "🏅"),
    ("💠", "•"),
    ("🚀", "📱"),
    ("♻️", "🔄"),
    ("♻", "🔄"),
    ("✖️", "✕"),
    ("✖", "✕"),
    ("🌍", "🌐"),
    ("🗣", "🌐"),
    ("📣", "📢"),
    ("🔎", "🔍"),
    ("🧪", "🔐"),
    ("🛡️", "🔐"),
    ("🛡", "🔐"),
    ("🔢", "🔐"),
    ("🎨", "✏️"),
    ("⌛", "⏳"),
    ("⏱", "🕒"),
    ("🪄", "⚙️"),
    ("🎭", "✨"),
    ("✨ Add animated emoji", "➕ Add animated emoji"),
    ("📱 Get a number", "📲 Get a number"),
    ("📱 دریافت شماره", "📲 دریافت شماره"),
    ("⬅ ", "⬅️ "),
];

fn normalize_emoji(value: &str) -> String {
    let mut out = value.to_string();
    for (old, new) in EMOJI_UPGRADE {
        out = out.replace(old, new);
    }
    out
}

/// Fill the third language column and refresh built-in labels from the central
/// translation table. Custom buttons created by an admin are left untouched.
fn sync_builtin_labels(layout: &mut Layout) {
    for menu in layout.menus.iter_mut() {
        if !menu.builtin {
            if menu.fa.trim().is_empty() {
                menu.fa = menu.dr.clone();
            }
            for button in menu.buttons.iter_mut() {
                if button.fa.trim().is_empty() {
                    button.fa = button.dr.clone();
                }
            }
            continue;
        }
        sync_menu_title(menu);
        for button in menu.buttons.iter_mut() {
            if button.fa.trim().is_empty() {
                button.fa = if button.dr.trim().is_empty() || button.dr == button.en {
                    button.en.clone()
                } else {
                    button.dr.clone()
                };
            }
            if button.custom {
                continue;
            }
            if let Some(key) = button_i18n_key(&button.key) {
                button.en = crate::i18n::t(Some("en"), &key);
                button.dr = crate::i18n::t(Some("dr"), &key);
                button.fa = crate::i18n::t(Some("fa"), &key);
            }
        }
    }
}

/// Load the persisted layout, filling in any built-in menu that is missing.
pub fn init(db: &Db) {
    let raw = db.get_setting(SETTING_KEY, "");
    let mut layout = if raw.trim().is_empty() {
        Layout::default()
    } else {
        serde_json::from_str::<Layout>(&raw).unwrap_or_default()
    };
    let defaults = default_layout();
    for builtin in defaults.menus.clone() {
        if !layout.menus.iter().any(|m| m.id == builtin.id) {
            layout.menus.push(builtin);
        }
    }
    // Upgrade persisted installations too: old databases may still store
    // these built-in menus as reply keyboards from an earlier release.
    for menu in layout.menus.iter_mut() {
        if menu.builtin && matches!(menu.id.as_str(), "main" | "wallet") {
            menu.kind = "inline".into();
        }
        // Persisted layouts may still hold buttons for features that were
        // never built; keep the entry, but stop advertising it as available.
        for button in menu.buttons.iter_mut() {
            if placeholder(button) {
                button.enabled = false;
            }
        }
        // Persian language button arrived together with the three-language UI.
        if menu.builtin
            && menu.id == "language"
            && !menu.buttons.iter().any(|button| button.key == "lang_fa")
        {
            menu.buttons.push(b(
                "lang_fa",
                "🇮🇷 فارسی",
                "🇮🇷 فارسی",
                "primary",
                "callback",
                "setlang:fa",
            ));
        }
        // Added after the audit log shipped, so upgraded layouts get it too.
        if menu.builtin
            && menu.id == "admin_home"
            && !menu.buttons.iter().any(|button| button.key == "adm_audit")
        {
            menu.buttons.push(b(
                "adm_audit",
                "📜 Audit log",
                "📜 لاگ مدیریت",
                "primary",
                "callback",
                "adm:audit",
            ));
        }
        if menu.builtin && menu.id == "refer" {
            if let Some(back) = menu
                .buttons
                .iter_mut()
                .find(|button| button.key == "refer_close")
            {
                back.en = "⌂ Main Menu".into();
                back.dr = "🏠 منوی اصلی".into();
                back.fa = "🏠 منوی اصلی".into();
                back.action = "callback".into();
                back.value = "bm:open:main".into();
            }
        }
    }
    // One-time upgrade: clean main menu (Buy Coins and Invite Friends live in
    // Profile now) and fill the Persian column for every built-in label.
    let migrated = db.get_setting("button_layout_i18n_v2", "") != "1";
    if migrated {
        if let Some(main_def) = defaults.menus.iter().find(|m| m.id == "main") {
            if let Some(menu) = layout.menus.iter_mut().find(|m| m.id == "main") {
                let old = menu.buttons.clone();
                let mut next = Vec::new();
                for mut fresh in main_def.buttons.clone() {
                    if let Some(prev) = old.iter().find(|b| b.key == fresh.key) {
                        fresh.en = prev.en.clone();
                        fresh.dr = prev.dr.clone();
                        fresh.fa = prev.fa.clone();
                        fresh.emoji = prev.emoji.clone();
                        fresh.emoji_id = prev.emoji_id.clone();
                        fresh.style = prev.style.clone();
                        fresh.enabled = prev.enabled;
                    }
                    next.push(fresh);
                }
                // Keep administrator-created custom buttons while rebuilding
                // the built-in main menu. The old migration dropped these.
                let custom_buttons: Vec<Button> = old
                    .into_iter()
                    .filter(|button| {
                        button.custom && !next.iter().any(|fresh| fresh.key == button.key)
                    })
                    .collect();
                next.extend(custom_buttons);
                menu.buttons = next;
            }
        }
        sync_builtin_labels(&mut layout);
        if let Ok(text) = serde_json::to_string(&layout) {
            db.set_setting(SETTING_KEY, &text);
        }
        db.set_setting("button_layout_i18n_v2", "1");
    }
    // One-time upgrade: apply the unified emoji set to built-in labels without
    // touching custom labels or button keys stored by the admin.
    let emoji_migrated = db.get_setting("button_layout_emoji_v3", "") != "1";
    if emoji_migrated {
        for menu in layout.menus.iter_mut().filter(|m| m.builtin) {
            for button in menu.buttons.iter_mut().filter(|b| !b.custom) {
                button.en = normalize_emoji(&button.en);
                button.dr = normalize_emoji(&button.dr);
                button.fa = normalize_emoji(&button.fa);
            }
        }
        sync_builtin_labels(&mut layout);
        if let Ok(text) = serde_json::to_string(&layout) {
            db.set_setting(SETTING_KEY, &text);
        }
        db.set_setting("button_layout_emoji_v3", "1");
    }
    // One-time upgrade to the Nexus-style main menu: red Get Number button on
    // top, blue utility row, green Language/Help row and blue shortcuts.
    let redesign = db.get_setting("button_layout_redesign_v4", "") != "1";
    if redesign {
        if let Some(main_def) = defaults.menus.iter().find(|m| m.id == "main") {
            if let Some(menu) = layout.menus.iter_mut().find(|m| m.id == "main") {
                let old = menu.buttons.clone();
                let mut next = Vec::new();
                for mut fresh in main_def.buttons.clone() {
                    if let Some(prev) = old.iter().find(|b| b.key == fresh.key) {
                        fresh.enabled = prev.enabled;
                        fresh.admin_only = prev.admin_only;
                        fresh.owner_only = prev.owner_only;
                        fresh.emoji = prev.emoji.clone();
                        fresh.emoji_id = prev.emoji_id.clone();
                    }
                    next.push(fresh);
                }
                let custom: Vec<Button> = old
                    .into_iter()
                    .filter(|b| b.custom && !next.iter().any(|fresh| fresh.key == b.key))
                    .collect();
                next.extend(custom);
                menu.buttons = next;
            }
        }
        for menu in layout.menus.iter_mut().filter(|m| m.builtin) {
            for button in menu.buttons.iter_mut().filter(|b| !b.custom) {
                match (menu.id.as_str(), button.key.as_str()) {
                    ("copy_number", "copy_number") => {
                        button.en = "{flag} 📋 {number}".into();
                        button.dr = "{flag} 📋 {number}".into();
                        button.fa = "{flag} 📋 {number}".into();
                        button.style = "primary".into();
                    }
                    ("number_change", "num_change") => {
                        button.en = "♻ Change".into();
                        button.fa = "♻ تغییر شماره".into();
                        button.style = "primary".into();
                    }
                    _ => {}
                }
            }
        }
        sync_builtin_labels(&mut layout);
        if let Ok(text) = serde_json::to_string(&layout) {
            db.set_setting(SETTING_KEY, &text);
        }
        db.set_setting("button_layout_redesign_v4", "1");
    }
    *LAYOUT.write().unwrap_or_else(|e| e.into_inner()) = layout;
}

pub fn snapshot() -> Layout {
    LAYOUT.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn save(db: &Db) {
    let layout = snapshot();
    if let Ok(text) = serde_json::to_string(&layout) {
        db.set_setting(SETTING_KEY, &text);
    }
}

/// `{url}` / `{bot_link}` style values are filled at render time.
fn is_placeholder_value(value: &str) -> bool {
    value.len() > 2
        && value.starts_with('{')
        && value.ends_with('}')
        && value[1..value.len() - 1]
            .chars()
            .all(|c| c.is_ascii_lowercase() || c == '_')
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

/// Replace the whole layout from the Mini App editor. Every field is checked so
/// an admin cannot save a button with no action, a duplicate key, a broken URL
/// or a menu loop. Built-in flags stay server-owned and are never taken from
/// the request.
fn callback_target_is_registered(value: &str, layout: &Layout) -> bool {
    if value == "verify_join" || value == "ui:close" {
        return true;
    }
    for prefix in ["lang:", "setlang:"] {
        if let Some(code) = value.strip_prefix(prefix) {
            return matches!(code, "en" | "dr" | "fa");
        }
    }
    if let Some(target) = value.strip_prefix("menu:") {
        return layout.menus.iter().any(|menu| menu.id == target);
    }
    if let Some(rest) = value.strip_prefix("bm:") {
        let (action, arg) = rest.split_once(':').unwrap_or((rest, ""));
        return match action {
            "open" => layout.menus.iter().any(|menu| menu.id == arg),
            "text" => layout
                .menus
                .iter()
                .flat_map(|menu| menu.buttons.iter())
                .any(|button| button.key == arg && button.action == "text"),
            _ => false,
        };
    }
    if let Some(rest) = value.strip_prefix("number:") {
        let action = rest.split(':').next().unwrap_or("");
        return matches!(
            action,
            "back"
                | "service_page"
                | "country_page"
                | "service"
                | "country"
                | "get"
                | "release"
                | "claim"
                | "operator"
                | "operator_page"
                | "{prefix}_page"
        );
    }
    if let Some(rest) = value.strip_prefix("adm:") {
        let action = rest.split(':').next().unwrap_or("");
        return matches!(
            action,
            "buttons"
                | "button_custom"
                | "home"
                | "close"
                | "stats"
                | "user_info"
                | "ban"
                | "unban"
                | "ch_add"
                | "support"
                | "official"
                | "broadcast"
                | "otp_template"
                | "otp_buttons"
                | "otp_settings"
                | "otp_copy_label"
                | "otp_bot_label"
                | "otp_bot_link"
                | "countries"
                | "crypto"
                | "country_info"
                | "country_add"
                | "services"
                | "service_toggle"
                | "service_add"
                | "provider_sync"
                | "provider_pending"
                | "provider_review"
                | "provider_approve"
                | "provider_reject"
                | "num_add"
                | "num_service"
                | "num_country"
                | "num_stock"
                | "num_ttl"
                | "num_release"
                | "num_del"
                | "audit"
                | "maint"
                | "channels"
                | "chdel"
                | "admins"
                | "ad_add"
                | "ad_del"
                | "bc_no"
                | "bc_yes"
                | "bc_pause"
                | "bc_resume"
                | "bc_discard"
                | "api_keys"
                | "api_add"
                | "api_toggle"
                | "api_del"
                | "points"
                | "points_add"
                | "points_sub"
                | "pe"
                | "pe_auto"
                | "pe_toggle"
                | "pe_add"
                | "pe_pack"
                | "pe_list"
                | "pe_preview"
                | "pe_reset"
                | "pe_reset_yes"
        );
    }
    false
}

pub fn replace_layout(db: &Db, value: &Value) -> Result<usize, String> {
    replace_layout_with_role_policy(db, value, true)
}

/// Replace the complete layout while optionally restricting role changes to
/// the platform owner. Existing server-owned role flags cannot be weakened by
/// a regular administrator through the Mini App API.
pub fn replace_layout_with_role_policy(
    db: &Db,
    value: &Value,
    allow_role_changes: bool,
) -> Result<usize, String> {
    let mut layout: Layout =
        serde_json::from_value(value.clone()).map_err(|e| format!("Invalid layout: {e}"))?;
    if layout.menus.is_empty() {
        return Err("Keep at least one menu.".into());
    }
    if layout.menus.len() > 40 {
        return Err("Too many menus (max 40).".into());
    }
    let previous = snapshot();
    for menu in layout.menus.iter_mut() {
        menu.id = menu.id.trim().to_ascii_lowercase();
        if menu.id.is_empty()
            || menu.id.len() > 40
            || !menu
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':'))
        {
            return Err(
                "Menu ids may use lowercase letters, digits, underscore, dash and colon.".into(),
            );
        }
        menu.en = clip(&menu.en, 80);
        menu.dr = clip(&menu.dr, 80);
        menu.fa = clip(&menu.fa, 80);
        if menu.kind != "reply" {
            menu.kind = "inline".into();
        }
        menu.parent = menu.parent.trim().to_ascii_lowercase();
        menu.builtin = previous.menus.iter().any(|m| m.id == menu.id && m.builtin);
        if menu.buttons.len() > 40 {
            return Err(format!("Menu {} has too many buttons (max 40).", menu.id));
        }
        let mut keys: std::collections::HashSet<String> = std::collections::HashSet::new();
        for button in menu.buttons.iter_mut() {
            if menu.kind == "reply" && button.action.trim() != "text" {
                return Err(format!(
                    "Reply menu {} can only contain text/menu actions; button {} uses {}.",
                    menu.id, button.key, button.action
                ));
            }
            button.key = clip(&button.key, 40);
            if button.key.is_empty() {
                return Err("Every button needs a key.".into());
            }
            if !keys.insert(button.key.clone()) {
                return Err(format!(
                    "Duplicate button key {} in menu {}.",
                    button.key, menu.id
                ));
            }
            button.en = clip(&button.en, 80);
            button.dr = clip(&button.dr, 80);
            button.fa = clip(&button.fa, 80);
            button.emoji = clip(&button.emoji, 8);
            button.emoji_id = button
                .emoji_id
                .trim()
                .chars()
                .filter(|c| c.is_ascii_digit())
                .take(32)
                .collect();
            button.style = match button.style.trim() {
                "primary" => "primary".into(),
                "success" => "success".into(),
                "danger" => "danger".into(),
                _ => String::new(),
            };
            button.value = clip(&button.value, 500);
            match button.action.trim() {
                "callback" => {
                    if button.value.is_empty() || button.value.len() > 64 {
                        return Err(format!(
                            "Button {} needs callback data up to 64 characters.",
                            button.key
                        ));
                    }
                    if button.value.chars().any(char::is_whitespace) {
                        return Err(format!(
                            "Callback data for {} cannot contain spaces.",
                            button.key
                        ));
                    }
                }
                "text" | "copy" => {
                    if button.value.is_empty() {
                        return Err(format!("Button {} needs a target text.", button.key));
                    }
                }
                "url" | "webapp" => {
                    // Either a real https link or a template such as {url}
                    // that the screen fills in when it renders the keyboard.
                    if !button.value.starts_with("https://") && !is_placeholder_value(&button.value)
                    {
                        return Err(format!(
                            "Button {} needs a https:// link or a {{placeholder}}.",
                            button.key
                        ));
                    }
                }
                other => {
                    return Err(format!(
                        "Button {} has an unknown action: {other}",
                        button.key
                    ))
                }
            }
            button.action = button.action.trim().to_string();
            let previous_button = previous
                .menus
                .iter()
                .filter(|m| m.id == menu.id)
                .flat_map(|m| m.buttons.iter())
                .find(|b| b.key == button.key);
            if !allow_role_changes {
                let previous_admin_only = previous_button.map(|b| b.admin_only).unwrap_or(false);
                let previous_owner_only = previous_button.map(|b| b.owner_only).unwrap_or(false);
                if button.admin_only != previous_admin_only
                    || button.owner_only != previous_owner_only
                {
                    return Err("Only the platform owner can change button access roles.".into());
                }
            }
            button.custom = previous_button.map(|b| b.custom).unwrap_or(true);
        }
    }
    // The editor submits the whole layout. Refuse a partial layout that
    // drops any server-owned built-in menu; a malicious or stale client must
    // not be able to remove core navigation by omitting an item.
    for builtin in previous.menus.iter().filter(|menu| menu.builtin) {
        if !layout.menus.iter().any(|menu| menu.id == builtin.id) {
            return Err(format!("Built-in menu {} cannot be deleted.", builtin.id));
        }
    }

    let mut ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    for menu in &layout.menus {
        if !ids.insert(menu.id.clone()) {
            return Err(format!("Duplicate menu id {}.", menu.id));
        }
    }

    // Text actions are dispatched by their menu key. Reject unknown targets
    // so an admin cannot save a button that renders but has no handler.
    const TEXT_ACTIONS: &[&str] = &[
        "menu_profile",
        "menu_invite",
        "menu_refer",
        "menu_traffic",
        "menu_app",
        "menu_support",
        "menu_about",
        "menu_points",
        "menu_crypto",
        "menu_wallet_back",
        "menu_daily_points",
        "menu_send_points",
        "menu_numbers",
        "menu_sessions",
        "menu_search",
        "menu_language",
        "menu_admin",
        "menu_2fa",
        "menu_withdraw",
    ];
    for menu in &layout.menus {
        for button in &menu.buttons {
            if button.action == "text" {
                if let Some(target) = button.value.strip_prefix("menu:") {
                    if !ids.contains(target) {
                        return Err(format!(
                            "Button {} points to missing menu {}.",
                            button.key, target
                        ));
                    }
                } else if !TEXT_ACTIONS.contains(&button.value.as_str()) {
                    return Err(format!(
                        "Button {} has no registered text action: {}.",
                        button.key, button.value
                    ));
                }
            } else if button.action == "callback"
                && !callback_target_is_registered(&button.value, &layout)
            {
                return Err(format!(
                    "Button {} has no registered callback target: {}.",
                    button.key, button.value
                ));
            }
        }
    }

    // bm:text callbacks resolve a button by its key. Repeated keys are only
    // safe when they describe the same action and target in every menu.
    let mut key_targets: std::collections::HashMap<String, (String, String, bool, bool, bool)> =
        std::collections::HashMap::new();
    for menu in &layout.menus {
        for button in &menu.buttons {
            let target = (
                button.action.clone(),
                button.value.clone(),
                button.enabled,
                button.admin_only,
                button.owner_only,
            );
            if let Some(previous_target) = key_targets.get(&button.key) {
                if previous_target != &target {
                    return Err(format!(
                        "Button key {} is reused for different actions.",
                        button.key
                    ));
                }
            } else {
                key_targets.insert(button.key.clone(), target);
            }
        }
    }

    for menu in &layout.menus {
        if menu.parent.is_empty() {
            continue;
        }
        if menu.parent == menu.id {
            return Err("A menu cannot be its own parent.".into());
        }
        if !ids.contains(&menu.parent) {
            return Err(format!(
                "Menu {} points at a parent that does not exist.",
                menu.id
            ));
        }
        // Walk the parents to catch loops before they are persisted.
        let mut current = menu.parent.clone();
        let mut hops = 0;
        while !current.is_empty() {
            if current == menu.id || hops > layout.menus.len() {
                return Err("Menu parents form a loop.".into());
            }
            hops += 1;
            current = layout
                .menus
                .iter()
                .find(|m| m.id == current)
                .map(|m| m.parent.clone())
                .unwrap_or_default();
        }
    }
    let count: usize = layout.menus.iter().map(|m| m.buttons.len()).sum();
    let text = serde_json::to_string(&layout).map_err(|e| e.to_string())?;
    db.set_setting_checked(SETTING_KEY, &text)?;
    *LAYOUT.write().unwrap_or_else(|e| e.into_inner()) = layout;
    Ok(count)
}

/// Apply an editor change only after the same validation used by the
/// Mini App API succeeds. The persisted and in-memory layouts stay unchanged
/// when the candidate contains an invalid action, menu target or keyboard kind.
pub fn try_mutate(db: &Db, edit: impl FnOnce(&mut Layout)) -> Result<usize, String> {
    let mut candidate = snapshot();
    edit(&mut candidate);
    let value = serde_json::to_value(&candidate).map_err(|error| error.to_string())?;
    replace_layout(db, &value)
}

/// Backward-compatible helper for callers that do not render validation
/// errors. Invalid edits are rejected and written only to the service log.
pub fn mutate(db: &Db, edit: impl FnOnce(&mut Layout)) {
    if let Err(error) = try_mutate(db, edit) {
        log::warn!("Rejected invalid button layout edit: {error}");
    }
}

pub fn find_menu(id: &str) -> Option<Menu> {
    snapshot().menus.into_iter().find(|m| m.id == id)
}

pub fn find_menu_mut<'a>(layout: &'a mut Layout, id: &str) -> Option<&'a mut Menu> {
    layout.menus.iter_mut().find(|m| m.id == id)
}

pub fn find_button(key: &str) -> Option<Button> {
    for menu in snapshot().menus {
        if let Some(button) = menu.buttons.into_iter().find(|b| b.key == key) {
            return Some(button);
        }
    }
    None
}

pub fn button_by_key(key: &str) -> Option<Button> {
    find_button(key)
}

/// Render a single editable button (looked up by its key) with the given vars.
pub fn render_button(key: &str, lang: Option<&str>, vars: &[(&str, String)]) -> Option<Value> {
    let button = button_by_key(key)?;
    inline_button(&button, lang, vars)
}

/// Render one button of a menu by key, honouring its enabled flag.
/// Data-driven keyboards (pagination, service lists) keep their callbacks in
/// code but take the label, emoji and style from the layout.
pub fn button_in(
    menu_id: &str,
    key: &str,
    lang: Option<&str>,
    vars: &[(&str, String)],
) -> Option<Value> {
    let menu = find_menu(menu_id)?;
    let button = menu.buttons.iter().find(|b| b.key == key)?;
    if !button.enabled {
        return None;
    }
    inline_button(button, lang, vars)
}

/// Render the enabled button of a menu whose callback value matches `value`.
/// Lets an admin style individual entries of a generated list.
pub fn menu_button_with_value(menu_id: &str, value: &str, lang: Option<&str>) -> Option<Value> {
    let menu = find_menu(menu_id)?;
    let button = menu
        .buttons
        .iter()
        .find(|b| b.enabled && b.value == value)?;
    inline_button(button, lang, &[])
}

pub fn label(button: &Button, lang: Option<&str>) -> String {
    let code = norm_lang(lang);
    let preferred = match code {
        "dr" => &button.dr,
        "fa" => &button.fa,
        _ => &button.en,
    };
    let text = if !preferred.trim().is_empty() {
        preferred.clone()
    } else if code == "fa" && !button.dr.trim().is_empty() && button.dr != button.en {
        button.dr.clone()
    } else if code == "dr" && !button.fa.trim().is_empty() && button.fa != button.en {
        button.fa.clone()
    } else if !button.en.trim().is_empty() {
        button.en.clone()
    } else {
        button.key.clone()
    };
    if !button.emoji.trim().is_empty() && !text.starts_with(&button.emoji) {
        format!("{} {}", button.emoji, text)
    } else {
        text
    }
}

pub fn menu_title(menu: &Menu, lang: Option<&str>) -> String {
    let code = norm_lang(lang);
    match code {
        "dr" if !menu.dr.trim().is_empty() => menu.dr.clone(),
        "fa" if !menu.fa.trim().is_empty() => menu.fa.clone(),
        "fa" if !menu.dr.trim().is_empty() => menu.dr.clone(),
        _ => menu.en.clone(),
    }
}

/// Features that are advertised but not built yet (the 2FA checker and the
/// withdrawal screen) must not appear as working buttons. They stay in old
/// layouts so an admin keeps control of them, but never render until the
/// feature behind `menu_2fa` or `menu_withdraw` actually ships.
pub fn placeholder(button: &Button) -> bool {
    button.action == "text" && matches!(button.value.as_str(), "menu_2fa" | "menu_withdraw")
}

fn visible(button: &Button, admin: bool, owner: bool) -> bool {
    button.enabled
        && !placeholder(button)
        && (!button.admin_only || admin)
        && (!button.owner_only || owner)
}

/// Whether a callback-triggered text action may execute for this caller.
pub fn actionable(button: &Button, admin: bool, owner: bool) -> bool {
    visible(button, admin, owner)
}

fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (name, value) in vars {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

fn styled(map: &mut Map<String, Value>, style: &str) {
    if !style.is_empty() && crate::keyboards::button_styles_enabled() {
        map.insert("style".into(), json!(style));
    }
}

fn emoji_icon(map: &mut Map<String, Value>, button: &Button) {
    if !button.emoji_id.is_empty() && button.emoji_id.chars().all(|c| c.is_ascii_digit()) {
        map.insert("icon_custom_emoji_id".into(), json!(button.emoji_id));
    }
}

fn reply_button(button: &Button, lang: Option<&str>) -> Value {
    let mut map = Map::new();
    map.insert("text".into(), json!(label(button, lang)));
    styled(&mut map, &button.style);
    emoji_icon(&mut map, button);
    Value::Object(map)
}

pub fn inline_button(
    button: &Button,
    lang: Option<&str>,
    vars: &[(&str, String)],
) -> Option<Value> {
    let mut map = Map::new();
    map.insert("text".into(), json!(fill(&label(button, lang), vars)));
    styled(&mut map, &button.style);
    emoji_icon(&mut map, button);
    match button.action.as_str() {
        "url" => {
            let url = fill(&button.value, vars);
            if url.is_empty() {
                return None;
            }
            map.insert("url".into(), json!(url));
        }
        "webapp" => {
            let url = fill(&button.value, vars);
            if url.is_empty() {
                return None;
            }
            map.insert("web_app".into(), json!({"url": url}));
        }
        "copy" => {
            let text = fill(&button.value, vars);
            if text.is_empty() {
                return None;
            }
            map.insert("copy_text".into(), json!({"text": text}));
        }
        "text" => {
            let value = fill(&button.value, vars);
            if let Some(menu_id) = value.strip_prefix("menu:") {
                // Reply-style menu links behave like callback menu links.
                map.insert("callback_data".into(), json!(format!("bm:open:{menu_id}")));
            } else {
                map.insert(
                    "callback_data".into(),
                    json!(format!("bm:text:{}", button.key)),
                );
            }
        }
        _ => {
            let value = fill(&button.value, vars);
            if value.is_empty() {
                return None;
            }
            let data = if let Some(menu_id) = value.strip_prefix("menu:") {
                format!("bm:open:{menu_id}")
            } else {
                value
            };
            map.insert("callback_data".into(), json!(data));
        }
    }
    Some(Value::Object(map))
}

fn back_label(lang: Option<&str>) -> &'static str {
    match norm_lang(lang) {
        "dr" => BACK_DR,
        "fa" => BACK_FA,
        _ => BACK_EN,
    }
}

fn back_button(menu: &Menu, lang: Option<&str>) -> Value {
    let text = back_label(lang);
    json!({"text": text, "callback_data": format!("bm:open:{}", menu.parent)})
}

pub fn render_reply(id: &str, lang: Option<&str>, admin: bool, owner: bool) -> Option<Value> {
    let menu = find_menu(id)?;
    let buttons: Vec<&Button> = menu
        .buttons
        .iter()
        .filter(|b| visible(b, admin, owner))
        .collect();
    if buttons.is_empty() {
        return Some(json!({"remove_keyboard": true}));
    }
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut row: Vec<Value> = Vec::new();
    for button in buttons {
        row.push(reply_button(button, lang));
        if button.full || row.len() >= 2 {
            rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if !menu.parent.is_empty() {
        let text = back_label(lang);
        rows.push(vec![json!({"text": text})]);
    }
    Some(json!({
        "keyboard": rows,
        "resize_keyboard": true,
        "is_persistent": true,
    }))
}

pub fn inline_rows(
    id: &str,
    lang: Option<&str>,
    admin: bool,
    owner: bool,
    vars: &[(&str, String)],
) -> Option<Vec<Vec<Value>>> {
    let menu = find_menu(id)?;
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut row: Vec<Value> = Vec::new();
    for button in menu.buttons.iter().filter(|b| visible(b, admin, owner)) {
        let Some(built) = inline_button(button, lang, vars) else {
            continue;
        };
        row.push(built);
        if button.full || row.len() >= 2 {
            rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    if !menu.parent.is_empty() {
        rows.push(vec![back_button(&menu, lang)]);
    }
    Some(rows)
}

/// Inline rows for the admin button editor. The menu's buttons are laid out
/// exactly like they render in the bot (full-width buttons on their own row,
/// the rest two per row), and every button opens its editor with `bm:btn`.
pub fn editor_preview_rows(menu: &Menu, lang: Option<&str>) -> Vec<Vec<Value>> {
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut row: Vec<Value> = Vec::new();
    for (index, button) in menu.buttons.iter().enumerate() {
        let text = format!(
            "{}{}. {}",
            if button.enabled { "🟢 " } else { "⚪ " },
            index + 1,
            label(button, lang)
        );
        row.push(json!({
            "text": text,
            "callback_data": format!("bm:btn:{}:{}", menu.id, index),
        }));
        if button.full || row.len() >= 2 {
            rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

pub fn render_inline(
    id: &str,
    lang: Option<&str>,
    admin: bool,
    owner: bool,
    vars: &[(&str, String)],
) -> Option<Value> {
    let rows = inline_rows(id, lang, admin, owner, vars)?;
    if rows.is_empty() {
        return None;
    }
    Some(json!({"inline_keyboard": rows}))
}

/// Rows for a built-in admin sub-screen, editable from the button editor.
/// Falls back to the historical hardcoded keyboard when the menu is missing.
pub fn sub_rows(
    id: &str,
    lang: Option<&str>,
    owner: bool,
    vars: &[(&str, String)],
    fallback: Vec<Vec<Value>>,
) -> Vec<Vec<Value>> {
    inline_rows(id, lang, true, owner, vars).unwrap_or(fallback)
}

/// Whole markup for a built-in admin sub-screen, with the same fallback.
/// An existing menu whose buttons are all disabled renders an empty keyboard;
/// only a missing menu (or one removed from the layout) uses the fallback.
pub fn sub_markup(
    id: &str,
    lang: Option<&str>,
    owner: bool,
    vars: &[(&str, String)],
    fallback: Value,
) -> Value {
    match inline_rows(id, lang, true, owner, vars) {
        Some(rows) => json!({"inline_keyboard": rows}),
        None => fallback,
    }
}

pub fn first_inline_button(id: &str, lang: Option<&str>) -> Option<Value> {
    let rows = inline_rows(id, lang, false, false, &[])?;
    rows.into_iter().flatten().next()
}

pub fn menu_view(
    id: &str,
    lang: Option<&str>,
    admin: bool,
    owner: bool,
) -> Option<(String, Value)> {
    // Admin screens are reachable through callback data; never rely only on
    // the visibility flags of individual buttons to protect the menu itself.
    if id.starts_with("admin_") && !admin {
        return None;
    }
    let menu = find_menu(id)?;
    let title = menu_title(&menu, lang);
    let markup = if menu.kind == "reply" {
        render_reply(id, lang, admin, owner)?
    } else {
        match render_inline(id, lang, admin, owner, &[]) {
            Some(markup) => markup,
            None => json!({"inline_keyboard": [[{
                "text": label(&Button { key: "close".into(), en: "✕ Close".into(), dr: "❌ بستن".into(), fa: "❌ بستن".into(), emoji: String::new(), emoji_id: String::new(), style: "danger".into(), action: "callback".into(), value: "ui:close".into(), enabled: true, admin_only: false, owner_only: false, full: true, custom: false }, lang),
                "callback_data": "ui:close"
            }]]}),
        }
    };
    Some((format!("{title}\n"), markup))
}

fn normalize(text: &str) -> String {
    crate::emoji::strip_leading_emoji(text.trim())
        .trim()
        .to_lowercase()
}

/// Resolve a reply-keyboard label to the button that owns it.
pub fn resolve_text(text: &str, lang: Option<&str>, admin: bool, owner: bool) -> Option<Button> {
    let needle = normalize(text);
    if needle.is_empty() {
        return None;
    }
    let back = normalize(if norm_lang(lang) == "dr" {
        BACK_DR
    } else if norm_lang(lang) == "fa" {
        BACK_FA
    } else {
        BACK_EN
    });
    for menu in snapshot().menus {
        if needle == back && !menu.parent.is_empty() {
            return Some(b(
                "__back",
                BACK_EN,
                BACK_DR,
                "primary",
                "text",
                &format!("menu:{}", menu.parent),
            ));
        }
        for button in &menu.buttons {
            if !visible(button, admin, owner) {
                continue;
            }
            let candidates = [
                normalize(&button.en),
                normalize(&button.dr),
                normalize(&button.fa),
                normalize(&label(button, lang)),
            ];
            if candidates.iter().any(|c| !c.is_empty() && *c == needle) {
                return Some(button.clone());
            }
        }
    }
    None
}

/// Keep labels edited through the legacy owner editor in sync with the layout.
pub fn rename_key(db: &Db, key: &str, en: &str, dr: &str, emoji_id: &str) {
    mutate(db, |layout| {
        for menu in layout.menus.iter_mut() {
            for button in menu.buttons.iter_mut() {
                if button.key == key {
                    button.en = en.to_string();
                    button.dr = dr.to_string();
                    button.emoji_id = emoji_id.to_string();
                }
            }
        }
    });
}
