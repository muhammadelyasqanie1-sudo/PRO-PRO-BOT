"""User-facing strings. Add a new language by adding another dict to STRINGS."""
from __future__ import annotations

DEFAULT_LANG = "en"

LANGUAGE_NAMES = {"en": "🇺🇸 English", "dr": "🇦🇫 دری", "ps": "🇦🇫 پښتو", "ru": "🇷🇺 Русский"}

STRINGS: dict[str, dict[str, str]] = {
    "en": {
        "choose_lang": "Please choose your language:",
        "lang_changed": "✅ Language updated.",
        "welcome": "┏━━━━━━━━━━━━━━┓\n      📊 <b>NUMBER BOT</b>\n┗━━━━━━━━━━━━━━┛\n👋 <b>{name}</b>, welcome to Number &amp; OTP Service!\n──────────────\n🚀 Fast delivery\n🌐 Secure numbers\n🔐 Change anytime\n──────────────\n✅ Choose an option below\nto continue using the bot.\n──────────────\n💎 Premium OTP Service",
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
        "menu_admin": "🛠 Admin Panel",
        "menu_search": "🔎 Search Number",
        "menu_traffic": "🚦 TRAFFIC",
        "menu_2fa": "🧪 Wu Checker",
        "menu_refer": "🤝 Refer",
        "menu_withdraw": "💸 Withdraw",
        "refer_card": "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>REFER &amp; EARN</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>YOUR LINK:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>TOTAL REFERS:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>PER REFER:</b> {per} Buy Coin\n━━━━━━━━━━━━━━━━━━",
        "copy_link": "COPY LINK",
        "close": "CLOSE",
        "traffic_title": "📊 <b>TRAFFIC</b>\n━━━━━━━━━━━━━━━━━━",
        "traffic_footer": "━━━━━━━━━━━━━━━━━━\n📦 Total available: <b>{total}</b>",
        "twofa_soon": "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ This feature is coming soon.",
        "withdraw_note": "💸 <b>WITHDRAWAL</b>\n⚠️ Withdrawals are currently disabled. Please try again later.\n🪙 Buy Coin are in-bot points for now.",
        "profile": (
            "👤 <b>Your profile</b>\n\n"
            "🆔 ID: <code>{uid}</code>\n"
            "🏷 Name: {name}\n"
            "🌐 Username: {username}\n"
            "🗣 Language: {language}\n"
            "👥 Friends invited: <b>{referrals}</b>\n"
            "⭐ Points: <b>{points}</b>\n"
            "📅 Joined: {joined}"
        ),
        "invite": "🎁 <b>Invite friends</b>\n\nShare your personal link:\n{link}\n\nFriends invited: <b>{referrals}</b>\n⭐ Points earned: <b>{points}</b> (10 points per valid invite)",
        "points": "🪙 <b>Buy Coin wallet</b>\n\nBalance: <b>{points}</b> points.\nYou earn 10 points for each valid new user invited.",
        "send_points_prompt": "🔁 <b>Transfer Buy Coin</b>\n\nSend the recipient Telegram ID:",
        "send_points_amount": "Recipient: <code>{uid}</code>\nYour Buy Coin balance: <b>{points}</b>\n\nNow send the whole number of points to transfer, or /cancel.",
        "send_points_success": "✅ Transferred <b>{amount}</b> Buy Coin to <code>{uid}</code>.",
        "send_points_failed": "❌ Transfer failed. Check the recipient ID and your balance, then try again.",
        "new_referral": "🎉 <b>{name}</b> joined using your invite link!",
        "support": "💬 Need help? Tap the button below to contact support.",
        "about": "📢 Follow our official channel for news and updates.",
        "open_link": "🔗 Open",
        "not_configured": "🔧 This section is not configured yet.",
        "join_required": "To use this bot, please join the channel(s) below, then press <b>Verify</b>.",
        "verify": "✅ Verify",
        "verify_failed": "❌ You have not joined all required channels yet.",
        "verify_ok": "✅ Verified. Thank you!",
        "banned": "🚫 You are not allowed to use this bot.",
        "maintenance": "🛠 The bot is under maintenance. Please try again later.",
        "help": "🧭 Use the menu buttons below. Send /start to show the menu again.",
        "unknown": "🤖 Please use the menu buttons below.",
        "cancelled": "❎ Cancelled.",
        "no_numbers": "😕 No numbers are available right now. Please try again later.",
        "choose_number_service": "📍 Select a service:",
        "choose_number_country": "🌍 Service: <b>{service}</b>\nChoose a country:",
        "confirm_get_number": "🌍 Country: <b>{country}</b>\nPress the button below to get up to two numbers.",
        "get_number_button": "📲 Get number",
        "number_cooldown": "⏳ Please wait {seconds} second(s) before requesting another number.",
        "number_added": "Number added to your session:\nService: <b>{service}</b>\nCountry: <b>{country}</b>\nNumber: <code>{number}</code>\n\nWaiting for the OTP from the provider. It will be sent here when received.",
        "sessions_title": "📋 <b>Your numbers & recent OTPs</b>",
        "sessions_empty": "📭 You have no assigned numbers yet. Choose GET NUMBER to start.",
        "session_item": "📱 <b>{service}</b> · {country}\nNumber: <code>{number}</code>\nAssigned: {created}\n{otp_line}",
    },
    "dr": {
        "choose_lang": "لطفاً زبان خود را انتخاب کنید:",
        "lang_changed": "✅ زبان تغییر کرد.",
        "welcome": "┏━━━━━━━━━━━━━━┓\n      📊 <b>NUMBER BOT</b>\n┗━━━━━━━━━━━━━━┛\n👋 <b>{name}</b>، به سرویس شماره و OTP خوش آمدید!\n──────────────\n🚀 تحویل سریع\n🌐 شماره‌های امن\n🔐 تغییر هر زمان\n──────────────\n✅ برای ادامه، یکی از گزینه‌های\nزیر را انتخاب کنید.\n──────────────\n💎 سرویس پریمیوم OTP",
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
        "menu_admin": "🛠 Admin Panel",
        "menu_search": "🔎 جستجوی شماره",
        "menu_traffic": "🚦 TRAFFIC",
        "menu_2fa": "🧪 بررسی Wu",
        "menu_refer": "🤝 معرفی",
        "menu_withdraw": "💸 برداشت",
        "refer_card": "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>دعوت و درآمد</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>لینک شما:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>مجموع دعوت‌ها:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>هر دعوت:</b> {per} بای‌کوین\n━━━━━━━━━━━━━━━━━━",
        "copy_link": "کاپی لینک",
        "close": "بستن",
        "traffic_title": "📊 <b>ترافیک</b>\n━━━━━━━━━━━━━━━━━━",
        "traffic_footer": "━━━━━━━━━━━━━━━━━━\n📦 مجموع موجود: <b>{total}</b>",
        "twofa_soon": "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ این بخش به‌زودی فعال می‌شود.",
        "withdraw_note": "💸 <b>برداشت</b>\n⚠️ برداشت در حال حاضر غیرفعال است. لطفاً بعداً دوباره تلاش کنید.\n🪙 فعلاً بای‌کوین امتیاز داخل ربات است.",
        "profile": (
            "👤 <b>پروفایل شما</b>\n\n"
            "🆔 آی‌دی: <code>{uid}</code>\n"
            "🏷 نام: {name}\n"
            "🌐 نام کاربری: {username}\n"
            "🗣 زبان: {language}\n"
            "👥 دوستان دعوت‌شده: <b>{referrals}</b>\n"
            "⭐ امتیازها: <b>{points}</b>\n"
            "📅 تاریخ عضویت: {joined}"
        ),
        "invite": "🎁 <b>دعوت دوستان</b>\n\nلینک اختصاصی شما:\n{link}\n\nدوستان دعوت‌شده: <b>{referrals}</b>\n⭐ امتیاز کسب‌شده: <b>{points}</b> (برای هر دعوت معتبر ۱۰ امتیاز)",
        "points": "🪙 <b>کیف پول بای‌کوین (Buy Coin)</b>\n\nموجودی: <b>{points}</b> امتیاز.\nبرای هر کاربر جدیدی که با لینک شما عضو شود، ۱۰ امتیاز می‌گیرید.",
        "send_points_prompt": "🔁 <b>انتقال بای‌کوین</b>\n\nآی‌دی عددی تلگرام گیرنده را بفرستید:",
        "send_points_amount": "گیرنده: <code>{uid}</code>\nموجودی بای‌کوین شما: <b>{points}</b>\n\nحالا تعداد امتیاز صحیح را بفرستید، یا /cancel.",
        "send_points_success": "✅ تعداد <b>{amount}</b> بای‌کوین به <code>{uid}</code> انتقال یافت.",
        "send_points_failed": "❌ انتقال انجام نشد. آی‌دی گیرنده و موجودی خود را بررسی کنید.",
        "new_referral": "🎉 <b>{name}</b> با لینک دعوت شما عضو شد!",
        "support": "💬 به کمک نیاز دارید؟ روی دکمهٔ زیر بزنید تا با پشتیبانی در ارتباط باشید.",
        "about": "📢 برای دریافت اخبار و اطلاعیه‌ها کانال رسمی ما را دنبال کنید.",
        "open_link": "🔗 باز کردن",
        "not_configured": "🔧 این بخش هنوز تنظیم نشده است.",
        "join_required": "برای استفاده از ربات، لطفاً در کانال(های) زیر عضو شوید و سپس <b>تأیید</b> را بزنید.",
        "verify": "✅ تأیید عضویت",
        "verify_failed": "❌ هنوز در همهٔ کانال‌های لازم عضو نشده‌اید.",
        "verify_ok": "✅ تأیید شد. متشکریم!",
        "banned": "🚫 شما اجازهٔ استفاده از این ربات را ندارید.",
        "maintenance": "🛠 ربات در حال بروزرسانی است. لطفاً بعداً دوباره تلاش کنید.",
        "help": "🧭 از دکمه‌های منوی پایین استفاده کنید. برای نمایش دوبارهٔ منو /start را بفرستید.",
        "unknown": "🤖 لطفاً از دکمه‌های منوی پایین استفاده کنید.",
        "cancelled": "❎ لغو شد.",
        "no_numbers": "😕 فعلاً شماره‌ای موجود نیست. لطفاً بعداً دوباره تلاش کنید.",
        "choose_number_service": "📍 یک سرویس را انتخاب کنید:",
        "choose_number_country": "🌍 سرویس: <b>{service}</b>\nکشور را انتخاب کنید:",
        "confirm_get_number": "🌍 کشور: <b>{country}</b>\nبرای دریافت تا دو شماره، دکمهٔ زیر را بزنید.",
        "get_number_button": "📲 دریافت شماره",
        "number_cooldown": "⏳ لطفاً برای درخواست شمارهٔ بعدی {seconds} ثانیه صبر کنید.",
        "number_added": "شماره برای شما ثبت شد:\nسرویس: <b>{service}</b>\nکشور: <b>{country}</b>\nشماره: <code>{number}</code>\n\nمنتظر کد تأیید از ارائه‌دهنده باشید؛ پس از دریافت، همین‌جا فرستاده می‌شود.",
        "sessions_title": "📋 <b>شماره‌های شما و کدهای تأیید اخیر</b>",
        "sessions_empty": "📭 هنوز شماره‌ای به شما اختصاص نیافته است. برای شروع روی GET NUMBER بزنید.",
        "session_item": "📱 <b>{service}</b> · {country}\nشماره: <code>{number}</code>\nتاریخ دریافت: {created}\n{otp_line}",
    },
    "ps": {
        "choose_lang": "مهرباني وکئ خپله ژبه وټاکئ:",
        "lang_changed": "✅ ژبه بدله شوه.",
        "welcome": "┏━━━━━━━━━━━━━━┓\n      📊 <b>NUMBER BOT</b>\n┗━━━━━━━━━━━━━━┛\n👋 <b>{name}</b>، شمېره او OTP خدمت ته ښه راغلاست!\n──────────────\n🚀 ژر رسول\n🌐 خوندي شمېرې\n🔐 هر وخت بدلول\n──────────────\n✅ دوام ورکولو لپاره یو\nلاندې انتخاب وټاکئ.\n──────────────\n💎 پریمیم OTP خدمت",
        "menu_profile": "👤 پروفایل",
        "menu_invite": "🎁 ملګري بلل",
        "menu_support": "❓ مرسته",
        "menu_about": "📢 رسمي چینل",
        "menu_language": "🌐 ژبه",
        "menu_numbers": "📲 شمېره اخیستل",
        "menu_sessions": "📋 زما تاریخچه",
        "menu_points": "🪙 بای‌کوین",
        "menu_wallet_back": "⬅️ اصلي مینو",
        "wallet_back_message": "🏠 تاسو اصلي مینو ته راستون شو.",
        "daily_claim_success": "🎉 ورځینۍ جایزه ترلاسه شوه! +۱۵ بای‌کوین. ستاسو بیلانس: <b>{balance}</b>",
        "daily_claim_used": "⏳ تاسو د نن ورځې جایزه دمخه اخیستې ده. بیلانس: <b>{balance}</b>",
        "menu_send_points": "🔁 بای‌کوین لېږل",
        "menu_daily_points": "🎁 ورځیني بای‌کوین",
        "menu_admin": "🛠 Admin Panel",
        "menu_search": "🔎 شمېره لټون",
        "menu_traffic": "🚦 TRAFFIC",
        "menu_2fa": "🧪 Wu کتنه",
        "menu_refer": "🤝 معرفي",
        "menu_withdraw": "💸 ایستل",
        "refer_card": "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>بلل او عاید</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>ستاسو لینک:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>ټولې بلنې:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>هره بلنه:</b> {per} بای‌کوین\n━━━━━━━━━━━━━━━━━━",
        "copy_link": "لینک کاپي",
        "close": "بندول",
        "traffic_title": "📊 <b>ټرافیک</b>\n━━━━━━━━━━━━━━━━━━",
        "traffic_footer": "━━━━━━━━━━━━━━━━━━\n📦 ټول موجود: <b>{total}</b>",
        "twofa_soon": "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ دا برخه ډېر ژر فعالېږي.",
        "withdraw_note": "💸 <b>ایستل</b>\n⚠️ ایستل اوس مهال غیر فعال دي. مهرباني وکئ وروسته بیا هڅه وکړئ.\n🪙 بای‌کوین د اوس لپاره د ربات داخلي ټکي دي.",
        "profile": (
            "👤 <b>ستاسو پروفایل</b>\n\n"
            "🆔 آی‌دی: <code>{uid}</code>\n"
            "🏷 نوم: {name}\n"
            "🌐 کارن نوم: {username}\n"
            "🗣 ژبه: {language}\n"
            "👥 بلل شوي ملګري: <b>{referrals}</b>\n"
            "⭐ ټکي: <b>{points}</b>\n"
            "📅 د غړیتوب نېټه: {joined}"
        ),
        "invite": "🎁 <b>ملګري بلل</b>\n\nستاسو شخصي لینک:\n{link}\n\nبلل شوي ملګري: <b>{referrals}</b>\n⭐ ترلاسه شوي ټکي: <b>{points}</b> (د هرې سمې بلنې لپاره ۱۰ ټکي)",
        "points": "🪙 <b>د بای‌کوین بټوې</b>\n\nموجودي: <b>{points}</b> ټکي.\nد هر نوي کارونکي چې ستاسو لینک سره غړی شي، ۱۰ ټکي ترلاسه کوئ.",
        "send_points_prompt": "🔁 <b>بای‌کوین لېږل</b>\n\nد ترلاسه کوونکي د تلگرام عددي آی‌دی ولیږئ:",
        "send_points_amount": "ترلاسه کوونکی: <code>{uid}</code>\nستاسو د بای‌کوین موجودي: <b>{points}</b>\n\nاوس د لېږلو لپاره بشپړ عدد ولیږئ، یا /cancel.",
        "send_points_success": "✅ <b>{amount}</b> بای‌کوین <code>{uid}</code> ته ولېږل شول.",
        "send_points_failed": "❌ لېږل ناکام شول. د ترلاسه کوونکي آی‌دی او خپل موجودي وګورئ.",
        "new_referral": "🎉 <b>{name}</b> ستاسو د بلنې لینک سره غړی شو!",
        "support": "💬 مرستې ته اړتیا لرئ؟ لاندې تڼۍ کېکاږئ ترڅو له ملاتړ سره اړیکه ونیسئ.",
        "about": "📢 د خبرونو او تازه معلوماتو لپاره زموږ رسمي چینل تعقیب کړئ.",
        "open_link": "🔗 خلاصول",
        "not_configured": "🔧 دا برخه تر اوسه تنظیم شوې نه ده.",
        "join_required": "د ربات د کارولو لپاره، مهرباني وکئ په لاندې چینل(ونو) کې غړی شئ او بیا <b>تصدیق</b> تڼۍ کېکاږئ.",
        "verify": "✅ تصدیق",
        "verify_failed": "❌ تاسو تر اوسه په ټولو اړینو چینلونو کې غړي نه یاست.",
        "verify_ok": "✅ تصدیق شو. مننه!",
        "banned": "🚫 تاسو د دې ربات د کارولو اجازه نلرئ.",
        "maintenance": "🛠 ربات په تازه کې دی. مهرباني وکئ وروسته بیا هڅه وکړئ.",
        "help": "🧭 له لاندې مینو تڼیو کار واخلئ. د مینو د بیا ښودلو لپاره /start ولیږئ.",
        "unknown": "🤖 مهرباني وکئ له لاندې مینو تڼیو کار واخلئ.",
        "cancelled": "❎ لغوه شو.",
        "no_numbers": "😕 اوس مهال شمېره نه ده موجوده. مهرباني وکئ وروسته بیا هڅه وکړئ.",
        "choose_number_service": "📍 یو خدمت وټاکئ:",
        "choose_number_country": "🌍 خدمت: <b>{service}</b>\nیو هېواد وټاکئ:",
        "confirm_get_number": "🌍 هېواد: <b>{country}</b>\nد تر دوو شمېرو ترلاسه کولو لپاره لاندې تڼۍ کېکاږئ.",
        "get_number_button": "📲 شمېره ترلاسه کړه",
        "number_cooldown": "⏳ مهرباني وکئ د بلې شمېرې غوښتنې دمخه {seconds} ثانیې انتظار وکړئ.",
        "number_added": "شمېره ستاسو لپاره ثبت شوه:\nخدمت: <b>{service}</b>\nهېواد: <b>{country}</b>\nشمېره: <code>{number}</code>\n\nد چمتو کونکي له OTP کود انتظار وکړئ؛ ترلاسه کېدل سره همدلته لېږل کېږي.",
        "sessions_title": "📋 <b>ستاسو شمېرې او وروستي OTP کوډونه</b>",
        "sessions_empty": "📭 تر اوسه شمېره درته ځانګړې شوې نه ده. د پیل لپاره GET NUMBER کېکاږئ.",
        "session_item": "📱 <b>{service}</b> · {country}\nشمېره: <code>{number}</code>\nد ترلاسه نېټه: {created}\n{otp_line}",
    },
    "ru": {
        "choose_lang": "Пожалуйста, выберите язык:",
        "lang_changed": "✅ Язык обновлён.",
        "welcome": "┏━━━━━━━━━━━━━━┓\n      📊 <b>NUMBER BOT</b>\n┗━━━━━━━━━━━━━━┛\n👋 <b>{name}</b>, добро пожаловать в сервис номеров и OTP!\n──────────────\n🚀 Быстрая доставка\n🌐 Безопасные номера\n🔐 Смена в любое время\n──────────────\n✅ Выберите один из вариантов\nниже, чтобы продолжить.\n──────────────\n💎 Премиум OTP-сервис",
        "menu_profile": "👤 Профиль",
        "menu_invite": "🎁 Пригласить друзей",
        "menu_support": "❓ Помощь",
        "menu_about": "📢 Официальный канал",
        "menu_language": "🌐 Язык",
        "menu_numbers": "📲 Получить номер",
        "menu_sessions": "📋 Моя история",
        "menu_points": "🪙 Buy Coin",
        "menu_wallet_back": "⬅️ Главное меню",
        "wallet_back_message": "🏠 Вы вернулись в главное меню.",
        "daily_claim_success": "🎉 Ежедневная награда получена! +15 Buy Coin. Ваш баланс: <b>{balance}</b>",
        "daily_claim_used": "⏳ Вы уже получили награду на сегодня. Баланс: <b>{balance}</b>",
        "menu_send_points": "🔁 Перевести Buy Coin",
        "menu_daily_points": "🎁 Ежедневный Buy Coin",
        "menu_admin": "🛠 Admin Panel",
        "menu_search": "🔎 Поиск номера",
        "menu_traffic": "🚦 TRAFFIC",
        "menu_2fa": "🧪 Wu Checker",
        "menu_refer": "🤝 Реферал",
        "menu_withdraw": "💸 Вывод",
        "refer_card": "━━━━━━━━━━━━━━━━━━\n« 🎁 <b>ПРИГЛАШАЙ И ЗАРАБАТЫВАЙ</b> »\n━━━━━━━━━━━━━━━━━━\n🔗 <b>ВАША ССЫЛКА:</b>\n<code>{link}</code>\n━━━━━━━━━━━━━━━━━━\n👤 <b>ВСЕГО ПРИГЛАШЕНО:</b> {referrals}\n━━━━━━━━━━━━━━━━━━\n💎 <b>ЗА ПРИГЛАШЕНИЕ:</b> {per} Buy Coin\n━━━━━━━━━━━━━━━━━━",
        "copy_link": "КОПИРОВАТЬ ССЫЛКУ",
        "close": "ЗАКРЫТЬ",
        "traffic_title": "📊 <b>ТРАФИК</b>\n━━━━━━━━━━━━━━━━━━",
        "traffic_footer": "━━━━━━━━━━━━━━━━━━\n📦 Всего доступно: <b>{total}</b>",
        "twofa_soon": "🔐 <b>2FA ONLINE</b>\n━━━━━━━━━━━━━━━━━━\n⏳ Эта функция скоро появится.",
        "withdraw_note": "💸 <b>ВЫВОД</b>\n⚠️ Вывод в настоящее время отключён. Попробуйте позже.\n🪙 Buy Coin — это внутренние баллы бота.",
        "profile": (
            "👤 <b>Ваш профиль</b>\n\n"
            "🆔 ID: <code>{uid}</code>\n"
            "🏷 Имя: {name}\n"
            "🌐 Username: {username}\n"
            "🗣 Язык: {language}\n"
            "👥 Приглашено друзей: <b>{referrals}</b>\n"
            "⭐ Баллы: <b>{points}</b>\n"
            "📅 Дата регистрации: {joined}"
        ),
        "invite": "🎁 <b>Пригласить друзей</b>\n\nВаша персональная ссылка:\n{link}\n\nПриглашено друзей: <b>{referrals}</b>\n⭐ Заработано баллов: <b>{points}</b> (10 баллов за каждого нового участника)",
        "points": "🪙 <b>Кошелёк Buy Coin</b>\n\nБаланс: <b>{points}</b> баллов.\nВы получаете 10 баллов за каждого нового участника по вашей ссылке.",
        "send_points_prompt": "🔁 <b>Перевод Buy Coin</b>\n\nОтправьте числовой Telegram ID получателя:",
        "send_points_amount": "Получатель: <code>{uid}</code>\nВаш баланс Buy Coin: <b>{points}</b>\n\nТеперь отправьте целое число баллов для перевода, или /cancel.",
        "send_points_success": "✅ Переведено <b>{amount}</b> Buy Coin пользователю <code>{uid}</code>.",
        "send_points_failed": "❌ Перевод не выполнен. Проверьте ID получателя и свой баланс.",
        "new_referral": "🎉 <b>{name}</b> присоединился по вашей ссылке!",
        "support": "💬 Нужна помощь? Нажмите кнопку ниже, чтобы связаться с поддержкой.",
        "about": "📢 Подписывайтесь на наш официальный канал, чтобы быть в курсе новостей.",
        "open_link": "🔗 Открыть",
        "not_configured": "🔧 Этот раздел пока не настроен.",
        "join_required": "Чтобы пользоваться ботом, подпишитесь на канал(ы) ниже, затем нажмите <b>Проверить</b>.",
        "verify": "✅ Проверить",
        "verify_failed": "❌ Вы ещё не подписались на все нужные каналы.",
        "verify_ok": "✅ Проверено. Спасибо!",
        "banned": "🚫 Вам запрещено пользоваться этим ботом.",
        "maintenance": "🛠 Бот на обслуживании. Пожалуйста, попробуйте позже.",
        "help": "🧭 Используйте кнопки меню ниже. Отправьте /start, чтобы снова открыть меню.",
        "unknown": "🤖 Пожалуйста, используйте кнопки меню ниже.",
        "cancelled": "❎ Отменено.",
        "no_numbers": "😕 Сейчас нет доступных номеров. Пожалуйста, попробуйте позже.",
        "choose_number_service": "📍 Выберите сервис:",
        "choose_number_country": "🌍 Сервис: <b>{service}</b>\nВыберите страну:",
        "confirm_get_number": "🌍 Страна: <b>{country}</b>\nНажмите кнопку ниже, чтобы получить до двух номеров.",
        "get_number_button": "📲 Получить номер",
        "number_cooldown": "⏳ Подождите {seconds} сек. перед запросом следующего номера.",
        "number_added": "Номер закреплён за вами:\nСервис: <b>{service}</b>\nСтрана: <b>{country}</b>\nНомер: <code>{number}</code>\n\nОжидайте OTP-код от провайдера — он придёт сюда после доставки.",
        "sessions_title": "📋 <b>Ваши номера и недавние OTP</b>",
        "sessions_empty": "📭 Вам ещё не назначено ни одного номера. Начните с кнопки GET NUMBER.",
        "session_item": "📱 <b>{service}</b> · {country}\nНомер: <code>{number}</code>\nНазначен: {created}\n{otp_line}",
    },
}

