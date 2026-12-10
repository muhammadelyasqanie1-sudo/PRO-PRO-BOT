//! User-facing strings (English / Dari) and button-label customizations.
use once_cell::sync::Lazy;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::RwLock;

pub const DEFAULT_LANG: &str = "en";

pub const LANGUAGE_NAMES: &[(&str, &str)] = &[("en", "🇺🇸 English"), ("dr", "🇦🇫 دری")];

pub const DEFAULT_OTP_TEMPLATE: &str = "🛡  <b>{service} · {country}</b>\n\
━━━━━━━━━━━━━━━━━━\n\
🔐  <b>CODE</b>\n\
<blockquote><b>{code}</b>\n\
tap the button below to copy</blockquote>\n\
📞  <code>{number}</code>\n\
🕒  {time}\n\
━━━━━━━━━━━━━━━━━━\n\
<blockquote expandable><pre>{message}</pre></blockquote>\n\
<i>Never share this code with anyone.</i>";

type Entry = (&'static str, &'static str, &'static str);

const STRINGS: &[Entry] = &[
    ("choose_lang", "Please choose your language:", "لطفاً زبان خود را انتخاب کنید:"),
    ("lang_changed", "✅ Language updated.", "✅ زبان تغییر کرد."),
    (
        "welcome",
        "🛡  <b>WELCOME TO NUM BOT, {name}!</b>\n<i>Numbers &amp; OTP · delivered in seconds</i>\n━━━━━━━━━━━━━━━━━━\n⚡  Fast delivery\n🔒  Secure numbers\n🔄  Change anytime\n━━━━━━━━━━━━━━━━━━\n<blockquote>🪙  <b>{points}</b> Buy Coin   ·   👥  <b>{referrals}</b> friends</blockquote>\n💠  <i>Choose an option below to begin:</i>",
        "🛡  <b>به نوم بات خوش آمدید، {name}!</b>\n<i>شماره و کد تأیید · تحویل در چند ثانیه</i>\n━━━━━━━━━━━━━━━━━━\n⚡  تحویل سریع\n🔒  شماره‌های امن\n🔄  تغییر در هر زمان\n━━━━━━━━━━━━━━━━━━\n<blockquote>🪙  <b>{points}</b> بای‌کوین   ·   👥  <b>{referrals}</b> دوست</blockquote>\n💠  <i>یک گزینه از منوی زیر انتخاب کنید:</i>",
    ),
    ("menu_profile", "👤 PROFILE", "👤 پروفایل"),
    ("menu_invite", "🎁 Refer", "🎁 دعوت دوستان"),
    ("menu_support", "❓ HELP", "❓ راهنما"),
    ("menu_about", "📢 CHANNEL", "📢 کانال"),
    ("menu_language", "🌐 LANGUAGE", "🌐 زبان"),
    ("menu_numbers", "📲 GET NUMBER", "📲 دریافت شماره"),
    ("menu_app", "📱 MINI APP", "📱 مینی‌اپ"),
    ("menu_sessions", "📋 MY NUMBERS", "📋 شماره‌های من"),
    ("menu_points", "🪙 BUY COIN", "🪙 بای‌کوین"),
    ("menu_wallet_back", "🏠 MAIN MENU", "🏠 منوی اصلی"),
    ("wallet_back_message", "🏠 You are back at the main menu.", "🏠 به منوی اصلی برگشتید."),
    (
        "daily_claim_success",
        "🎉 Daily reward claimed! +15 Buy Coin. Your balance: <b>{balance}</b>",
        "🎉 پاداش روزانه دریافت شد! ۱۵ بای‌کوین اضافه شد. موجودی شما: <b>{balance}</b>",
    ),
    (
        "daily_claim_used",
        "⏳ You have already claimed today's reward. Balance: <b>{balance}</b>",
        "⏳ پاداش امروز را قبلاً دریافت کرده‌اید. موجودی: <b>{balance}</b>",
    ),
    ("menu_send_points", "🔁 TRANSFER", "🔁 انتقال"),
    ("menu_daily_points", "📅 DAILY REWARD", "📅 پاداش روزانه"),
    ("menu_admin", "🛠 ADMIN PANEL", "🛠 پنل مدیریت"),
    ("menu_search", "🔎 SEARCH PREFIX", "🔎 جستجوی پیش‌شماره"),
    ("menu_traffic", "📊 TRAFFIC", "📊 TRAFFIC"),
    ("menu_2fa", "🧪 CHECKER", "🧪 بررسی‌کننده"),
    ("menu_refer", "🎁 Refer", "🎁 دعوت"),
    ("menu_withdraw", "💸 WITHDRAW", "💸 برداشت"),
    (
        "refer_card",
        "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>REFER &amp; EARN</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>YOUR LINK:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>TOTAL REFERS:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>PER REFER:</b> {per} Buy Coin\n━━━━━━━━━━━━━━━━━━",
        "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>دعوت و درآمد</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>لینک شما:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>مجموع دعوت‌ها:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>هر دعوت:</b> {per} بای‌کوین\n━━━━━━━━━━━━━━━━━━",
    ),
    ("copy_link", "COPY LINK", "کاپی لینک"),
    ("close", "CLOSE", "بستن"),
    ("traffic_title", "📊 <b>TRAFFIC</b>\n━━━━━━━━━━━━━━━━━━", "📊 <b>ترافیک</b>\n━━━━━━━━━━━━━━━━━━"),
    (
        "traffic_footer",
        "━━━━━━━━━━━━━━━━━━\n📦 Total available: <b>{total}</b>",
        "━━━━━━━━━━━━━━━━━━\n📦 مجموع موجود: <b>{total}</b>",
    ),
    (
        "twofa_soon",
        "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ This feature is coming soon.",
        "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ این بخش به‌زودی فعال می‌شود.",
    ),
    (
        "withdraw_note",
        "💸 <b>WITHDRAWAL</b>\nWithdrawals are not enabled yet. Buy Coin are in-bot points for now.",
        "💸 <b>برداشت</b>\nبرداشت هنوز فعال نیست. فعلاً بای‌کوین امتیاز داخل ربات است.",
    ),
    (
        "profile",
        "👤  <b>PROFILE</b>\n<i>Your account at a glance</i>\n━━━━━━━━━━━━━━━━━━\n<b>{name}</b>\n<blockquote>🆔  <code>{uid}</code>\n🌐  {username}\n🗣  {language}</blockquote>\n🏅  <b>{rank}</b>  ·  {level}\n{progress}  {percent}%\n👥  Friends   <b>{referrals}</b>\n🪙  Buy Coin  <b>{points}</b>\n📅  Member since  {joined}\n━━━━━━━━━━━━━━━━━━",
        "👤  <b>پروفایل</b>\n<i>حساب شما در یک نگاه</i>\n━━━━━━━━━━━━━━━━━━\n<b>{name}</b>\n<blockquote>🆔  <code>{uid}</code>\n🌐  {username}\n🗣  {language}</blockquote>\n🏅  <b>{rank}</b>  ·  {level}\n{progress}  {percent}%\n👥  دوستان   <b>{referrals}</b>\n🪙  بای‌کوین  <b>{points}</b>\n📅  عضو از  {joined}\n━━━━━━━━━━━━━━━━━━",
    ),
    ("level", "Level {level}", "سطح {level}"),
    ("rank_1", "🥉 Rookie", "🥉 تازه‌کار"),
    ("rank_2", "🥈 Regular", "🥈 فعال"),
    ("rank_3", "🥇 Pro", "🥇 حرفه‌ای"),
    ("rank_4", "💎 Elite", "💎 نخبه"),
    ("rank_5", "👑 Legend", "👑 اسطوره"),
    (
        "invite",
        "🎁 <b>Invite friends</b>\n\nShare your personal link:\n{link}\n\nFriends invited: <b>{referrals}</b>\n⭐ Points earned: <b>{points}</b> (10 points per valid invite)",
        "🎁 <b>دعوت دوستان</b>\n\nلینک اختصاصی شما:\n{link}\n\nدوستان دعوت‌شده: <b>{referrals}</b>\n⭐ امتیاز کسب‌شده: <b>{points}</b> (برای هر دعوت معتبر ۱۰ امتیاز)",
    ),
    (
        "points",
        "🪙  <b>BUY COIN WALLET</b>\n<i>Earn · transfer · track</i>\n━━━━━━━━━━━━━━━━━━\n<blockquote>💰  <b>{points}</b>\nBuy Coin available</blockquote>",
        "🪙  <b>کیف پول بای‌کوین</b>\n<i>کسب · انتقال · پیگیری</i>\n━━━━━━━━━━━━━━━━━━\n<blockquote>💰  <b>{points}</b>\nبای‌کوین در دسترس</blockquote>",
    ),
    ("activity_title", "📜  <b>RECENT ACTIVITY</b>", "📜  <b>تراکنش‌های اخیر</b>"),
    (
        "activity_empty",
        "No activity yet — invite a friend to start earning.",
        "هنوز تراکنشی نیست — با دعوت یک دوست شروع کنید.",
    ),
    (
        "wallet_tip",
        "💡  Invite a friend → <b>+{per}</b> Buy Coin each",
        "💡  دوست خود را دعوت کنید → برای هر نفر <b>+{per}</b> بای‌کوین",
    ),
    ("menu_crypto", "💳 TOP UP", "💳 شارژ کیف پول"),
    (
        "crypto_title",
        "💳  <b>CRYPTO TOP-UP</b>\n<i>Pay in crypto · credited automatically</i>\n━━━━━━━━━━━━━━━━━━\n<blockquote>🔒  A fresh deposit address for every invoice\n⏱  Invoice stays valid for 60 minutes\n🪙  Rate: {rate} Buy Coin per 1 USD\n✅  Credited only after the network confirms</blockquote>\n💠  <i>Choose an amount:</i>",
        "💳  <b>شارژ با کریپتو</b>\n<i>پرداخت با کریپتو · شارژ خودکار</i>\n━━━━━━━━━━━━━━━━━━\n<blockquote>🔒  برای هر فاکتور آدرس واریز تازه ساخته می‌شود\n⏱  فاکتور ۶۰ دقیقه معتبر است\n🪙  نرخ: {rate} بای‌کوین برای هر ۱ دالر\n✅  شارژ فقط بعد از تأیید شبکه</blockquote>\n💠  <i>یک مبلغ انتخاب کنید:</i>",
    ),
    (
        "crypto_unavailable",
        "💳 <b>CRYPTO TOP-UP</b>\n━━━━━━━━━━━━━━━━━━\n⏳ Crypto payments are not available right now.\nUse another top-up method or contact support.",
        "💳 <b>شارژ با کریپتو</b>\n━━━━━━━━━━━━━━━━━━\n⏳ پرداخت کریپتو فعلاً فعال نیست.\nاز روش دیگر شارژ کنید یا با پشتیبانی تماس بگیرید.",
    ),
    (
        "crypto_invoice",
        "🧾  <b>DEPOSIT INVOICE</b>\n<i>Send the exact amount shown</i>\n━━━━━━━━━━━━━━━━━━\n<b>AMOUNT</b>\n<code>{amount} {asset}</code>\n<b>ADDRESS</b>\n<code>{address}</code>\n━━━━━━━━━━━━━━━━━━\n💰  Credit: <b>{points}</b> Buy Coin\n🕒  Expires: {expires}\n🆔  <code>{reference}</code>\n━━━━━━━━━━━━━━━━━━\n⚠️  <i>Send only {asset} on its own network. A different coin or network can be lost for good.</i>",
        "🧾  <b>فاکتور واریز</b>\n<i>دقیقاً همان مبلغ را بفرستید</i>\n━━━━━━━━━━━━━━━━━━\n<b>مبلغ</b>\n<code>{amount} {asset}</code>\n<b>آدرس</b>\n<code>{address}</code>\n━━━━━━━━━━━━━━━━━━\n💰  شارژ: <b>{points}</b> بای‌کوین\n🕒  انقضا: {expires}\n🆔  <code>{reference}</code>\n━━━━━━━━━━━━━━━━━━\n⚠️  <i>فقط {asset} را روی شبکهٔ خودش بفرستید. ارز یا شبکهٔ دیگر ممکن است برای همیشه از دست برود.</i>",
    ),
    ("crypto_copy_address", "📋 COPY ADDRESS", "📋 کاپی آدرس"),
    ("crypto_check_btn", "🔎 CHECK PAYMENT", "🔎 بررسی پرداخت"),
    (
        "crypto_waiting",
        "⏳ <b>Waiting for the payment</b>\nThe network has not reported your transfer yet. Send the exact amount, then check again in a minute.",
        "⏳ <b>در انتظار پرداخت</b>\nشبکه هنوز انتقال شما را گزارش نکرده است. مبلغ دقیق را بفرستید و یک دقیقه بعد دوباره بررسی کنید.",
    ),
    (
        "crypto_credited",
        "✅ <b>DEPOSIT CREDITED</b>\n━━━━━━━━━━━━━━━━━━\n🪙  <b>+{points}</b> Buy Coin added\n💰  New balance: <b>{balance}</b>",
        "✅ <b>واریز شارژ شد</b>\n━━━━━━━━━━━━━━━━━━\n🪙  <b>+{points}</b> بای‌کوین اضافه شد\n💰  موجودی جدید: <b>{balance}</b>",
    ),
    (
        "crypto_already_credited",
        "✅ This deposit is already credited.\n💰 Balance: <b>{balance}</b>",
        "✅ این واریز قبلاً شارژ شده است.\n💰 موجودی: <b>{balance}</b>",
    ),
    (
        "crypto_underpaid",
        "⚠️ <b>PARTIAL PAYMENT</b>\nThe received amount is less than the invoice amount, so nothing was credited.\nContact support with reference <code>{reference}</code>.",
        "⚠️ <b>پرداخت ناقص</b>\nمبلغ دریافتی کمتر از مبلغ فاکتور بود، بنابراین چیزی شارژ نشد.\nبا شمارهٔ فاکتور <code>{reference}</code> با پشتیبانی تماس بگیرید.",
    ),
    (
        "crypto_expired",
        "⌛ This invoice is expired or unknown.\nCreate a new one from the wallet.",
        "⌛ این فاکتور منقضی یا ناشناس است.\nاز کیف پول فاکتور تازه بسازید.",
    ),
    (
        "crypto_failed",
        "❌ <b>Payment failed</b>\nThe provider reported this payment as failed. Create a new invoice.",
        "❌ <b>پرداخت ناموفق</b>\nارائه‌دهنده این پرداخت را ناموفق گزارش کرد. فاکتور تازه بسازید.",
    ),
    (
        "crypto_cooldown",
        "⏳ Please wait {seconds} more seconds before creating another invoice.",
        "⏳ برای ساخت فاکتور بعدی {seconds} ثانیه صبر کنید.",
    ),
    (
        "crypto_open_limit",
        "⏳ You already have {count} open invoices. Pay one or wait until it expires.",
        "⏳ شما {count} فاکتور باز دارید. یکی را پرداخت کنید یا تا انقضای آن صبر کنید.",
    ),
    (
        "crypto_create_failed",
        "❌ Could not create the invoice. Please try again later.",
        "❌ ساخت فاکتور ممکن نشد. لطفاً بعداً دوباره تلاش کنید.",
    ),
    ("copy", "Copy", "کاپی"),
    (
        "send_points_prompt",
        "🔁 <b>Transfer Buy Coin</b>\n\nSend the recipient Telegram ID:",
        "🔁 <b>انتقال بای‌کوین</b>\n\nآی‌دی عددی تلگرام گیرنده را بفرستید:",
    ),
    (
        "send_points_amount",
        "Recipient: <code>{uid}</code>\nYour Buy Coin balance: <b>{points}</b>\n\nNow send the whole number of points to transfer, or /cancel.",
        "گیرنده: <code>{uid}</code>\nموجودی بای‌کوین شما: <b>{points}</b>\n\nحالا تعداد امتیاز صحیح را بفرستید، یا /cancel.",
    ),
    (
        "send_points_success",
        "✅ Transferred <b>{amount}</b> Buy Coin to <code>{uid}</code>.",
        "✅ تعداد <b>{amount}</b> بای‌کوین به <code>{uid}</code> انتقال یافت.",
    ),
    (
        "send_points_failed",
        "❌ Transfer failed. Check the recipient ID and your balance, then try again.",
        "❌ انتقال انجام نشد. آی‌دی گیرنده و موجودی خود را بررسی کنید.",
    ),
    (
        "new_referral",
        "🎉 <b>{name}</b> joined using your invite link!",
        "🎉 <b>{name}</b> با لینک دعوت شما عضو شد!",
    ),
    (
        "support",
        "💬 Need help? Tap the button below to contact support.",
        "💬 به کمک نیاز دارید؟ روی دکمهٔ زیر بزنید تا با پشتیبانی در ارتباط باشید.",
    ),
    (
        "about",
        "📢 Follow our official channel for news and updates.",
        "📢 برای دریافت اخبار و اطلاعیه‌ها کانال رسمی ما را دنبال کنید.",
    ),
    ("open_link", "Open", "باز کردن"),
    (
        "not_configured",
        "This section is not configured yet.",
        "این بخش هنوز تنظیم نشده است.",
    ),
    (
        "join_required",
        "⚠️  <b>Join our channel(s) first to use the bot!</b>\nClick the button below, join, then press <b>I Joined ✅</b>.",
        "⚠️  <b>برای استفاده از ربات ابتدا در کانال(ها) عضو شوید!</b>\nروی دکمهٔ زیر بزنید، عضو شوید و سپس <b>عضو شدم ✅</b> را بزنید.",
    ),
    ("verify", "✅ I Joined — Check Now", "✅ عضو شدم — بررسی کنید"),
    (
        "verify_failed",
        "❌ You have not joined all required channels yet.",
        "❌ هنوز در همهٔ کانال‌های لازم عضو نشده‌اید.",
    ),
    ("verify_ok", "✅ Verified. Thank you!", "✅ تأیید شد. متشکریم!"),
    (
        "banned",
        "🚫 You are not allowed to use this bot.",
        "🚫 شما اجازهٔ استفاده از این ربات را ندارید.",
    ),
    (
        "callback_rate_limited",
        "⏳ Too many taps. Please wait a few seconds and try again.",
        "⏳ کلیک‌های زیاد. لطفاً چند ثانیه صبر کنید و دوباره تلاش کنید.",
    ),
    (
        "message_rate_limited",
        "⏳ Too many messages. Please wait a few seconds and try again.",
        "⏳ پیام‌های زیاد. لطفاً چند ثانیه صبر کنید و دوباره تلاش کنید.",
    ),
    (
        "maintenance",
        "🛠 The bot is under maintenance. Please try again later.",
        "🛠 ربات در حال بروزرسانی است. لطفاً بعداً دوباره تلاش کنید.",
    ),
    (
        "help",
        "Use the menu buttons below. Send /start to show the menu again.",
        "از دکمه‌های منوی پایین استفاده کنید. برای نمایش دوبارهٔ منو /start را بفرستید.",
    ),
    (
        "unknown",
        "Please use the menu buttons below.",
        "لطفاً از دکمه‌های منوی پایین استفاده کنید.",
    ),
    ("cancelled", "Cancelled.", "لغو شد."),
    (
        "no_numbers",
        "No numbers are available right now. Please try again later.",
        "فعلاً شماره‌ای موجود نیست. لطفاً بعداً دوباره تلاش کنید.",
    ),
    (
        "choose_number_service",
        "🛡  <b>Select a service:</b>",
        "🛡  <b>یک سرویس را انتخاب کنید:</b>",
    ),
    (
        "choose_number_country",
        "🌍  <b>Select a Country for {service}</b>",
        "🌍  <b>کشور را برای {service} انتخاب کنید</b>",
    ),
    (
        "confirm_get_number",
        "🌍 Country: <b>{country}</b>\nPress the button below to get up to two numbers.",
        "🌍 کشور: <b>{country}</b>\nبرای دریافت تا دو شماره، دکمهٔ زیر را بزنید.",
    ),
    ("get_number_button", "📲 Get number", "📲 دریافت شماره"),
    (
        "number_cooldown",
        "⏳ Please wait {seconds} second(s) before requesting another number.",
        "⏳ لطفاً برای درخواست شمارهٔ بعدی {seconds} ثانیه صبر کنید.",
    ),
    (
        "number_added",
        "Number added to your session:\nService: <b>{service}</b>\nCountry: <b>{country}</b>\nNumber: <code>{number}</code>\n\nWaiting for the OTP from the provider. It will be sent here when received.",
        "شماره برای شما ثبت شد:\nسرویس: <b>{service}</b>\nکشور: <b>{country}</b>\nشماره: <code>{number}</code>\n\nمنتظر کد تأیید از ارائه‌دهنده باشید؛ پس از دریافت، همین‌جا فرستاده می‌شود.",
    ),
    (
        "sessions_title",
        "📋  <b>YOUR NUMBERS</b>\n<i>Newest first · tap a button below to copy</i>\n━━━━━━━━━━━━━━━━━━",
        "📋  <b>شماره‌های شما</b>\n<i>جدیدترین اول · برای کاپی روی دکمه بزنید</i>\n━━━━━━━━━━━━━━━━━━",
    ),
    (
        "sessions_empty",
        "No numbers yet — tap 📲 Get Number to start.",
        "هنوز شماره‌ای ندارید — روی 📲 دریافت شماره بزنید.",
    ),
    (
        "session_item",
        "{flag}  <b>{service}</b>  ·  {country}\n<code>{number}</code>\n{otp_line}\n<i>🕒  {created}</i>",
        "{flag}  <b>{service}</b>  ·  {country}\n<code>{number}</code>\n{otp_line}\n<i>🕒  {created}</i>",
    ),
    (
        "assigned_title",
        "Your numbers are ready",
        "شماره‌های شما آماده است",
    ),
    (
        "assigned_count",
        "{count} number(s) · {service}",
        "{count} شماره · {service}",
    ),
    ("assigned_waiting", "⏳  WAITING OTP…", "⏳  در انتظار کد…"),
    (
        "assigned_footer",
        "<i>💠 Keep this chat open — the code appears here automatically.</i>",
        "<i>💠 این چت را باز نگه دارید — کد به‌محض رسیدن همین‌جا نمایش داده می‌شود.</i>",
    ),
    ("assigned_change", "🔄  NEW NUMBERS (10s)", "🔄  شماره‌های جدید (۱۰ ثانیه)"),
    (
        "assigned_expiry",
        "⏳  Numbers return to stock automatically after about {minutes} min.",
        "⏳  شماره‌ها پس از حدود {minutes} دقیقه به‌صورت خودکار آزاد می‌شوند.",
    ),
    ("assigned_release", "♻️  RELEASE", "♻️  آزادسازی"),
    (
        "assigned_released",
        "Number released back to stock.",
        "شماره آزاد شد و به موجودی برگشت.",
    ),
    (
        "assigned_released_all",
        "♻️  All your numbers are released. Tap 📲 Get Number for a new one.",
        "♻️  همهٔ شماره‌های شما آزاد شد. برای دریافت شمارهٔ جدید روی 📲 دریافت شماره بزنید.",
    ),
    (
        "assigned_release_missing",
        "That number is not assigned to you anymore.",
        "این شماره دیگر به شما اختصاص داده نشده است.",
    ),
    ("assigned_back_countries", "⬅️  COUNTRIES", "⬅️  کشورها"),
    ("assigned_back_services", "⬅️  SERVICES", "⬅️  سرویس‌ها"),
    ("assigned_otp_channel", "CHANNEL", "کانال"),
    ("assigned_bot", "BOT", "ربات"),
];

static TABLE: Lazy<HashMap<&'static str, (&'static str, &'static str)>> = Lazy::new(|| {
    let mut map = HashMap::new();
    for (key, en, dr) in STRINGS {
        map.insert(*key, (*en, *dr));
    }
    map
});

