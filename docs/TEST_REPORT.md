# TEST REPORT — PRO PRO BOT

تاریخ بازبینی: 2026-12-07

## CI شاخهٔ کاری

| مرجع | نتیجه | شواهد |
|---|---|---|
| کد hardening روی main دارای صف · `cc436fd1` | PASS | CI `47883407952`: rustfmt، clippy، build، 75 تست و release build موفق. |
| Security شاخهٔ کاری | PASS | `47883407905`: gitleaks و cargo audit موفق. |
| main مبنا · `ee3ffa32` | PASS | CI `47882449538`: 62 تست و release build موفق. |
| Security main | PASS | `47882449490`: gitleaks و cargo audit موفق. |
| CI docs-only head فعلی | NOT TESTED | کد نسبت به `cc436fd1` تغییر نکرده؛ این Commit فقط مستندات را اصلاح می‌کند. |

## پوشش تست‌ها
- `tests/db.rs`: migration rollback، رد schema آینده، cursorهای Telegram، idempotency تخصیص شماره و انتقال امتیاز.
- `tests/db.rs`: claim هم‌زمان background job، lease recovery، retry budget، progress، pause/resume/cancel و atomic broadcast enqueue.
- `tests/backup.rs`: snapshot، retention و restore drill ایزوله.
- `tests/buttons.rs`: callback registry، نقش مالک، جلوگیری از دسترسی کاربر عادی به منوی admin، اعتبارسنجی action و حفظ layout.
- `tests/miniapp_auth.rs`: امضای initData، انقضا، فیلد تکراری و hash با حروف بزرگ.
- `tests/miniapp_frontend.rs`: مسیرهای رابط، responsive desktop و keyboard focus.
- `tests/admin_smoke.rs`, `tests/tenant_storage.rs`: مسیرهای مدیریت و جداسازی tenant.

## بررسی زندهٔ زیرساخت (read-only)
- Railway production service status: ONLINE، یک replica، latest deployment SUCCESS؛ این وضعیت جایگزین تست عملکرد end-to-end نیست.
- Startup log: schema migration 5→6 و SQLite integrity `ok`.
- بررسی logهای پس از deploy: نشانهٔ متنی WARN/ERROR/panic پیدا نشد.

## سناریوهای واقعی هنوز اجرا نشده

| سناریو | وضعیت |
|---|---|
| `/start` در تلگرام واقعی | NOT TESTED |
| دکمه‌ها و Callbackها در Android/Desktop واقعی | NOT TESTED |
| Mini App در Telegram WebView واقعی | NOT TESTED |
| دریافت OTP از provider واقعی | NOT TESTED |
| اتصال کانال و ربات مشتری واقعی | NOT TESTED |
| Restore روی Railway staging | NOT RUN |
| قطع اینترنت و reconnect واقعی | NOT TESTED |

## مرز اعتبار
نتایج PASS فقط مربوط به Commitها و runهای مشخص‌شده هستند. تست‌های GitHub Actions جایگزین تست زنده Telegram، provider یا Railway نیستند. هیچ Production deployment یا دیتابیس واقعی در این مرحله تغییر نکرده است.