# --- feature strings added by the production upgrade (rate limit, Stars, tickets, backup) ---
_FEATURE_STRINGS: dict[str, dict[str, str]] = {
    "en": {
        "rate_limited": "⏳ You are sending too fast. Please wait a few seconds and try again.",
        "stars_title": "🪙 <b>Buy Coin top-up — Telegram Stars</b>",
        "stars_prompt": "Pick a package. Your balance: <b>{balance}</b> coins.",
        "stars_paid": "✅ Payment confirmed: +{coins} Buy Coin ({stars}★). New balance: <b>{balance}</b>",
        "stars_failed": "❌ Payment could not be completed. No coins were added.",
        "ticket_usage": "🎫 <b>Support tickets</b>\nNew: /ticket your message\nMine: /mytickets\nReply: /reply ID text\nClose: /closeticket ID",
        "ticket_created": "🎫 Ticket <b>#{id}</b> created — the team will answer here. Add details: /reply {id} your text",
        "ticket_list": "🎫 <b>Your tickets</b>\n{list}",
        "ticket_empty": "You have no tickets yet. Create one with /ticket.",
        "ticket_replied": "✅ Reply added to ticket #{id}.",
        "ticket_closed": "✅ Ticket #{id} closed.",
        "ticket_not_found": "❌ Ticket #{id} was not found.",
        "ticket_user_notify": "💬 <b>Support replied to ticket #{id}:</b>\n{body}",
        "ticket_admin_notify": "🎫 Ticket <b>#{id}</b> — new message from {name} (status: {status}):\n{body}",
        "backup_done": "💾 Backup created: {file}",
        "chart_no_data": "Not enough data yet for a chart.",
    },
    "dr": {
        "rate_limited": "⏳ پیام‌ها را خیلی سریع می‌فرستید. چند ثانیه صبر کنید و دوباره تلاش کنید.",
        "stars_title": "🪙 <b>شارژ بای‌کوین — تلگرام استارز</b>",
        "stars_prompt": "یک بسته را انتخاب کنید. موجودی شما: <b>{balance}</b> سکه.",
        "stars_paid": "✅ پرداخت تأیید شد: +{coins} بای‌کوین ({stars}★). موجودی جدید: <b>{balance}</b>",
        "stars_failed": "❌ پرداخت تکمیل نشد. سکه‌ای اضافه نشد.",
        "ticket_usage": "🎫 <b>تیکت‌های پشتیبانی</b>\nجدید: /ticket پیام شما\nتیکت‌های من: /mytickets\nپاسخ: /reply شناسه متن\nبستن: /closeticket شناسه",
        "ticket_created": "🎫 تیکت <b>#{id}</b> ساخته شد — تیم در همین‌جا پاسخ می‌دهد. توضیح بیشتر: /reply {id} متن",
        "ticket_list": "🎫 <b>تیکت‌های شما</b>\n{list}",
        "ticket_empty": "هنوز تیکتی ندارید. با /ticket یکی بسازید.",
        "ticket_replied": "✅ پاسخ به تیکت #{id} ثبت شد.",
        "ticket_closed": "✅ تیکت #{id} بسته شد.",
        "ticket_not_found": "❌ تیکت #{id} پیدا نشد.",
        "ticket_user_notify": "💬 <b>پاسخ پشتیبانی به تیکت #{id}:</b>\n{body}",
        "ticket_admin_notify": "🎫 تیکت <b>#{id}</b> — پیام جدید از {name} (وضعیت: {status}):\n{body}",
        "backup_done": "💾 نسخهٔ پشتیبان ساخته شد: {file}",
        "chart_no_data": "هنوز دادهٔ کافی برای نمودار وجود ندارد.",
    },
    "ps": {
        "rate_limited": "⏳ تاسو ډېر چټک پیغامونه لېږئ. څو ثانیې انتظار وکړئ او بیا هڅه وکړئ.",
        "stars_title": "🪙 <b>بای‌کوین ډکول — تلگرام سټارز</b>",
        "stars_prompt": "یو بنډل وټاکئ. ستاسو موجودي: <b>{balance}</b> سکې.",
        "stars_paid": "✅ تادیه تصدیق شوه: +{coins} بای‌کوین ({stars}★). نوی موجودي: <b>{balance}</b>",
        "stars_failed": "❌ تادیه بشپړه نشوه. هېڅ سکه اضافه نشوه.",
        "ticket_usage": "🎫 <b>د ملاتړ ټیکټونه</b>\nنوی: /ticket ستاسو پیغام\nزما ټیکټونه: /mytickets\nځواب: /reply شمېره متن\nبندول: /closeticket شمېره",
        "ticket_created": "🎫 ټیکټ <b>#{id}</b> جوړ شو — ټیم دلته ځواب درکوي. نور توضیحات: /reply {id} متن",
        "ticket_list": "🎫 <b>ستاسو ټیکټونه</b>\n{list}",
        "ticket_empty": "تر اوسه ټیکټ نلرئ. په /ticket سره یو جوړ کړئ.",
        "ticket_replied": "✅ ټیکټ #{id} ته ځواب اضافه شو.",
        "ticket_closed": "✅ ټیکټ #{id} بند شو.",
        "ticket_not_found": "❌ ټیکټ #{id} ونه موندل شو.",
        "ticket_user_notify": "💬 <b>ملاتړ ټیکټ #{id} ته ځواب ورکړ:</b>\n{body}",
        "ticket_admin_notify": "🎫 ټیکټ <b>#{id}</b> — د {name} نوی پیغام (حالت: {status}):\n{body}",
        "backup_done": "💾 بیک اپ جوړ شو: {file}",
        "chart_no_data": "د چارټ لپاره تر اوسه کافي معلومات نشته.",
    },
    "ru": {
        "rate_limited": "⏳ Вы отправляете сообщения слишком быстро. Подождите несколько секунд и попробуйте снова.",
        "stars_title": "🪙 <b>Пополнение Buy Coin — Telegram Stars</b>",
        "stars_prompt": "Выберите пакет. Ваш баланс: <b>{balance}</b> монет.",
        "stars_paid": "✅ Платёж подтверждён: +{coins} Buy Coin ({stars}★). Новый баланс: <b>{balance}</b>",
        "stars_failed": "❌ Платёж не завершён. Монеты не начислены.",
        "ticket_usage": "🎫 <b>Обращения в поддержку</b>\nНовое: /ticket ваше сообщение\nМои: /mytickets\nОтвет: /reply ID текст\nЗакрыть: /closeticket ID",
        "ticket_created": "🎫 Обращение <b>#{id}</b> создано — команда ответит здесь. Добавить детали: /reply {id} текст",
        "ticket_list": "🎫 <b>Ваши обращения</b>\n{list}",
        "ticket_empty": "У вас пока нет обращений. Создайте через /ticket.",
        "ticket_replied": "✅ Ответ добавлен к обращению #{id}.",
        "ticket_closed": "✅ Обращение #{id} закрыто.",
        "ticket_not_found": "❌ Обращение #{id} не найдено.",
        "ticket_user_notify": "💬 <b>Поддержка ответила на обращение #{id}:</b>\n{body}",
        "ticket_admin_notify": "🎫 Обращение <b>#{id}</b> — новое сообщение от {name} (статус: {status}):\n{body}",
        "backup_done": "💾 Резервная копия создана: {file}",
        "chart_no_data": "Данных для графика пока недостаточно.",
    },
}

for _lang, _kv in _FEATURE_STRINGS.items():
    STRINGS.setdefault(_lang, {}).update(_kv)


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
        for lang_code in STRINGS:
            if item.get(lang_code):
                STRINGS[lang_code][key] = str(item[lang_code])[:50]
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
