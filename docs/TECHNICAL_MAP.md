# TECHNICAL MAP — PRO PRO BOT

نقشهٔ معماری جامع‌تر: [ARCHITECTURE.md](ARCHITECTURE.md)
آخرین بازبینی: 2026-12-07 · نسخهٔ اسکیما: 6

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
- `schema_version`: نسخهٔ schema برنامه (6).
- `operation_idempotency`: cache نتیجهٔ عملیات با کلید یکتا و hash درخواست.
- `telegram_update_cursors`: آخرین update پردازش‌شده برای هر ربات.
- `background_jobs`: صف پایدار کارها با lease، retry budget، زمان‌بندی مجدد و progress.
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
- callbackهای ذخیره‌شده باید در registry داخلی شناخته شوند؛ target نامعتبر در زمان ذخیره رد می‌شود.
- `menu_view` دسترسی کاربر عادی به هر منوی `admin_*` را رد می‌کند؛ محافظت فقط به پنهان‌سازی دکمه‌ها وابسته نیست.
- تغییر roleهای دکمه فقط برای مالک مجاز است؛ API برای مدیر غیرمالک پاسخ 403 می‌دهد.

## محدودیت‌ها و جریان‌ها
- Mini App API: 120 درخواست در 60 ثانیه برای هر کاربر.
- callback کاربر اصلی: 20 کلیک در 5 ثانیه؛ مدیر: 300.
- message/command کاربر اصلی: 20 در 10 ثانیه؛ مدیر: 300.
- body limit کلی: 256KB.
- فاصلهٔ درخواست شماره در ربات اصلی: 10 ثانیه.
- دریافت شماره: انتخاب سرویس/کشور → UPDATE شرطی و اتمیک → ثبت session.
- Idempotency: درخواست‌های تکراری با همان key/hash نتیجهٔ قبلی را می‌گیرند؛ استفادهٔ مجدد از key برای payload متفاوت رد می‌شود.
- OTP: وبهوک امضاشده → بررسی مالکیت مرکزی/tenant → dedupe و ارسال خصوصی. اگر مسیر tenant موقتاً در دسترس نباشد، marker تکرار پاک می‌شود و پاسخ 503 امکان retry provider را حفظ می‌کند.
- تاریخچهٔ نشست مرکزی فقط `assigned_tenant_id IS NULL` را می‌خواند.
- تاریخچهٔ سفارش مشتری: فقط سفارش‌های مالک همان tenant؛ شماره در API mask می‌شود و OTP message/code در خروجی وجود ندارد.
- Broadcast: cursor و شمارنده‌ها در DB ذخیره و بعد از restart ادامه داده می‌شوند.
- Backup: `VACUUM INTO` در `backups` کنار DB؛ retention پیش‌فرض 7 snapshot.

## صف پایدار کارها
- `src/main.rs` و `src/db.rs` worker در همان پردازش Tokio اجرا می‌شود؛ سرویس یا worker جداگانه ساخته نشده است.
- `background_jobs` صف پایدار با status، attempts، next_run_at، lease و progress است.
- worker با claim اتمیک، lease renewal، backoff و retry budget کار می‌کند؛ lease منقضی‌شده پس از restart قابل بازیابی است.
- ایجاد broadcast و job record در یک transaction اتمیک انجام می‌شود؛ Mini App و پنل مدیر progress را نمایش می‌دهند.

## Migration و سلامت دیتابیس
- بررسی ستون‌ها با خطای قابل انتشار انجام می‌شود؛ probe ناموفق به معنی «ستون وجود دارد» فرض نمی‌شود.
- ALTER/INDEX/normalization و ثبت نسخه در transaction واحد اجرا می‌شوند.
- شکست هر statement باعث rollback می‌شود؛ نسخهٔ schema فقط پس از موفقیت عملیات ثبت می‌شود.
- اگر DB نسخه‌ای جدیدتر از binary داشته باشد، startup رد می‌شود.
- SQLite `quick_check` غیر از `ok` باعث توقف startup می‌شود.

## Runtime مشتریان
ربات‌های مشتری در همان پردازش و با توکن رمز‌شده اجرا می‌شوند. مالک از Mini App ربات را وصل می‌کند و سپس کانال را با بررسی دسترسی bot به کانال و اجازهٔ post تأیید می‌کند. runtime فعلی هنوز پایه است و تمام قابلیت‌های ربات مرکزی را ندارد.

## تست
شاخهٔ ترکیبی فعلی روی Commit کد `cc436fd1` با 75 تست، rustfmt، clippy، build و release build موفق شده است (CI run `47883407952`). Security شامل gitleaks و cargo audit نیز موفق است (run `47883407905`). main مبنا روی 62 تست موفق بوده است؛ queue worker و queue API نیز در آن موجود است. تست واقعی Telegram Android/Desktop و provider/Production هنوز انجام نشده است. جزئیات در `docs/TEST_REPORT.md` ثبت است.


## Durable job queue (main baseline ee3ffa32)
- `src/main.rs` و `src/db.rs` runs as a worker inside the existing Tokio process; no second worker service is required.
- `background_jobs` persists status, attempts, `next_run_at`, lease and progress.
- Claims are atomic; expired leases can be recovered after restart; retry budget and backoff bound repeated attempts.
- Broadcast state and its queue record are inserted atomically. Admin/Mini App surfaces expose job progress.
- Schema version on the current main baseline is 6.
