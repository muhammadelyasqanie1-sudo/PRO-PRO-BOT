# PROJECT STATE — PRO PRO BOT

آخرین بازبینی: 2026-12-07 · نسخه: 2.0.0
Commit مبنا: `4193747e2b5c14cad075967c0a84eeb0030d5e4f`
شاخهٔ کاری ممیزی/سخت‌سازی: `audit/phase2-3-hardening-2026-12-07`

## تعریف محصول
یک باینری Rust به نام `proprob` شامل ربات تلگرام، وب‌سرور Axum، API و رابط Telegram Mini App، همه متصل به دیتابیس SQLite فعلی. Mini App فایل جداگانه یا Backend موازی نیست؛ HTML آن داخل باینری embed می‌شود.

## نقش‌ها
| نقش | ربات | Mini App |
|---|---|---|
| کاربر | منو، موجودی، شماره‌ها، امتیاز، دعوت و دریافت OTP | کاتالوگ، درخواست/آزادسازی شماره، مشاهده session/OTP و پروفایل |
| ادمین | پنل، کاربران، موجودی، broadcast، کانال‌ها، دکمه‌ها و گزارش | آمار، کاربران، تنظیمات، broadcast و ویرایشگر منو |
| مالک | مدیریت مدیران و امکانات مالک | دسترسی مدیریتی و نمای کلی tenantها |

## قابلیت‌های موجود در کد (هنوز نیازمند تست زنده)
- ربات اصلی با polling و offset ذخیره‌شده.
- منوهای دوزبانه EN/دری، handlerهای کاربر و مدیر و callback routing.
- موجودی شماره با تخصیص/آزادسازی اتمیک، TTL و صف شماره‌های provider.
- دریافت OTP از وبهوک KSI امضاشده، dedupe و ارسال خصوصی؛ اعلان کانال شماره را ماسک می‌کند.
- کیف پول/امتیاز، دفتر تراکنش، دعوت، پاداش روزانه و انتقال.
- broadcast با pause/resume و cursor پایدار.
- ویرایشگر دکمه‌ها در ربات و Mini App؛ چیدمان در `settings.button_layout_v1`.
- Audit log، backup با VACUUM INTO، SQLite WAL و schema version.
- Mini App با initData HMAC سمت سرور، کنترل نقش و ban، rate limit، body limit و صفحات کاربر/مدیر.

## پلتفرم چندرباتی مشتریان — محدودیت مهم
توکن مشتریان با AES-256-GCM رمز می‌شود و در DB ذخیره می‌گردد. runtime برای هر bot polling مستقل و tenant-scoped data/order دارد. اما `src/tenant_runtime.rs` صریحاً یک مرحلهٔ پایه است: /start، /help، /number و callbackهای انتخاب/آزادسازی شماره. این runtime هنوز تمام امکانات ربات اصلی را ندارد؛ نباید آن را feature parity کامل معرفی کرد.

## قابلیت‌هایی که نباید نمایشی باشند
2FA Checker و Withdraw در کد حاضر به‌عنوان قابلیت ساخته‌شده تأیید نشده‌اند؛ دکمه‌های متناظر در layout غیرفعال/پنهان می‌شوند و تا زمان پیاده‌سازی واقعی نباید فعال شوند.

## ساختار اصلی
- `src/`: منطق Rust، handlers، API، دیتابیس و runtime.
- `webapp/index.html`: Mini App.
- `tests/`: تست‌های خودکار.
- `docs/`: نقشه فنی، وضعیت، تست و استقرار.
- `.github/workflows/`: CI، Security و Release.

## وضعیت استقرار
مستند استقرار Railway در `docs/DEPLOY_STATE.md` اطلاعات آخرین deployment ثبت‌شده را حفظ می‌کند. وضعیت Live مربوط به Commit فعلی در این ممیزی از Railway خوانده نشده است؛ بنابراین active بودن production تأیید نشده است. هیچ تغییری روی هاست انجام نشده است.

## کارهای اولویت‌دار
1. مهاجرت دیتابیس fail-safe و rollback در صورت خطا.
2. جلوگیری قطعی از حذف built-in menuها از API ذخیرهٔ layout.
3. مقایسه constant-time امضای Mini App.
4. تست جامع backend و handlerها و همسان‌سازی گزارش‌ها.
5. تکمیل UX و ترجمه‌ها با حفظ طرح فعلی.
6. تکمیل و تست tenant runtime قبل از معرفی آن به مشتریان واقعی.
7. تست end-to-end واقعی روی Telegram Android/Desktop و OTP provider.
8. ارزیابی backup خارج از Volume و مانیتورینگ.

## قوانین تحویل
- تغییرات فقط روی شاخهٔ کاری.
- بدون دست‌کاری Production یا دیتابیس زنده.
- بدون Merge به `main` تا بازبینی و تأیید مالک.
- PASS فقط برای تست واقعاً اجراشده با شاهد CI/log معتبر.
