# TEST REPORT — PRO PRO BOT

تاریخ بازبینی: 2026-12-07

## شواهد CI

| مرجع | نتیجه | جزئیات |
|---|---|---|
| `main` · `75b6c8b5` · CI `47877542773` | PASS | rustfmt، clippy، build، cargo test و release build؛ 55 تست موفق. |
| `main` · Security `47877543229` | PASS | gitleaks و cargo audit موفق. |
| hardening snapshot · `c47a5be7` · CI `47871363901` | PASS | rustfmt، clippy، build، cargo test و release build؛ 50 تست موفق. |
| hardening snapshot · Security `47871363800` | PASS | gitleaks و cargo audit موفق. |
| شاخهٔ ترکیبی فعلی · کد `f1ac5462` · CI `47881728866` | PASS | rustfmt، clippy، build، cargo test با 67 تست و release build همگی موفق. |

**مرز اعتبار:** نتیجهٔ 67 تست و مراحل Build مربوط به کد Commit `f1ac5462` است؛ پس از آن فقط مستندات به‌روزرسانی شده‌اند. اجرای محلی Cargo در این محیط انجام نشده است.

## پوشش تست‌ها
- `tests/db.rs`: migration قدیمی، نسخهٔ schema، cursorهای Telegram، idempotency تخصیص شماره/انتقال امتیاز، هم‌زمانی و عملیات دیتابیس.
- `tests/backup.rs`: snapshot، چرخش بکاپ و restore drill ایزوله روی دیتابیس آزمایشی.
- `tests/buttons.rs`: حفظ منوهای built-in، اعتبارسنجی actionها، نقش‌ها و جلوگیری از تغییر حافظه در شکست ذخیره.
- `tests/miniapp_auth.rs`: امضای initData، انقضا، فیلد تکراری و hash با حروف بزرگ.
- `tests/admin_smoke.rs`: مسیرهای پنل مدیریت با Telegram API جعلی.
- `tests/tenant_storage.rs`: جداسازی داده‌های tenant و مسیر retry.
- `tests/miniapp_frontend.rs`: مسیرها و رفتارهای کلیدی رابط Mini App.

## امنیت و بررسی استاتیک

- Gitleaks: PASS (run `47881728912`).
- Cargo Audit: PASS (run `47881728912`).
- هیچ credential واقعی در مستندات یا کد افزوده نشده است.

## سناریوهای زنده

| سناریو | وضعیت |
|---|---|
| `/start` در تلگرام واقعی | NOT TESTED |
| تمام دکمه‌ها و Callbackها در Android/Desktop | NOT TESTED |
| بازشدن Mini App در Telegram WebView واقعی | NOT TESTED |
| دریافت OTP از provider واقعی | NOT TESTED |
| اتصال ربات مشتری و کانال OTP واقعی | NOT TESTED |
| Restore روی Railway staging | BLOCKED / NOT RUN |
| رفتار هنگام قطع اینترنت واقعی | NOT TESTED |

## معیار تحویل
فقط نتیجهٔ اجرای ثبت‌شده در GitHub Actions یا آزمایش واقعی دارای شاهد می‌تواند PASS شود. تست محلی، Telegram واقعی و Production از این محیط ادعا نمی‌شود.