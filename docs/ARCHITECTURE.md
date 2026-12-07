# ARCHITECTURE — PRO PRO BOT

تاریخ: 2026-12-07
شاخهٔ کاری: `work/phase2-3-hardening-20261207`
مبنای کدنویسی: Rust + Tokio + Axum + SQLite

## 1. تصمیم معماری

پروژه به‌صورت یک سامانهٔ واحد حفظ می‌شود:
- یک باینری Rust به نام `proprob`.
- یک پردازش Tokio برای polling ربات اصلی، وب‌سرور Mini App و taskهای پس‌زمینه.
- یک دیتابیس SQLite مشترک و موجود.
- رابط Mini App ایستا که با `include_str!` در همان باینری embed می‌شود.
- هویت کاربران با Telegram و نقش‌ها از دیتابیس سمت سرور خوانده می‌شوند.

Backend، دیتابیس، ربات یا Mini App موازی ساخته نمی‌شود.

## 2. نمای منطقی

```mermaid
flowchart TD
    U[Telegram user] --> TG[Telegram Bot API]
    U --> WV[Telegram WebView]
    TG --> POLL[Long polling]
    POLL --> ROUTER[telegram.rs update guard and dispatch]
    ROUTER --> H[User and Admin handlers]
    WV --> HTML[webapp/index.html]
    HTML --> HTTP[Axum Mini App API]
    HTTP --> AUTH[initData HMAC validation]
    AUTH --> ROLE[Server-side role and ban checks]
    ROLE --> API[User and Admin endpoints]
    H --> APP[Shared App state]
    API --> APP
    APP --> DB[(SQLite WAL)]
    APP --> PROVIDER[OTP webhook and inventory sync]
    APP --> BG[Durable queue worker, backup, janitor and tenant bot tasks]
```

## 3. اجزای اصلی

| جزء | مسیر | مسئولیت |
|---|---|---|
| Composition root | `src/main.rs` | تنظیمات، DB، Bot API، taskها و polling |
| تنظیمات | `src/config.rs` | Environment Variables |
| Bot API client | `src/api.rs` | درخواست Telegram و redaction خطا |
| Update router | `src/telegram.rs` | ثبت کاربر، guard، rate limit و dispatch |
| User handlers | `src/handlers/user.rs` | منو، شماره، کیف پول، دعوت و زبان |
| Admin handlers | `src/handlers/admin.rs` | عملیات مدیریتی و broadcast |
| Button editor | `src/buttons.rs`, `src/handlers/buttons_admin.rs` | تعریف، اعتبارسنجی و رندر Layout |
| HTTP API | `src/miniapp.rs` | احراز هویت و endpointهای Mini App |
| Frontend | `webapp/index.html` | رابط Telegram Mini App |
| Persistence | `src/db.rs` | SQLite schema، migration و query |
| Secret encryption | `src/secrets.rs` | رمزگذاری توکن ربات مشتری |
| Tenant runtime | `src/tenant_runtime.rs` | polling پایهٔ ربات مشتری |
| Durable queue | `src/main.rs` و `src/db.rs`, `background_jobs` | claim/lease، retry، backoff و progress کارها |
| Backup | `src/backup.rs` | snapshot و retention |

## 4. هویت و دسترسی

1. Frontend فقط `Telegram.WebApp.initData` خام را در `X-Telegram-Init-Data` می‌فرستد.
2. سرور HMAC را با Bot Token اصلی اعتبارسنجی می‌کند؛ `initDataUnsafe` مدرک احراز هویت نیست.
3. شناسهٔ کاربر از دادهٔ امضاشده استخراج و با کاربر ثبت‌شده تطبیق داده می‌شود.
4. وضعیت ban و maintenance بررسی می‌شود.
5. route مدیریتی از `require_admin` عبور می‌کند؛ مخفی‌کردن Tab در Frontend فقط UX است.
6. مالک از `OWNER_ID` و مدیران از جدول `admins` تشخیص داده می‌شوند.

## 5. مدل داده و مالکیت

