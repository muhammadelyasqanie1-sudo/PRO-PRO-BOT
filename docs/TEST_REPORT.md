# TEST REPORT — PRO PRO BOT

تاریخ: 2026-12-07 · کامیت پایه: `5ca8a68` + تغییرات جاری

## آزمون‌های خودکار اجراشده در این محیط

| دستور | نتیجه |
| --- | --- |
| `cargo fmt --check` | PASS |
| `cargo clippy --all-targets` | PASS (بدون خطا؛ هشدارهای از پیش موجود در `telegram.rs`/`emoji.rs` دست‌نخورده ماندند) |
| `cargo test` | PASS — ۳۴ تست |
| `cargo build --release` | PASS (پیش از استقرار اجرا می‌شود) |
| `cargo audit` | PASS — بدون vulnerability؛ فقط ۲ هشدار (chrono unmaintained/بدون نسخهٔ جایگزین، pin-project-lite yanked) |

### پوشش تست‌ها
| فایل | چه چیزی |
| --- | --- |
| `tests/db.rs` | کاربر/دعوت/بن/آمار، ادمین و کانال، TTL شماره، audit، session پایدار، broadcast job، **schema_version و ارتقای دیتابیس قدیمی** |
| `tests/backup.rs` | اسنپ‌شات سازگار، باز شدن بکاپ، چرخش نسخه‌ها، **restore drill ایزوله به مسیر staging جداگانه + SQLite quick_check + اثبات استقلال از دیتابیس منبع** |
| `tests/buttons.rs` | ویرایش زیرمنوها، حفظ callbackها، رندر نشدن دکمه‌های فیچر ناتمام، **اعتبارسنجی ذخیرهٔ چیدمان از Mini App** |
| `tests/admin_smoke.rs` | پنل ادمین روی سرور جعلی تلگرام (بدون ارسال واقعی) |
| `tests/miniapp_auth.rs` | امضای `initData`، انقضا، فیلد تکراری، توکن اشتباه |
| `tests/miniapp_frontend.rs` | وجود مسیرها/هوک‌های لازم در رابط وب، مسیرهای کاربر، کنترل ارسال همگانی و **ویرایشگر دکمه‌ها** |
| `tests/premium_emoji.rs` | تبدیل ایموجی پرمیوم |

## آزمون‌های دستی (در این محیط)

| سناریو | وضعیت | شاهد |
| --- | --- | --- |
| بیلد و بوت سرویس در Railway | PASS | لاگ `Started as @MyNuMbErFinalBOT` و `Mini App web server listening` |
| `/health` و `/ready` | PASS | HTTP 200 |
| ادامهٔ offset آپدیت‌ها پس از ری‌استارت | PASS | لاگ `Resuming Telegram updates from offset …` |
| بکاپ خودکار | PASS | لاگ `Database backup written to /data/backups/…` |
| Restore Drill روی دیتابیس موقت | PASS — CI 47863047286 (cargo test) | | تست جدید snapshot را به فایل دیتابیس مستقل کپی می‌کند، integrity و داده‌های نمونه را می‌سنجد و مستقل‌بودن staging را بررسی می‌کند |
| Restore واقعی در Railway staging | BLOCKED / NOT RUN | پروژه فعلاً فقط environment به نام `production` دارد؛ برای جلوگیری از هرگونه ریسک روی داده‌های زنده، restore روی volume تولیدی اجرا نشده است |
| `/start`, دکمه‌ها, Callbackها در تلگرام واقعی | BLOCKED | اکانت ادمین/چت واقعی در این محیط نیست |
| باز شدن Mini App داخل تلگرام و نمایش روی گوشی | BLOCKED | نیاز به کلاینت تلگرام واقعی |
| دریافت OTP واقعی از ارائه‌دهنده | BLOCKED | نیاز به secret وبهوک و ترافیک واقعی |
| رفتار در قطع اینترنت | NOT TESTED | فقط retry/backoff کد بازبینی شد |

## آزمون‌های پیشنهادی بعدی (نیازمند اپراتور)
1. `/start` و همهٔ دکمه‌های منو در Android و Desktop.
2. باز کردن Mini App با کاربر عادی: دریافت شماره، دیدن OTP، آزادسازی.
3. Pause/Resume ارسال همگانی و یک ری‌استارت عمدی در میانهٔ ارسال.
4. پس از فراهم‌شدن environment و volume مستقل Railway، اجرای drill عملیاتی روی staging و ثبت checksum، زمان بازیابی، schema version و row counts.


جزئیات و مرزهای ایمنی: `docs/BACKUP_RESTORE_DRILL.md`.
