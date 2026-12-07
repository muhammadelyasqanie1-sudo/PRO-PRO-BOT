# TECHNICAL MAP — PRO PRO BOT

نقشهٔ معماری جامع‌تر: [ARCHITECTURE.md](ARCHITECTURE.md)
آخرین بازبینی: 2026-12-07 · نسخهٔ اسکیما: 3

## اجرا
`src/main.rs`:
1. `Settings::load()` از Environment Variables.
2. `Db::open()` و آماده‌سازی SQLite/WAL؛ Migrationهای ستونی و schema stamp در یک transaction.
3. راه‌اندازی Layout، emoji و ترجمه‌ها.
4. ساخت کلاینت Telegram Bot API، اجرای `getMe` و `setMyCommands`.
5. بازیابی runtime ربات‌های مشتری با توکن رمز‌شده.
6. taskهای پس‌زمینه: Axum Mini App، emoji، janitor شماره‌ها، backup و resume broadcast.
7. polling ربات اصلی با offset پایدار.

## لایه‌ها
| مسیر | مسئولیت |
|---|---|
| `src/main.rs` | Composition root و taskهای اصلی |
| `src/config.rs` | Environment Variables |
| `src/app.rs` | Shared App، نشست‌ها، cacheها و rate limits |
| `src/telegram.rs` | Ctx، guard، ردیابی update_id/kind و dispatch |
| `src/handlers/user.rs` | کاربر، شماره، OTP، کیف پول، دعوت، زبان و Mini App |
| `src/handlers/admin.rs` | آمار، broadcast، ban، مدیران، کانال، موجودی و Audit |
| `src/handlers/{extra_admin,emoji_admin,buttons_admin}.rs` | API Key/امتیاز، emoji و ویرایشگر دکمه |
| `src/miniapp.rs` | initData auth، API، health/readiness و وبهوک KSI |
| `src/buttons.rs` | مدل Layout، validation و render |
| `src/db.rs` | SQLite schema، migration و query |
| `src/api.rs` | Telegram Bot API client و redaction |
| `src/secrets.rs` | AES-256-GCM برای توکن ربات مشتری |
| `src/tenant_runtime.rs` | polling پایهٔ ربات مشتری |
| `src/backup.rs` | snapshot با VACUUM INTO |
| `webapp/index.html` | Mini App embed شده در باینری |

## مدل داده
- `users`: هویت، زبان، referral، امتیاز و ban.
- `admins`, `channels`: نقش مدیر و عضویت اجباری.
- `settings`: تنظیمات، offset/session و `button_layout_v1`.
- `phone_numbers`: موجودی مشترک؛ شناسهٔ مالک tenant جداگانه ثبت می‌شود.
- `otp_messages`: dedupe با `provider_key`.
- `pending_provider_numbers`: صف بررسی شماره provider.
- `api_keys`, `points_ledger`: کلیدها و دفتر امتیاز.
- `user_sessions`: wizardهای پایدار.
- `audit_log`: اقدامات مدیریتی.
- `broadcast_job`: وضعیت و cursor ارسال همگانی.
- `schema_version`: نسخهٔ schema برنامه (3).
- `tenants`, `tenant_bots`, `tenant_channels`, `tenant_bot_runtime`: حساب و runtime ربات مشتری.
- `tenant_users`, `tenant_orders`: کاربران و سفارش‌های tenant.

## مسیرهای HTTP
- عمومی: `GET /`, `GET /health`, `GET /ready`.
- وبهوک: `POST /webhooks/ksiiprn`؛ HMAC روی بدنهٔ خام، در نبود secret پاسخ 503.
- کاربر مرکزی: `GET /api/me`, `GET /api/catalog`, `GET /api/sessions`, `POST /api/number`, `POST /api/number/release`.
- حساب مشتری: `GET /api/bots`, `GET /api/bots/orders`, `POST /api/bots/connect`, `POST /api/bots/channel`.
- مدیر: `GET /api/admin/overview`, `GET|POST /api/admin/user`, `GET|POST /api/admin/settings`, `GET|POST /api/admin/broadcast`, `GET|POST /api/admin/buttons`, `POST /api/admin/provider-sync`, `POST /api/admin/number`, `POST /api/admin/service`, `POST /api/admin/services`.
- مالک پلتفرم: `GET /api/admin/tenants` با کنترل نقش مالک.

