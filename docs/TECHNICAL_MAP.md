# TECHNICAL MAP — PRO PRO BOT

نقشهٔ معماری جامع‌تر: [ARCHITECTURE.md](ARCHITECTURE.md)
آخرین بازبینی ساختار: 2026-12-07 · نسخهٔ اسکیما: 3

## اجرا
`src/main.rs`:
1. `Settings::load()` از Environment Variables.
2. `Db::open()` و آماده‌سازی SQLite/WAL و مهاجرت ستون‌های قدیمی.
3. راه‌اندازی layout دکمه‌ها، emoji و ترجمه‌ها.
4. ساخت کلاینت Telegram Bot API و اجرای `getMe` و `setMyCommands`.
5. بازیابی runtime ربات‌های مشتری که توکن رمز‌شده دارند.
6. taskهای پس‌زمینه: Axum Mini App server، emoji، janitor شماره‌ها، backup، resume ارسال همگانی.
7. حلقهٔ polling ربات اصلی با offset پایدار در `settings.tg_offset`.

## لایه‌ها
| مسیر | مسئولیت |
|---|---|
| `src/main.rs` | Composition root و taskهای اصلی |
| `src/config.rs` | خواندن env و اعتبارسنجی تنظیمات اولیه |
| `src/app.rs` | Shared App، نشست‌ها، cacheها، rate limit و هماهنگی taskها |
| `src/telegram.rs` | ساخت Ctx، guard، کنترل ban/maintenance/join، dispatch |
| `src/handlers/user.rs` | منوی کاربر، شماره، OTP، کیف پول، دعوت، زبان و Mini App |
| `src/handlers/admin.rs` | آمار، broadcast، ban، مدیران، کانال‌ها، موجودی و Audit |
| `src/handlers/{extra_admin,emoji_admin,buttons_admin}.rs` | API Key/امتیاز، emoji و ویرایشگر دکمه‌ها |
| `src/miniapp.rs` | initData auth، APIهای کاربر و مدیر، health/readiness و وبهوک KSI |
| `src/buttons.rs` | مدل Layout، validation، render و persistence |
| `src/db.rs` | SQLite schema، migration و queryها |
| `src/api.rs` | Telegram Bot API client و حذف token از خطاهای HTTP |
| `src/secrets.rs` | AES-256-GCM برای توکن ربات مشتریان |
| `src/tenant_runtime.rs` | polling و منطق پایهٔ ربات‌های مشتریان |
| `src/backup.rs` | snapshot با VACUUM INTO و retention |
| `webapp/index.html` | کل Mini App؛ در binary با include_str! قرار می‌گیرد |

## مدل داده (SQLite، WAL)
- `users`: هویت، زبان، ارجاع، امتیاز، ban و وضعیت کاربر اصلی.
- `admins`, `channels`: نقش مدیر و کانال‌های عضویت اجباری.
- `settings`: تنظیمات عمومی، sessionها/offsetها و `button_layout_v1`.
- `phone_numbers`: موجودی مشترک، وضعیت تخصیص، مالک اصلی یا tenant.
- `otp_messages`: dedupe رویدادهای OTP با `provider_key`.
- `pending_provider_numbers`: صف بازبینی شماره‌های واردشده از ارائه‌دهنده.
- `api_keys`, `points_ledger`: کلیدها و دفتر تراکنش امتیاز.
- `user_sessions`: وضعیت wizardهای کاربر و مدیر.
- `audit_log`: ردپای عملیات تغییردهندهٔ مدیر.
- `broadcast_job`: یک job پایدار برای توقف/ادامهٔ broadcast.
- `schema_version`: نسخهٔ مورد انتظار دیتابیس (در حال حاضر 3).
- `tenants`, `tenant_bots`, `tenant_channels`, `tenant_bot_runtime`: حساب و runtime ربات‌های مشتریان.
- `tenant_users`, `tenant_orders`: جداسازی هویت کاربر و سفارش بر اساس tenant.

## مسیرهای HTTP
- عمومی: `GET /`, `GET /health`, `GET /ready`.
- وبهوک: `POST /webhooks/ksiiprn`؛ امضای HMAC روی بدنهٔ خام، در نبود secret پاسخ 503.
- کاربر: `GET /api/me`, `GET /api/catalog`, `GET /api/sessions`, `GET /api/bots`, `POST /api/bots/connect`, `POST /api/bots/channel`, `POST /api/number`, `POST /api/number/release`.
- مدیریت: `GET /api/admin/overview`, `GET|POST /api/admin/user`, `GET|POST /api/admin/settings`, `GET|POST /api/admin/broadcast`, `GET|POST /api/admin/buttons`, `POST /api/admin/provider-sync`, `POST /api/admin/number`, `POST /api/admin/service`, `POST /api/admin/services`.
- مالک پلتفرم: `GET /api/admin/tenants` با کنترل نقش مالک.

## احراز هویت و مجوز
- Frontend فقط `Telegram.WebApp.initData` را در header `X-Telegram-Init-Data` می‌فرستد.
- Backend امضای HMAC-SHA256، auth_date، شناسه کاربر ثبت‌شده و ban/maintenance را بررسی می‌کند.
- endpointهای مدیریتی از `require_admin` استفاده می‌کنند.
- کنترل نمایش Tab در Frontend فقط UX است و جایگزین authorization نیست.

## محدودیت‌ها و جریان‌ها
- سقف Mini App API: 120 درخواست در 60 ثانیه برای هر کاربر.
- سقف callback کاربر اصلی: 20 کلیک در 5 ثانیه؛ سقف مدیر 300.
- سقف message/command کاربر اصلی: 20 در 10 ثانیه؛ سقف مدیر 300.
- بدنهٔ HTTP حداکثر 256KB؛ برای endpoint ویرایش layout این سقف لازم است.
- فاصلهٔ درخواست شماره در ربات اصلی: 10 ثانیه.
- دریافت شماره: انتخاب سرویس/کشور → UPDATE شرطی و تخصیص اتمیک → ثبت و نمایش session.
- OTP: وبهوک امضاشده → dedupe → تشخیص تخصیص اصلی یا tenant → ارسال خصوصی؛ اعلان کانال فقط با شماره ماسک‌شده.
- Broadcast: وضعیت و cursor در DB ذخیره می‌شود؛ ادامه پس از restart امکان‌پذیر است.
- Backup: `VACUUM INTO` در پوشهٔ `backups` کنار DB؛ retention پیش‌فرض 7 snapshot.

## Runtime مشتریان
ربات‌های مشتری در همان process و با توکن رمز‌شده اجرا می‌شوند و شماره از موجودی اشتراکی تخصیص می‌دهند. کد فعلی `tenant_runtime.rs` یک runtime پایه است (start/help/number و callbackهای دریافت/آزادسازی)، نه پیاده‌سازی همهٔ قابلیت‌های ربات اصلی.

## تست و شواهد
مجموعهٔ تست شامل DB، backup، tenant isolation، initData auth، buttons، frontend و admin smoke است. تعداد/نتیجهٔ دقیق باید از اجرای CI همان commit گرفته شود؛ جدول `docs/TEST_REPORT.md` مرجع نتایج ثبت‌شده است. تست‌های واقعی Telegram Android/Desktop و تحویل OTP از provider هنوز نیازمند محیط زنده هستند.
