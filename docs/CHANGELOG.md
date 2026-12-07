# CHANGELOG — PRO PRO BOT

## Unreleased

### Mini App برای کاربران (نه فقط ادمین)
- احراز هویت به دو لایه تقسیم شد: `telegram_user` (هویت + مسدودی + تعمیر) و `require_admin` (نقش). همهٔ `/api/admin/*` فقط از مسیر دوم عبور می‌کنند.
- کاربر عادی حالا `GET /api/me`, `GET /api/catalog`, `GET /api/sessions`, `POST /api/number` را دارد.
- `POST /api/number/release` اضافه شد تا کاربر شمارهٔ خودش را آزاد کند.
- در رابط وب: انتخاب کشور از فهرست برای دریافت شماره، دکمهٔ آزادسازی روی هر شماره، مخفی شدن تب «نمای کلی» برای غیرادمین و شروع از «موجودی».
- دکمهٔ «📱 MINI APP» به منوی اصلی ربات اضافه شد (با ارتقای چیدمان ذخیره‌شدهٔ نصب‌های موجود).
- `/app` دیگر فقط برای ادمین نیست.

### کنترل ارسال همگانی از Mini App
- `GET /api/admin/broadcast` وضعیت زنده (status، sent/blocked/failed، تعداد باقی‌مانده).
- `POST /api/admin/broadcast` با `action`: `pause` | `resume` | `discard`؛ هر سه در audit log ثبت می‌شوند.

### پاک‌سازی قابلیت‌های نمایشی
- دکمه‌های `menu_2fa` (CHECKER) و `menu_withdraw` (WITHDRAW) دیگر رندر نمی‌شوند؛ در ویرایشگر دکمه ⚪ غیرفعال می‌مانند و کالبک قدیمی پیام صادقانه می‌دهد.

### امنیت
- `serde_json` از 1.0.154 به 1.0.157 ارتقا یافت تا دو advisory (RUSTSEC-2026-0649 و RUSTSEC-2026-0650) برطرف شوند؛ `cargo audit` حالا بدون vulnerability است.
- سقف نرخ ۱۲۰ درخواست/۶۰ ثانیه برای هر کاربر روی Mini App API (پاسخ 429).
- محدودیت ۶۴KB برای بدنهٔ درخواست‌های Mini App.

### دیتابیس
- جدول `schema_version` و مهر نسخه (`Db::SCHEMA_VERSION = 3`)، همراه تست ارتقای دیتابیس قدیمی.

### مستندات
- `docs/PROJECT_STATE.md`، `docs/TECHNICAL_MAP.md`، `docs/CHANGELOG.md`، `docs/TEST_REPORT.md`، `docs/DEPLOY_STATE.md`.
- اصلاح drift README (اشاره به `ci.yml` به‌جای `tests.yml` ناموجود) و افزودن دسترسی Mini App برای کاربران.

## قبلی (طبق تاریخچهٔ مخزن)
- `5ca8a68` ارسال همگانی قابل توقف/ادامه با ادامه پس از ری‌استارت.
- `13236d2` Audit log اقدامات مدیریتی.
- `cf7ce07` بکاپ خودکار پایگاه‌داده و نگهداری نسخه‌ها.
- `019b60f` پایداری نشست‌ها، اسلات ارسال همگانی و offset آپدیت‌ها.
- `20aa859` حذف توکن ربات از پیام‌های خطا.
- `db8d975` چرخهٔ عمر شماره (TTL، آزادسازی، شمارش اختصاص).
