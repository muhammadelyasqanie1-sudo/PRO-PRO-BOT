"""User-facing strings. Add a new language by adding another dict to STRINGS."""
from __future__ import annotations

DEFAULT_LANG = "en"

LANGUAGE_NAMES = {"en": "🇺🇸 English", "dr": "🇦🇫 دری"}

# Card template used for OTP delivery until an admin saves a custom one.
# Placeholders: {service} {country} {number} {code} {time} {language} {message}
DEFAULT_OTP_TEMPLATE = (
    "🔐  <b>NEW CODE RECEIVED</b>\n"
    "<i>{service} · {country}</i>\n"
    "━━━━━━━━━━━━━━━━━━\n"
    "<blockquote><b>{code}</b>\n"
    "tap the button below to copy</blockquote>\n"
    "📞  <code>{number}</code>\n"
    "🕒  {time}\n"
    "━━━━━━━━━━━━━━━━━━\n"
    "<blockquote expandable><pre>{message}</pre></blockquote>\n"
    "<i>Never share this code with anyone.</i>"
)

STRINGS: dict[str, dict[str, str]] = {
    "en": {
        "choose_lang": "Please choose your language:",
        "lang_changed": "✅ Language updated.",
        "welcome": (
            "🪄  <b>NUM BOT</b>\n"
            "<i>Numbers &amp; OTP · delivered in seconds</i>\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "👋  Welcome back, <b>{name}</b>\n"
            "<blockquote>🪙  <b>{points}</b> Buy Coin   ·   👥  <b>{referrals}</b> friends</blockquote>\n"
            "🎯  <b>READY IN 3 TAPS</b>\n"
            "1️⃣  Pick a service\n"
            "2️⃣  Pick a country\n"
            "3️⃣  Get your number\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "<i>Automatic, around the clock · pick an option below</i>"
        ),
        "menu_profile": "👤 Profile",
        "menu_invite": "🎁 Invite friends",
        "menu_support": "❓ Help",
        "menu_about": "📢 Official channel",
        "menu_language": "🌐 Language",
        "menu_numbers": "📲 Get Number",
        "menu_sessions": "📋 My History",
        "menu_points": "🪙 Buy Coin",
        "menu_wallet_back": "⬅️ Main menu",
        "wallet_back_message": "🏠 You are back at the main menu.",
        "daily_claim_success": "🎉 Daily reward claimed! +15 Buy Coin. Your balance: <b>{balance}</b>",
        "daily_claim_used": "⏳ You have already claimed today's reward. Balance: <b>{balance}</b>",
        "menu_send_points": "🔁 Transfer Buy Coin",
        "menu_daily_points": "🎁 Daily Buy Coin",
        "menu_admin": "Admin Panel",
        "menu_search": "Search Number",
        "menu_traffic": "TRAFFIC",
        "menu_2fa": "🧪 Wu Checker",
        "menu_refer": "Refer",
        "menu_withdraw": "💸 Withdraw",
        "refer_card": "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>REFER &amp; EARN</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>YOUR LINK:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>TOTAL REFERS:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>PER REFER:</b> {per} Buy Coin\n━━━━━━━━━━━━━━━━━━",
        "copy_link": "COPY LINK",
        "close": "CLOSE",
        "traffic_title": "📊 <b>TRAFFIC</b>\n━━━━━━━━━━━━━━━━━━",
        "traffic_footer": "━━━━━━━━━━━━━━━━━━\n📦 Total available: <b>{total}</b>",
        "twofa_soon": "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ This feature is coming soon.",
        "withdraw_note": "💸 <b>WITHDRAWAL</b>\nWithdrawals are not enabled yet. Buy Coin are in-bot points for now.",
        "profile": (
            "👤  <b>PROFILE</b>\n"
            "<i>Your account at a glance</i>\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "<b>{name}</b>\n"
            "<blockquote>🆔  <code>{uid}</code>\n"
            "🌐  {username}\n"
            "🗣  {language}</blockquote>\n"
            "🏅  <b>{rank}</b>  ·  {level}\n"
            "{progress}  {percent}%\n"
            "👥  Friends   <b>{referrals}</b>\n"
            "🪙  Buy Coin  <b>{points}</b>\n"
            "📅  Member since  {joined}\n"
            "━━━━━━━━━━━━━━━━━━"
        ),
        "level": "Level {level}",
        "rank_1": "🥉 Rookie",
        "rank_2": "🥈 Regular",
        "rank_3": "🥇 Pro",
        "rank_4": "💎 Elite",
        "rank_5": "👑 Legend",
        "invite": "🎁 <b>Invite friends</b>\n\nShare your personal link:\n{link}\n\nFriends invited: <b>{referrals}</b>\n⭐ Points earned: <b>{points}</b> (10 points per valid invite)",
        "points": (
            "🪙  <b>BUY COIN WALLET</b>\n"
            "<i>Earn · transfer · track</i>\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "<blockquote>💰  <b>{points}</b>\n"
            "Buy Coin available</blockquote>"
        ),
        "activity_title": "📜  <b>RECENT ACTIVITY</b>",
        "activity_empty": "No activity yet — invite a friend to start earning.",
        "wallet_tip": "💡  Invite a friend → <b>+{per}</b> Buy Coin each",
        "copy": "Copy",
        "send_points_prompt": "🔁 <b>Transfer Buy Coin</b>\n\nSend the recipient Telegram ID:",
        "send_points_amount": "Recipient: <code>{uid}</code>\nYour Buy Coin balance: <b>{points}</b>\n\nNow send the whole number of points to transfer, or /cancel.",
        "send_points_success": "✅ Transferred <b>{amount}</b> Buy Coin to <code>{uid}</code>.",
        "send_points_failed": "❌ Transfer failed. Check the recipient ID and your balance, then try again.",
        "new_referral": "🎉 <b>{name}</b> joined using your invite link!",
        "support": "💬 Need help? Tap the button below to contact support.",
        "about": "📢 Follow our official channel for news and updates.",
        "open_link": "Open",
        "not_configured": "This section is not configured yet.",
        "join_required": "To use this bot, please join the channel(s) below, then press <b>Verify</b>.",
        "verify": "✅ Verify",
        "verify_failed": "❌ You have not joined all required channels yet.",
        "verify_ok": "✅ Verified. Thank you!",
        "banned": "🚫 You are not allowed to use this bot.",
        "maintenance": "🛠 The bot is under maintenance. Please try again later.",
        "help": "Use the menu buttons below. Send /start to show the menu again.",
        "unknown": "Please use the menu buttons below.",
        "cancelled": "Cancelled.",
        "no_numbers": "No numbers are available right now. Please try again later.",
        "choose_number_service": "📲  <b>GET A NUMBER</b>\n<i>Step 1 of 2 · choose a service</i>\n━━━━━━━━━━━━━━━━━━",
        "choose_number_country": "🌍  <b>{service}</b>\n<i>Step 2 of 2 · choose a country</i>\n━━━━━━━━━━━━━━━━━━",
        "confirm_get_number": "🌍 Country: <b>{country}</b>\nPress the button below to get up to two numbers.",
        "get_number_button": "📲 Get number",
        "number_cooldown": "⏳ Please wait {seconds} second(s) before requesting another number.",
        "number_added": "Number added to your session:\nService: <b>{service}</b>\nCountry: <b>{country}</b>\nNumber: <code>{number}</code>\n\nWaiting for the OTP from the provider. It will be sent here when received.",
        "sessions_title": "📋  <b>YOUR NUMBERS</b>\n<i>Newest first · tap a button below to copy</i>\n━━━━━━━━━━━━━━━━━━",
        "sessions_empty": "No numbers yet — tap 📲 Get Number to start.",
        "session_item": "{flag}  <b>{service}</b>  ·  {country}\n<code>{number}</code>\n{otp_line}\n<i>🕒  {created}</i>",
        "assigned_title": "Your numbers are ready",
        "assigned_count": "{count} number(s) · {service}",
        "assigned_waiting": "⏳ waiting for the code — it lands here automatically",
        "assigned_footer": "Keep this chat open; the code appears the moment it arrives.",
        "assigned_change": "🔄 Get new numbers (10s)",
        "assigned_back_countries": "⬅️ Countries",
        "assigned_back_services": "⬅️ Services",
        "assigned_otp_channel": "OTP channel",
    },
    "dr": {
        "choose_lang": "لطفاً زبان خود را انتخاب کنید:",
        "lang_changed": "✅ زبان تغییر کرد.",
        "welcome": (
            "🪄  <b>نوم بات</b>\n"
            "<i>شماره و کد تأیید · تحویل در چند ثانیه</i>\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "👋  خوش آمدید، <b>{name}</b>\n"
            "<blockquote>🪙  <b>{points}</b> بای‌کوین   ·   👥  <b>{referrals}</b> دوست</blockquote>\n"
            "🎯  <b>در ۳ گام آماده شوید</b>\n"
            "1️⃣  سرویس را انتخاب کنید\n"
            "2️⃣  کشور را انتخاب کنید\n"
            "3️⃣  شماره بگیرید\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "<i>تمام‌خودکار، ۲۴ ساعته · یک گزینه از منوی زیر انتخاب کنید</i>"
        ),
        "menu_profile": "👤 پروفایل",
        "menu_invite": "🎁 دعوت دوستان",
        "menu_support": "❓ راهنما",
        "menu_about": "📢 کانال رسمی",
        "menu_language": "🌐 زبان",
        "menu_numbers": "📲 دریافت شماره",
        "menu_sessions": "📋 تاریخچهٔ من",
        "menu_points": "🪙 بای‌کوین",
        "menu_wallet_back": "⬅️ منوی اصلی",
        "wallet_back_message": "🏠 به منوی اصلی برگشتید.",
        "daily_claim_success": "🎉 پاداش روزانه دریافت شد! ۱۵ بای‌کوین اضافه شد. موجودی شما: <b>{balance}</b>",
        "daily_claim_used": "⏳ پاداش امروز را قبلاً دریافت کرده‌اید. موجودی: <b>{balance}</b>",
        "menu_send_points": "🔁 انتقال بای‌کوین",
        "menu_daily_points": "🎁 بای‌کوین روزانه",
        "menu_admin": "Admin Panel",
        "menu_search": "Search Number",
        "menu_traffic": "TRAFFIC",
        "menu_2fa": "🧪 بررسی Wu",
        "menu_refer": "Refer",
        "menu_withdraw": "💸 برداشت",
        "refer_card": "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>دعوت و درآمد</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>لینک شما:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>مجموع دعوت‌ها:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>هر دعوت:</b> {per} بای‌کوین\n━━━━━━━━━━━━━━━━━━",
        "copy_link": "کاپی لینک",
        "close": "بستن",
        "traffic_title": "📊 <b>ترافیک</b>\n━━━━━━━━━━━━━━━━━━",
        "traffic_footer": "━━━━━━━━━━━━━━━━━━\n📦 مجموع موجود: <b>{total}</b>",
        "twofa_soon": "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ این بخش به‌زودی فعال می‌شود.",
        "withdraw_note": "💸 <b>برداشت</b>\nبرداشت هنوز فعال نیست. فعلاً بای‌کوین امتیاز داخل ربات است.",
        "profile": (
            "👤  <b>پروفایل</b>\n"
            "<i>حساب شما در یک نگاه</i>\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "<b>{name}</b>\n"
            "<blockquote>🆔  <code>{uid}</code>\n"
            "🌐  {username}\n"
            "🗣  {language}</blockquote>\n"
            "🏅  <b>{rank}</b>  ·  {level}\n"
            "{progress}  {percent}%\n"
            "👥  دوستان   <b>{referrals}</b>\n"
            "🪙  بای‌کوین  <b>{points}</b>\n"
            "📅  عضو از  {joined}\n"
            "━━━━━━━━━━━━━━━━━━"
        ),
        "level": "سطح {level}",
        "rank_1": "🥉 تازه‌کار",
        "rank_2": "🥈 فعال",
        "rank_3": "🥇 حرفه‌ای",
        "rank_4": "💎 نخبه",
        "rank_5": "👑 اسطوره",
        "invite": "🎁 <b>دعوت دوستان</b>\n\nلینک اختصاصی شما:\n{link}\n\nدوستان دعوت‌شده: <b>{referrals}</b>\n⭐ امتیاز کسب‌شده: <b>{points}</b> (برای هر دعوت معتبر ۱۰ امتیاز)",
        "points": (
            "🪙  <b>کیف پول بای‌کوین</b>\n"
            "<i>کسب · انتقال · پیگیری</i>\n"
            "━━━━━━━━━━━━━━━━━━\n"
            "<blockquote>💰  <b>{points}</b>\n"
            "بای‌کوین در دسترس</blockquote>"
        ),
        "activity_title": "📜  <b>تراکنش‌های اخیر</b>",
        "activity_empty": "هنوز تراکنشی نیست — با دعوت یک دوست شروع کنید.",
        "wallet_tip": "💡  دوست خود را دعوت کنید → برای هر نفر <b>+{per}</b> بای‌کوین",
        "copy": "کاپی",
        "send_points_prompt": "🔁 <b>انتقال بای‌کوین</b>\n\nآی‌دی عددی تلگرام گیرنده را بفرستید:",
        "send_points_amount": "گیرنده: <code>{uid}</code>\nموجودی بای‌کوین شما: <b>{points}</b>\n\nحالا تعداد امتیاز صحیح را بفرستید، یا /cancel.",
        "send_points_success": "✅ تعداد <b>{amount}</b> بای‌کوین به <code>{uid}</code> انتقال یافت.",
        "send_points_failed": "❌ انتقال انجام نشد. آی‌دی گیرنده و موجودی خود را بررسی کنید.",
        "new_referral": "🎉 <b>{name}</b> با لینک دعوت شما عضو شد!",
        "support": "💬 به کمک نیاز دارید؟ روی دکمهٔ زیر بزنید تا با پشتیبانی در ارتباط باشید.",
        "about": "📢 برای دریافت اخبار و اطلاعیه‌ها کانال رسمی ما را دنبال کنید.",
        "open_link": "باز کردن",
        "not_configured": "این بخش هنوز تنظیم نشده است.",
        "join_required": "برای استفاده از ربات، لطفاً در کانال(های) زیر عضو شوید و سپس <b>تأیید</b> را بزنید.",
        "verify": "✅ تأیید عضویت",
        "verify_failed": "❌ هنوز در همهٔ کانال‌های لازم عضو نشده‌اید.",
        "verify_ok": "✅ تأیید شد. متشکریم!",
        "banned": "🚫 شما اجازهٔ استفاده از این ربات را ندارید.",
        "maintenance": "🛠 ربات در حال بروزرسانی است. لطفاً بعداً دوباره تلاش کنید.",
        "help": "از دکمه‌های منوی پایین استفاده کنید. برای نمایش دوبارهٔ منو /start را بفرستید.",
        "unknown": "لطفاً از دکمه‌های منوی پایین استفاده کنید.",
        "cancelled": "لغو شد.",
        "no_numbers": "فعلاً شماره‌ای موجود نیست. لطفاً بعداً دوباره تلاش کنید.",
        "choose_number_service": "📲  <b>دریافت شماره</b>\n<i>مرحله ۱ از ۲ · سرویس را انتخاب کنید</i>\n━━━━━━━━━━━━━━━━━━",
        "choose_number_country": "🌍  <b>{service}</b>\n<i>مرحله ۲ از ۲ · کشور را انتخاب کنید</i>\n━━━━━━━━━━━━━━━━━━",
        "confirm_get_number": "🌍 کشور: <b>{country}</b>\nبرای دریافت تا دو شماره، دکمهٔ زیر را بزنید.",
        "get_number_button": "📲 دریافت شماره",
        "number_cooldown": "⏳ لطفاً برای درخواست شمارهٔ بعدی {seconds} ثانیه صبر کنید.",
        "number_added": "شماره برای شما ثبت شد:\nسرویس: <b>{service}</b>\nکشور: <b>{country}</b>\nشماره: <code>{number}</code>\n\nمنتظر کد تأیید از ارائه‌دهنده باشید؛ پس از دریافت، همین‌جا فرستاده می‌شود.",
        "sessions_title": "📋  <b>شماره‌های شما</b>\n<i>جدیدترین اول · برای کاپی روی دکمه بزنید</i>\n━━━━━━━━━━━━━━━━━━",
        "sessions_empty": "هنوز شماره‌ای ندارید — روی 📲 دریافت شماره بزنید.",
        "session_item": "{flag}  <b>{service}</b>  ·  {country}\n<code>{number}</code>\n{otp_line}\n<i>🕒  {created}</i>",
        "assigned_title": "شماره‌های شما آماده است",
        "assigned_count": "{count} شماره · {service}",
        "assigned_waiting": "⏳ منتظر کد — به‌محض رسیدن همین‌جا می‌آید",
        "assigned_footer": "این چت را باز نگه دارید؛ کد به‌محض رسیدن نمایش داده می‌شود.",
        "assigned_change": "🔄 شماره‌های جدید (۱۰ ثانیه)",
        "assigned_back_countries": "⬅️ کشورها",
        "assigned_back_services": "⬅️ سرویس‌ها",
        "assigned_otp_channel": "کانال کدها",
    },
}

