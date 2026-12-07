# CHANGELOG — PRO PRO BOT

## Unreleased — 2026-12-07

### معماری و سخت‌سازی پایه
- افزودن `docs/ARCHITECTURE.md` و همسان‌سازی نقشه فنی/وضعیت پروژه با معماری واقعی Rust، Axum، Telegram polling و SQLite مشترک.
- Migrationهای ستونی و ثبت schema version در یک transaction واحد اجرا می‌شوند؛ خطاهای introspection/DDL/update دیگر نادیده گرفته نمی‌شوند و migration ناقص rollback می‌شود.
- DB با schema version جدیدتر از binary رد می‌شود؛ SQLite quick_check غیر از `ok` باعث توقف fail-closed سرویس می‌شود.
- حفظ اجباری منوهای built-in در `buttons::replace_layout`؛ payloadی که یک منوی داخلی را حذف کند قبل از تغییر DB یا state حافظه رد می‌شود.
- اعتبارسنجی HMAC مربوط به Telegram Mini App از `Mac::verify_slice` برای مقایسهٔ constant-time استفاده می‌کند.
- callback targetهای دکمه در برابر registry واقعی ربات اعتبارسنجی می‌شوند؛ callback ناشناخته ذخیره نمی‌شود.
- تغییر نقش owner/admin از Mini App و ویرایشگر تلگرام فقط برای مالک مجاز است.
- تست‌های regression برای rollback migration، نسخهٔ دیتابیس آینده، جلوگیری از حذف منوی داخلی، callback نامعتبر، کنترل نقش و hash hex با حروف بزرگ افزوده شد.

### Idempotency و پردازش امن retry
- افزودن جدول‌های `operation_idempotency` و `telegram_update_cursors`.
- جلوگیری از تخصیص تکراری شماره، انتقال دوبارهٔ امتیاز و پردازش دوبارهٔ Telegram update پس از retry یا restart.
- نتیجهٔ درخواست با همان idempotency key و hash بازگردانده می‌شود؛ استفاده از key برای payload متفاوت رد می‌شود.

### حفظ و همسان‌سازی تغییرات هم‌زمان main
- حفظ ردیابی ساختاریافتهٔ Telegram update با `update_id` و نوع update، بدون ثبت payload خصوصی.
- نشست‌های ربات مرکزی فقط تخصیص‌های غیر tenant را نمایش می‌دهند.
- در شکست موقت مسیر OTP یک tenant، dedupe marker پاک و پاسخ 503 داده می‌شود تا provider بتواند رویداد را مجدداً ارسال کند.
- API `GET /api/bots/orders` تاریخچهٔ سفارش‌ها را فقط برای مالک همان tenant فراهم می‌کند؛ شماره‌ها mask و متن/کد OTP حذف می‌شوند.
- رابط Mini App دارای بخش اتصال ربات مشتری، اتصال کانال OTP و تاریخچهٔ سفارش مشتری شده است؛ اتصال کانال دسترسی bot و اجازهٔ post را بررسی می‌کند.
- `tests/tenant_storage.rs` تست جداسازی سفارش‌ها و retry OTP را پوشش می‌دهد.

### صف پایدار کارها و broadcast
- افزودن/حفظ `background_jobs` و worker درون‌پردازشی با claim اتمیک، lease renewal، retry budget، backoff و progress.
- ایجاد broadcast و queue record در یک transaction اتمیک انجام می‌شود؛ lease منقضی‌شده پس از restart قابل بازیابی است.
- وضعیت صف و progress در پنل مدیریت و Mini App نمایش داده می‌شود.
- تست‌های صف برای claim هم‌زمان، lease recovery، retry limit و atomic enqueue اضافه شده‌اند.

### نتیجهٔ بررسی CI برای کد ادغام‌شده
- GitHub Actions CI: شاخهٔ ترکیبی فعلی 75 تست به‌همراه rustfmt، clippy، build و release build موفق (run `47883407952`؛ کد `cc436fd1`). main مبنا 62 تست موفق داشته است.
- GitHub Actions Security: gitleaks و cargo audit روی شاخهٔ ترکیبی فعلی موفق (run `47883407905`).
- تست زنده Telegram Android/Desktop، provider OTP و Production در این مرحله انجام نشده است.


### Durable background queue (preserved from latest main)
- `background_jobs` and the in-process `src/main.rs` و `src/db.rs` worker provide atomic claim, lease recovery, retry budget, backoff and progress.
- Broadcast and queue records are created in one transaction; jobs survive process restart.
- Queue regression tests in `tests/db.rs` cover concurrent claims, lease recovery, atomic broadcast enqueue, pause/resume/cancel and retry behavior.
- Combined hardening branch: 75 tests and release build passed in CI run `47883407952`; Security passed in `47883407905`.