## احراز هویت و مجوز
- Frontend فقط `Telegram.WebApp.initData` را در header `X-Telegram-Init-Data` می‌فرستد.
- Backend امضای HMAC-SHA256 را با `Mac::verify_slice` بررسی می‌کند؛ فیلد تکراری، auth_date قدیمی و شناسه نامعتبر رد می‌شوند.
- کاربر باید ثبت‌شده و غیرمسدود باشد؛ maintenance نیز بررسی می‌شود.
- endpointهای مدیریتی از `require_admin` استفاده می‌کنند.
- نمایش/مخفی‌کردن Tab در Frontend مجوز امنیتی نیست.

## محدودیت‌ها و جریان‌ها
- Mini App API: 120 درخواست در 60 ثانیه برای هر کاربر.
- callback کاربر اصلی: 20 کلیک در 5 ثانیه؛ مدیر: 300.
- message/command کاربر اصلی: 20 در 10 ثانیه؛ مدیر: 300.
- body limit کلی: 256KB.
- فاصلهٔ درخواست شماره در ربات اصلی: 10 ثانیه.
- دریافت شماره: انتخاب سرویس/کشور → UPDATE شرطی و اتمیک → ثبت session.
- OTP: وبهوک امضاشده → بررسی مالکیت مرکزی/tenant → dedupe و ارسال خصوصی. اگر مسیر tenant موقتاً در دسترس نباشد، marker تکرار پاک می‌شود و پاسخ 503 امکان retry provider را حفظ می‌کند.
- تاریخچهٔ نشست مرکزی فقط `assigned_tenant_id IS NULL` را می‌خواند.
- تاریخچهٔ سفارش مشتری: فقط سفارش‌های مالک همان tenant؛ شماره در API mask می‌شود و OTP message/code در خروجی وجود ندارد.
- Broadcast: cursor و شمارنده‌ها در DB ذخیره و بعد از restart ادامه داده می‌شوند.
- Backup: `VACUUM INTO` در `backups` کنار DB؛ retention پیش‌فرض 7 snapshot.

## Migration و سلامت دیتابیس
- بررسی ستون‌ها با خطای قابل انتشار انجام می‌شود؛ probe ناموفق به معنی «ستون وجود دارد» فرض نمی‌شود.
- ALTER/INDEX/normalization و ثبت نسخه در transaction واحد اجرا می‌شوند.
- شکست هر statement باعث rollback می‌شود؛ نسخهٔ schema فقط پس از موفقیت عملیات ثبت می‌شود.
- اگر DB نسخه‌ای جدیدتر از binary داشته باشد، startup رد می‌شود.
- SQLite `quick_check` غیر از `ok` باعث توقف startup می‌شود.

## Runtime مشتریان
ربات‌های مشتری در همان پردازش و با توکن رمز‌شده اجرا می‌شوند. مالک از Mini App ربات را وصل می‌کند و سپس کانال را با بررسی دسترسی bot به کانال و اجازهٔ post تأیید می‌کند. runtime فعلی هنوز پایه است و تمام قابلیت‌های ربات مرکزی را ندارد.

## تست
آخرین اجرای CI برای کد ادغام‌شده: 2026-12-07؛ 46 تست، fmt، clippy، build و release build موفق شده‌اند. جزئیات و شناسهٔ اجرای workflow در `docs/TEST_REPORT.md` ثبت است. تست واقعی Telegram Android/Desktop و provider/Production در این اجرای CI انجام نشده است.