MENU_KEYS = (
    "menu_profile",
    "menu_invite",
    "menu_support",
    "menu_about",
    "menu_language",
    "menu_numbers",
    "menu_sessions",
    "menu_points",
    "menu_wallet_back",
    "menu_send_points",
    "menu_daily_points",
    "menu_admin",
    "menu_search",
    "menu_traffic",
    "menu_2fa",
    "menu_refer",
    "menu_withdraw",
)

# Button text (in any language) -> menu key. Used to route reply-keyboard presses.
MENU_LOOKUP: dict[str, str] = {
    STRINGS[lang][key]: key for lang in STRINGS for key in MENU_KEYS
}

def apply_button_customizations(value: dict) -> None:
    """Apply persisted button labels and keep reply-keyboard routing synchronized."""
    for key, item in (value or {}).items():
        if key not in MENU_KEYS or not isinstance(item, dict):
            continue
        if item.get("en"):
            STRINGS["en"][key] = str(item["en"])[:50]
        if item.get("dr"):
            STRINGS["dr"][key] = str(item["dr"])[:50]
    MENU_LOOKUP.clear()
    MENU_LOOKUP.update({STRINGS[lang][key]: key for lang in STRINGS for key in MENU_KEYS})


def norm_lang(lang: str | None) -> str:
    return lang if lang in STRINGS else DEFAULT_LANG


def t(lang: str | None, key: str, **kwargs) -> str:
    text = STRINGS[norm_lang(lang)].get(key) or STRINGS[DEFAULT_LANG][key]
    return text.format(**kwargs) if kwargs else text


def t_all(key: str, **kwargs) -> str:
    """The same string in every language (used before a language is chosen)."""
    return "\n\n".join(t(lang, key, **kwargs) for lang in STRINGS)