/// menu key -> { "en": label, "dr": label }
static OVERRIDES: Lazy<RwLock<HashMap<String, HashMap<String, String>>>> =
    Lazy::new(|| RwLock::new(HashMap::new()));

pub const MENU_KEYS: &[&str] = &[
    "menu_profile",
    "menu_invite",
    "menu_support",
    "menu_about",
    "menu_language",
    "menu_numbers",
    "menu_sessions",
    "menu_points",
    "menu_crypto",
    "menu_wallet_back",
    "menu_send_points",
    "menu_daily_points",
    "menu_admin",
    "menu_search",
    "menu_traffic",
    "menu_2fa",
    "menu_refer",
    "menu_withdraw",
];

pub fn norm_lang(lang: Option<&str>) -> &'static str {
    match lang {
        Some("dr") => "dr",
        Some("en") => "en",
        _ => DEFAULT_LANG,
    }
}

pub fn t(lang: Option<&str>, key: &str) -> String {
    let lang = norm_lang(lang);
    if let Some(value) = OVERRIDES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .and_then(|m| m.get(lang))
    {
        if !value.is_empty() {
            return value.clone();
        }
    }
    TABLE
        .get(key)
        .map(|(en, dr)| if lang == "dr" { *dr } else { *en })
        .unwrap_or(key)
        .to_string()
}

