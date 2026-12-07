# ربات تلگرام و مینی‌اپ – نسخهٔ Rust

![CI](https://github.com/muhammadelyasqanie1-sudo/PRO-PRO-BOT/actions/workflows/ci.yml/badge.svg)

بازنویسی کامل پروژه با **Rust**: ربات تلگرام + پنل مدیریت + مینی‌اپ تلگرام + پایگاه‌دادهٔ SQLite، همه در یک باینری و یک پردازش. نسخهٔ Python حذف شده و رفتار و امکانات آن یک‌به‌یک پیاده‌سازی شده است.

## امکانات

**شماره و OTP**
- ادمین شماره‌ها را دستی (تکی یا فایل `.txt`) از پنل اضافه می‌کند.
- کاربر از منوی «دریافت شماره» سرویس و کشور را انتخاب می‌کند و تا ۳ شماره به‌صورت اتمیک به او اختصاص می‌یابد.
- وبهوک امضاشدهٔ KSI IPRN پیامک را دریافت می‌کند، OTP را استخراج و برای همان کاربر (و در صورت تنظیم، کانال `OTP_CHANNEL_ID`) ارسال می‌کند.

**امتیاز و دعوت**
- ۱۰ بای‌کوین برای هر دعوت معتبر (فقط یک‌بار برای هر حساب).
- کیف پول، تاریخچهٔ تراکنش‌ها، انتقال اتمیک بین کاربران و پاداش روزانه.
- شارژ اولیهٔ مالک (۱۰۰٬۰۰۰) به‌صورت یک‌باره و قابل تنظیم از پنل.

**مدیریت**
- آمار کاربران، ارسال همگانی (هر نوع پیام با تأیید و گزارش)، مسدود/آزادسازی، عضویت اجباری، ادمین‌ها، حالت تعمیر، لینک پشتیبانی و کانال رسمی.
- مدیریت موجودی شماره‌ها، سرویس‌ها و کشورهای سفارشی، صف بررسی شماره‌های ارائه‌دهنده.
- چند API Key با فعال/غیرفعال‌سازی؛ کلیدها در پنل کامل نمایش داده نمی‌شوند.
- ویرایش متن دکمه‌ها و ایموجی‌های پرمیوم (پک `NewsEmoji` به‌صورت خودکار بارگذاری می‌شود).
- قالب و دکمه‌های پیام OTP قابل تنظیم است.

**Mini App**
- رابط وب دوزبانه (English / دری) با احراز هویت `Telegram.WebApp.initData` (HMAC-SHA256، انقضای ۲۴ ساعت، رد فیلدهای تکراری).
- فقط مالک و ادمین‌ها دسترسی دارند؛ مسدودی و حالت تعمیر در API نیز بررسی می‌شود.
- آمار، موجودی، صف ارائه‌دهنده، افزودن شماره، ساخت/فعال‌سازی سرویس، مدیریت کاربران و تنظیمات.

## ساختار کد

| فایل | نقش |
| --- | --- |
| `src/main.rs` | ورودی برنامه: تنظیمات، polling تلگرام، اجرای وب‌سرور |
| `src/api.rs` | کلاینت Bot API (JSON خام؛ پشتیبانی از `style`، `copy_text`، `web_app`، ایموجی پرمیوم) |
| `src/telegram.rs` | مسیریابی آپدیت‌ها و guard (ثبت کاربر، مسدودی، تعمیر، عضویت اجباری) |
| `src/db.rs` | لایهٔ SQLite با `rusqlite` (همان اسکیمای نسخهٔ قبل + migration) |
| `src/handlers/` | `user.rs`، `admin.rs`، `extra_admin.rs`، `emoji_admin.rs` |
| `src/keyboards.rs` / `src/i18n.rs` / `src/ui.rs` | دکمه‌ها، متن‌های English/دری، کارت‌های متنی |
| `src/emoji.rs` / `src/premium.rs` | ایموجی متحرک پرمیوم و بارگذاری پک |
| `src/miniapp.rs` | API و وب‌سرور مینی‌اپ با `axum` + وبهوک KSI |
| `src/otp_api.rs` | همگام‌سازی موجودی ارائه‌دهنده با `reqwest` |
| `webapp/index.html` | رابط مینی‌اپ (بدون تغییر، داخل باینری embed می‌شود) |

## اجرا روی کامپیوتر

```bash
cp .env.example .env     # BOT_TOKEN و OWNER_ID را بنویسید
cargo run --release
```

متغیرها همان متغیرهای قبلی هستند: `BOT_TOKEN`، `OWNER_ID`، `DB_PATH`، `LOG_LEVEL`، `BROADCAST_RATE`، `MINI_APP_URL`، `WEB_HOST`، `WEB_PORT`/`PORT`، `AUGESTEL_*` و `KSI_WEBHOOK_SECRET`، `OTP_CHANNEL_ID`. `TELEGRAM_API_BASE` (اختیاری، پیش‌فرض `https://api.telegram.org`) آدرس Bot API را عوض می‌کند و برای همین تست محلی با سرور جعلی استفاده می‌شود. گزینه‌های `BUTTON_STYLES=0` رنگ دکمه‌ها را خاموش می‌کند.

## اجرا روی Railway

1. پروژه از GitHub ساخته می‌شود؛ Railway به‌خاطر `Cargo.toml` بیلد Rust را انتخاب می‌کند.
2. در **Variables** مقادیر `BOT_TOKEN`، `OWNER_ID`، `DB_PATH=/data/bot.db` و در صورت نیاز `AUGESTEL_API_KEY`، `AUGESTEL_API_BASE`، `AUGESTEL_MESSAGES_PATH`، `KSI_WEBHOOK_SECRET`، `OTP_CHANNEL_ID` و `MINI_APP_URL=https://...` را بگذارید.
3. یک **Volume** روی `/data` وصل کنید تا کاربران، شماره‌ها و بای‌کوین با دیپلوی پاک نشوند.
4. `Procfile` سرویس را با `web: ./target/release/proprob` اجرا می‌کند؛ ربات و وب‌سرور در یک پردازش اجرا می‌شوند و Railway مقدار `PORT` را می‌دهد.
5. برای مینی‌اپ، در **Settings → Networking** دامنهٔ عمومی HTTPS بسازید و `MINI_APP_URL` را همان آدرس بگذارید. سپس در ربات `/app` را بفرستید.

## مسیرهای HTTP

- `GET /` رابط مینی‌اپ، `GET /health` بررسی سلامت
- `GET /ready` بررسی آماده‌بودن سرویس؛ با اجرای `SELECT 1` اتصال پایگاه‌داده را تأیید می‌کند
- `POST /webhooks/ksiiprn` وبهوک امضاشده (`X-KSIIPRNTECHNOLOGY-Signature`)
- `GET /api/me`، `GET /api/catalog`، `GET /api/sessions`، `POST /api/number`
- `GET /api/admin/overview`، `GET|POST /api/admin/user`، `GET|POST /api/admin/settings`
- `POST /api/admin/provider-sync`، `POST /api/admin/number`، `POST /api/admin/service`، `POST /api/admin/services`

همهٔ مسیرهای `/api/*` هدر `X-Telegram-Init-Data` را با امضای تلگرام بررسی می‌کنند و پاسخ‌ها `no-store` هستند.

## آزمون‌ها

```bash
cargo test
```

آزمون‌ها پایگاه‌داده (کاربران، دعوت، امتیاز، موجودی، API Key، OTP تکراری)، اعتبارسنجی امنیتی `initData` و تبدیل ایموجی پرمیوم را پوشش می‌دهند. CI در `.github/workflows/tests.yml` همین دستور را اجرا می‌کند.

**آزمون smoke پنل ادمین (بدون توکن)**

`tests/admin_smoke.rs` یک سرور جعلی Telegram Bot API بالا می‌آورد و همهٔ کالبک‌های زیرمنوهای پنل ادمین را روی آن اجرا می‌کند؛ بنابراین بدون `BOT_TOKEN` و بدون اکانت واقعی تلگرام می‌توان همهٔ صفحه‌های ادمین را دید و بررسی کرد.

```bash
cargo test --test admin_smoke                     # خلاصه
SMOKE_DUMP=1 cargo test --test admin_smoke -- --nocapture   # متن و مارک‌آپ هر صفحه
```

این آزمون هر کالبک استاتیک LAYOUT و کالبک‌های داینامیک (با داده‌های seed) را بازپخش می‌کند، مارک‌آپ را اعتبارسنجی می‌کند (یک اکشن در هر ردیف، `callback_data` حداکثر ۶۴ بایت، بدون `{placeholder}`)، دسترسی کاربر غیرادمین را رد و منوی خالی را بررسی می‌کند.

**یک دستور برای همه‌چیز**

```bash
scripts/e2e.sh    # بیلد release + smoke پنل ادمین + بررسی /health محلی
```

`scripts/e2e.sh` به `cargo`، `curl` و `python3` نیاز دارد (پایتون سرور جعلی Telegram API را اجرا می‌کند) و اگر یکی نباشد با پیام مشخصی متوقف می‌شود. ابتدا باینری release را می‌سازد، سپس همان smoke پنل ادمین را اجرا می‌کند و در پایان یک سرور جعلی Telegram API بالا می‌آورد (`TELEGRAM_API_BASE`)، ربات را روی همان سرور اجرا می‌کند و `/health` را چک می‌کند. پس کل این مسیر بدون `BOT_TOKEN` هم اجرا می‌شود؛ فقط تست زندهٔ تلگرام انجام نمی‌شود.

## نکتهٔ امنیتی

توکن ربات، کلید API و `KSI_WEBHOOK_SECRET` را هرگز در کد یا GitHub ننویسید. اگر توکن فاش شد، در BotFather با `/revoke` توکن جدید بگیرید.

## Customer-owned bot onboarding (feature branch)

The multi-tenant onboarding foundation is being developed on `feature/multitenant-bot-platform` and reviewed in [PR #23](https://github.com/muhammadelyasqanie1-sudo/PRO-PRO-BOT/pull/23).

Before accepting customer BotFather tokens, configure `BOT_TOKEN_ENCRYPTION_KEY` as 64 hexadecimal characters (32 random bytes). Generate it in a trusted terminal with `openssl rand -hex 32`, store it only in Railway Variables, and keep it stable. Changing or losing this key prevents decryption of saved customer bot tokens.

The feature branch validates and stores customer bot tokens, verifies each bot's own OTP channel, starts a limited per-bot `/start`, `/help`, `/number` runtime, reserves numbers from the shared pool under tenant-specific order records, and routes provider OTPs to the matching bot. The actual code is sent privately to the order owner; the channel receives only a masked-number alert. This is not yet full feature parity or production certification. See [docs/multi-tenant-platform.md](docs/multi-tenant-platform.md) for remaining work.
