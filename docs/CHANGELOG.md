# CHANGELOG — PRO PRO BOT

## Unreleased — 2026-12-07

### معماری و سخت‌سازی پایه
- افزودن `docs/ARCHITECTURE.md` و همسان‌سازی نقشه فنی/وضعیت پروژه با معماری واقعی Rust، Axum، Telegram polling و SQLite مشترک.
- Migrationهای ستونی و ثبت schema version در یک transaction واحد اجرا می‌شوند؛ خطاهای introspection/DDL/update دیگر نادیده گرفته نمی‌شوند و migration ناقص rollback می‌شود.
- DB با schema version جدیدتر از binary رد می‌شود؛ SQLite quick_check غیر از `ok` باعث توقف fail-closed سرویس می‌شود.
- حفظ اجباری منوهای built-in در `buttons::replace_layout`؛ payloadی که یک منوی داخلی را حذف کند قبل از تغییر DB یا state حافظه رد می‌شود.
- اعتبارسنجی HMAC مربوط به Telegram Mini App از `Mac::verify_slice` برای مقایسهٔ constant-time استفاده می‌کند.
- تست‌های regression برای rollback migration، نسخهٔ دیتابیس آینده، جلوگیری از حذف منوی داخلی و hash hex با حروف بزرگ افزوده شد.

### حفظ و همسان‌سازی تغییرات هم‌زمان main
- حفظ ردیابی ساختاریافتهٔ Telegram update با `update_id` و نوع update، بدون ثبت payload خصوصی.
- نشست‌های ربات مرکزی فقط تخصیص‌های غیر tenant را نمایش می‌دهند.
- در شکست موقت مسیر OTP یک tenant، dedupe marker پاک و پاسخ 503 داده می‌شود تا provider بتواند رویداد را مجدداً ارسال کند.
- API `GET /api/bots/orders` تاریخچهٔ سفارش‌ها را فقط برای مالک همان tenant فراهم می‌کند؛ شماره‌ها mask و متن/کد OTP حذف می‌شوند.
- رابط Mini App دارای بخش اتصال ربات مشتری، اتصال کانال OTP و تاریخچهٔ سفارش مشتری شده است؛ اتصال کانال دسترسی bot و اجازهٔ post را بررسی می‌کند.
- `tests/tenant_storage.rs` تست جداسازی سفارش‌ها و retry OTP را پوشش می‌دهد.

### نتیجهٔ بررسی CI برای کد ادغام‌شده
- GitHub Actions CI: rustfmt، clippy، build، cargo test (46 تست) و release build موفق.
- GitHub Actions Security: gitleaks و cargo audit موفق.
- تست زنده Telegram Android/Desktop، provider OTP و Production در این مرحله انجام نشده است.