pub fn t_all(key: &str) -> String {
    LANGUAGE_NAMES
        .iter()
        .map(|(code, _)| t(Some(code), key))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Replace `{placeholder}` tokens in a template.
pub fn fill(template: &str, vars: &[(&str, String)]) -> String {
    let mut out = template.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

pub fn lang_display(lang: Option<&str>) -> String {
    let code = norm_lang(lang);
    LANGUAGE_NAMES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, name)| name.to_string())
        .unwrap_or_else(|| code.to_string())
}

pub fn apply_button_customizations(value: &Value) {
    let mut store = OVERRIDES.write().unwrap_or_else(|e| e.into_inner());
    store.clear();
    let Some(obj) = value.as_object() else {
        return;
    };
    for (key, item) in obj {
        if !MENU_KEYS.contains(&key.as_str()) {
            continue;
        }
        let Some(fields) = item.as_object() else {
            continue;
        };
        let mut entry = HashMap::new();
        for lang in ["en", "dr"] {
            if let Some(text) = fields.get(lang).and_then(|v| v.as_str()) {
                entry.insert(lang.to_string(), text.chars().take(50).collect());
            }
        }
        store.insert(key.clone(), entry);
    }
}

/// Reply-keyboard routing: button text (in any language) -> menu key.
pub fn menu_key_for_text(text: &str) -> Option<String> {
    let text = text.trim();
    for key in MENU_KEYS {
        for (code, _) in LANGUAGE_NAMES {
            let label = t(Some(code), key);
            if label.trim() == text {
                return Some((*key).to_string());
            }
        }
    }
    // Accept the label without its leading emoji (icon-only button presses).
    // Telegram also lower/uppercases labels in some clients, so compare loosely.
    let bare = crate::emoji::strip_leading_emoji(text).to_lowercase();
    for key in MENU_KEYS {
        for (code, _) in LANGUAGE_NAMES {
            let label = crate::emoji::strip_leading_emoji(&t(Some(code), key)).to_lowercase();
            if !label.is_empty() && label == bare {
                return Some((*key).to_string());
            }
        }
    }
    None
}
