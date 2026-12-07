# ARCHITECTURE — PRO PRO BOT

تاریخ: 2026-12-07
شاخهٔ مبنا: `main`
Commit مبنا: `4193747e2b5c14cad075967c0a84eeb0030d5e4f`

## 1. تصمیم معماری

پروژه به‌صورت یک سامانهٔ واحد حفظ می‌شود:
- یک باینری Rust به نام `proprob`
- یک پردازش Tokio برای ربات اصلی، وب‌سرور Mini App و taskهای پس‌زمینه
- یک دیتابیس SQLite مشترک و موجود
- یک رابط Mini App ایستا که با `include_str!` در باینری embed می‌شود
- یک حساب هویتی تلگرام برای ربات اصلی و Mini App؛ نقش‌ها از دیتابیس سمت سرور خوانده می‌شوند

ساخت Backend، دیتابیس، ربات یا Mini App موازی در این معماری مجاز نیست.

## 2. نمای منطقی

```mermaid
flowchart TD
    TG[Telegram user] --> BOT[Telegram Bot API]
    TG --> WEB[Telegram WebView]
    BOT --> POLL[Polling loop]
    POLL --> ROUTER[telegram.rs update guard and dispatch]
    ROUTER --> HANDLERS[User and Admin handlers]
    WEB --> STATIC[webapp/index.html]
    STATIC --> HTTP[axum Mini App API]
    HTTP --> AUTH[initData HMAC validation]
    AUTH --> ROLE[Server-side role and ban checks]
    ROLE --> API[User and Admin API handlers]
    HANDLERS --> APP[Shared App state]
    API --> APP
    APP --> DB[(SQLite WAL)]
    APP --> PROVIDER[OTP provider webhook / inventory sync]
    APP --> BG[Backup, broadcast, janitor, tenant bot tasks]
```

## 3. اجزای اجرایی و مرز مسئولیت

| جزء | فایل/ماژول | مسئولیت |
|---|---|---|
| Composition root | `src/main.rs` | بارگذاری تنظیمات، DB، Bot API، taskها و polling |
| تنظیمات | `src/config.rs` | Environment Variables |
| Bot API client | `src/api.rs` | درخواست‌های Telegram، redaction خطاها |
| Update router | `src/telegram.rs` | ثبت کاربر، guard، rate limit و dispatch |
| User handlers | `src/handlers/user.rs` | منوها، شماره، کیف پول، دعوت و زبان |
| Admin handlers | `src/handlers/admin.rs` | مدیریت و عملیات مدیریتی |
| Button editor | `src/buttons.rs`, `src/handlers/buttons_admin.rs` | مدل، اعتبارسنجی، ذخیره و رندر منو |
| HTTP API | `src/miniapp.rs` | احراز هویت Mini App و endpointها |
| Frontend | `webapp/index.html` | رابط موبایل‌محور Mini App |
| Persistence | `src/db.rs` | SQLite schema، migration و queryها |
| Secret envelope | `src/secrets.rs` | رمزگذاری توکن ربات مشتریان |
| Tenant runtime | `src/tenant_runtime.rs` | polling پایهٔ ربات‌های مشتریان |
| Backup | `src/backup.rs` | snapshot و retention |

## 4. هویت و دسترسی

1. Mini App فقط `Telegram.WebApp.initData` خام را از header `X-Telegram-Init-Data` به سرور می‌فرستد.
2. سرور HMAC را با Bot Token اصلی اعتبارسنجی می‌کند؛ `initDataUnsafe` مرجع احراز هویت نیست.
3. شناسهٔ کاربر از دادهٔ امضاشده استخراج و با کاربر ثبت‌شدهٔ دیتابیس تطبیق داده می‌شود.
4. وضعیت ban و maintenance بررسی می‌شود.
5. هر route مدیریتی باید از `require_admin` عبور کند؛ پنهان‌کردن tab در Frontend فقط UX است.
6. مالک از `OWNER_ID` و مدیران دیگر از جدول `admins` تشخیص داده می‌شوند.

## 5. قراردادهای داده