- `users`: هویت و پروفایل کاربر اصلی.
- `phone_numbers`: موجودی مشترک؛ `assigned_tenant_id` مالکیت تخصیص tenant را جدا می‌کند.
- `tenant_users` و `tenant_orders`: هویت و سفارش‌ها در محدودهٔ tenant.
- `tenant_bots` و `tenant_channels`: ربات و کانال تأییدشدهٔ مالک مشتری.
- `otp_messages`: dedupe رویدادهای OTP؛ marker در خطای موقت مسیر tenant پاک می‌شود تا provider بتواند retry کند.
- `settings.button_layout_v1`: منبع واحد چیدمان دکمه‌های ربات و Mini App.
- `audit_log`: ردپای عملیات تغییردهندهٔ مدیر.
- `broadcast_job`: وضعیت و cursor ارسال همگانی.
- `background_jobs`: صف durable کارها با lease، retry limit و progress.
- `schema_version`: نسخهٔ دیتابیس مورد انتظار برنامه (نسخهٔ فعلی 6).
- `operation_idempotency`: نتیجهٔ عملیات قابل retry با کلید یکتا و hash درخواست.
- `telegram_update_cursors`: جلوگیری از پردازش مجدد updateهای هر ربات.

تاریخچهٔ نشست ربات اصلی فقط تخصیص‌های با `assigned_tenant_id IS NULL` را می‌خواند تا سفارش tenant به کاربر در ربات مرکزی نشت نکند.

## 6. اتصال Mini App

- ربات با دکمهٔ Telegram `web_app` رابط را باز می‌کند.
- URL عمومی باید HTTPS و در `MINI_APP_URL` باشد.
- Frontend و API روی همان Origin هستند.
- اطلاعات کاربر، نقش، موجودی و OTP از Backend می‌آیند.
- ویرایشگر ربات و Mini App هر دو `settings.button_layout_v1` را تغییر می‌دهند.

## 7. ربات‌های مشتریان

توکن BotFather با AES-256-GCM و کلید `BOT_TOKEN_ENCRYPTION_KEY` رمز می‌شود. مالک می‌تواند ربات خود را وصل کند، سپس کانال OTP را با بررسی دسترسی مدیر/اجازهٔ ارسال تأیید کند. مسیر `GET /api/bots/orders` فقط سفارش‌های متعلق به همان مالک را برمی‌گرداند؛ شماره‌ها mask می‌شوند و محتوای OTP در این تاریخچه ارائه نمی‌شود.

**مرز فعلی:** `src/tenant_runtime.rs` همچنان runtime پایه است (شروع، راهنما، دریافت شماره و callbackهای مربوط). این بخش هنوز feature parity کامل با ربات مرکزی ندارد و نباید چنین معرفی شود.

## 8. امنیت و پایداری

- Migrationهای ستونی و ثبت schema version در یک transaction اجرا می‌شوند؛ خطا باعث rollback و توقف راه‌اندازی می‌شود.
- دیتابیس با schema version بالاتر از نسخهٔ برنامه رد می‌شود تا downgrade ناامن اتفاق نیفتد.
- شکست SQLite `quick_check` باعث توقف fail-closed سرویس می‌شود.
- امضای initData با `Mac::verify_slice` و مقایسهٔ constant-time بررسی می‌شود.
- حذف منوی built-in در endpoint ویرایش Layout رد می‌شود.
- API rate limit و body limit در Backend اعمال می‌شوند.
- callbackهای منو از registry داخلی اعتبارسنجی می‌شوند و تغییر roleهای دکمه فقط در اختیار مالک است.
- مسیر بازکردن منو در Backend، منوهای مدیریتی را برای کاربران عادی رد می‌کند.
- تخصیص شماره، انتقال امتیاز و updateهای Telegram با کلیدهای idempotency در برابر retry محافظت می‌شوند.
- صف durable در `src/main.rs` و `src/db.rs` کارها را با claim/lease، retry limit، backoff و progress ذخیره می‌کند؛ enqueue وضعیت broadcast و queue record به‌صورت اتمیک انجام می‌شود.
- Backup روی همان Volume برای خرابی منطقی مفید است، اما جای نسخهٔ خارج از Volume را نمی‌گیرد.

## 9. معیارهای پذیرش

- هیچ DB یا سرویس موازی ایجاد نشود.
- هیچ Migration با خطای نادیده‌گرفته‌شده commit نشود.
- منوی built-in با payload ناقص حذف نشود.
- initData با HMAC constant-time بررسی شود.
- نقش مدیر در سمت سرور کنترل شود.
- OTP tenant به نشست اصلی یا تاریخچهٔ مالک ربات نشت نکند.
- PASS فقط برای تست اجراشده و دارای شاهد CI صادر شود.
- انتشار Production و Merge به `main` نیازمند تأیید جداگانه است.


## Durable job processing
The latest main baseline includes `src/main.rs` و `src/db.rs` running in the existing Tokio process. `background_jobs` persists work state, attempt count, scheduled retry, lease and progress. The worker atomically claims jobs, recovers expired leases after restart and applies bounded retry/backoff. Broadcast creation and queue insertion are atomic, avoiding a broadcast record without a corresponding durable job. This worker is not a separate service.