- `users` مالک پروفایل و نقش پایهٔ کاربر در ربات اصلی است.
- `settings` تنظیمات پایدار ربات و چیدمان دکمه‌ها را نگه می‌دارد.
- `phone_numbers` موجودی مشترک شماره‌ها را نگه می‌دارد؛ مالک تخصیص اصلی یا tenant در ستون‌های اختصاصی مشخص است.
- `tenant_*` داده‌های کاربران/ربات‌ها/کانال‌های مشتریان را با کلید tenant جدا می‌کند.
- `otp_messages.provider_key` برای dedupe رویدادهای ارائه‌دهنده استفاده می‌شود.
- `audit_log` اقدامات تغییردهندهٔ مدیر را ثبت می‌کند.
- `broadcast_job` وضعیت تنها عملیات ارسال همگانی فعال/قابل ادامه را نگه می‌دارد.
- `schema_version` نسخهٔ ساختار مورد انتظار برنامه را ثبت می‌کند.

## 6. قرارداد اتصال ربات و Mini App

- ربات با دکمهٔ Telegram `web_app`، رابط را باز می‌کند.
- URL باید HTTPS و در `MINI_APP_URL` باشد (یا از دامنهٔ Railway resolve شود).
- رابط در همان Origin، API را فراخوانی می‌کند.
- وضعیت‌ها/داده‌های کاربر از Backend خوانده می‌شوند؛ Frontend منبع حقیقت برای role، موجودی، OTP یا پرداخت نیست.
- ویرایشگر دکمهٔ Mini App و ویرایشگر داخل ربات باید فقط مدل واحد `settings.button_layout_v1` را تغییر دهند.

## 7. معماری چندرباتی مشتریان

ربات‌های مشتریان داخل همان پردازش و دیتابیس اجرا می‌شوند. توکن هر ربات با AES-256-GCM و کلید `BOT_TOKEN_ENCRYPTION_KEY` رمز می‌شود. برای هر مشتری runtime polling مستقل و tenant ID مجزا وجود دارد.

**مرز فعلی:** کد `tenant_runtime.rs` صریحاً مرحلهٔ پایه است؛ جریان فعلی آن عمدتاً `/start`، `/help`، `/number` و callbackهای دریافت/آزادسازی شماره را پوشش می‌دهد. این بخش هنوز هم‌ارز کامل همهٔ امکانات ربات اصلی نیست. نباید در UI یا گزارش‌ها ادعای feature parity شود.

## 8. محدودیت‌ها و ریسک‌های معماری

| ریسک | اثر | اقدام |
|---|---|---|
| یک SQLite connection پشت Mutex | عملیات هم‌زمان serialize می‌شوند | حفظ برای نسخهٔ فعلی؛ سنجش فشار قبل از مهاجرت |
| Bot polling و HTTP در یک پردازش | خطای panic/منابع می‌تواند هر دو را متاثر کند | health/readiness و تست shutdown/restart |
| Rate-limit mapهای درون‌حافظه‌ای | با Restart صفر می‌شوند | فقط محافظت کوتاه‌مدت؛ محدودیت‌های حساس باید سمت DB/Proxy هم باشند |
| Backup روی همان Volume | در حذف Volume یا خرابی دیسک کافی نیست | بعداً نسخهٔ خارج از Volume با تأیید مالک |
| Runtime مشتریان پایه است | قابلیت‌های مشتریان محدودتر از ربات اصلی است | تکمیل جداگانه پس از آزمون معماری tenant |
| گزارش deployment قدیمی است | وضعیت Live قابل استنتاج نیست | بررسی فقط‌خواندنی Railway پیش از هر اقدام عملیاتی |

## 9. ترتیب امن تکمیل

1. تثبیت Migration و Integrity Check؛ هیچ داده‌ای حذف یا بازنویسی نشود.
2. تکمیل اعتبارسنجی server-side چیدمان و منوهای built-in.
3. سخت‌سازی امضای initData و پوشش تست‌های واحد.
4. تکمیل API و UI بر اساس همان قراردادها.
5. تست‌های CI، سپس سناریوهای staging.
6. ارزیابی Production به‌صورت read-only؛ هر تغییر Production جداگانه تأیید می‌خواهد.

## 10. معیارهای پذیرش

- هیچ سرویس/دیتابیس موازی ایجاد نشود.
- هر Migration در صورت شکست rollback و خطا را به startup برگرداند.
- منوهای built-in با درخواست API حذف نشوند.
- امضای initData با مقایسهٔ constant-time بررسی شود.
- کاربر عادی نتواند endpoint مدیریتی را فراخوانی کند.
- هیچ ادعای PASS برای تست اجرا‌نشده یا Telegram client واقعی صادر نشود.
- شاخهٔ کاری تا بازبینی و تأیید نهایی از `main` جدا بماند.
