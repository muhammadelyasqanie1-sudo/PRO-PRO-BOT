# PROJECT STATE — PRO PRO BOT

آخرین بازبینی: 2026-12-07 · نسخه: 2.0.0
شاخهٔ کاری: `work/phase2-3-hardening-20261207`

## تعریف محصول
یک باینری Rust به نام `proprob` شامل ربات تلگرام، وب‌سرور Axum، API و Telegram Mini App است. همه به SQLite فعلی متصل‌اند. Mini App یک سرویس مستقل نیست؛ HTML آن داخل همان باینری embed شده است.

## نقش‌ها
| نقش | ربات | Mini App |
|---|---|---|
| کاربر | منو، موجودی، شماره‌ها، امتیاز، دعوت و OTP خصوصی | کاتالوگ، درخواست/آزادسازی شماره، نشست‌ها و پروفایل |
| ادمین | پنل، کاربران، موجودی، broadcast، کانال‌ها، دکمه‌ها و Audit | آمار، کاربران، تنظیمات، broadcast و ویرایشگر منو |
| مالک | مدیریت مدیران و تنظیمات مالک | دسترسی مدیریتی و نمای tenantهای پلتفرم |

## قابلیت‌های موجود در کد (نیازمند تست زنده)
- ربات مرکزی با polling و offset ذخیره‌شده.
- منوهای EN/دری، Handlerهای کاربر و مدیر و callback routing.
- موجودی شماره با تخصیص/آزادسازی اتمیک، TTL و صف provider.
- وبهوک OTP امضاشده، dedupe و ارسال خصوصی؛ اعلان کانال با شماره ماسک‌شده.
- کیف پول/امتیاز، دفتر تراکنش، دعوت، پاداش روزانه و انتقال.
- Broadcast با pause/resume و cursor پایدار.
- Idempotency برای updateهای Telegram، تخصیص شماره‌ها و انتقال/تغییر امتیاز؛ retry نباید عملیات مالی یا تخصیص را دوباره اجرا کند.
- ویرایشگر دکمه‌ها در ربات و Mini App؛ منبع واحد `settings.button_layout_v1`.
- callback targetهای ناشناخته رد می‌شوند؛ تغییر roleهای دکمه فقط برای مالک مجاز است.
- مسیر `bm:open` برای کاربر عادی منوهای مدیریتی `admin_*` را باز نمی‌کند.
- صف durable ارسال همگانی با lease، retry، progress و بازیابی پس از restart فعال است؛ enqueue broadcast و job record اتمیک است.
- Audit log، backup با VACUUM INTO، SQLite WAL و schema version.
- Mini App با initData HMAC سمت سرور، کنترل role و ban، rate limit و body limit.
- اتصال ربات مشتری با BotFather token رمز‌شده و اعتبارسنجی مالکیت bot.
- اتصال کانال مشتری پس از بررسی دسترسی bot و اجازهٔ post.
- نمایش تاریخچهٔ سفارش‌های مشتری فقط برای مالک همان tenant؛ شماره‌ها ماسک و محتوای OTP از این view حذف است.

## تفکیک دادهٔ tenant
- تاریخچهٔ نشست ربات مرکزی فقط شماره‌های با `assigned_tenant_id IS NULL` را نشان می‌دهد.
- سفارش‌های tenant به مالک همان tenant محدودند.
- OTP اختصاصی tenant از مسیر ربات مشتری ارسال می‌شود؛ اگر مسیر موقتاً قابل دسترس نباشد، marker dedupe پاک می‌شود تا provider بتواند رویداد را retry کند.
- اطلاعات OTP و متن پیام در تاریخچهٔ سفارش مالک نمایش داده نمی‌شود.

## محدودیت پلتفرم چندرباتی
توکن مشتری با AES-256-GCM رمز می‌شود و در DB ذخیره می‌گردد. با این حال `src/tenant_runtime.rs` هنوز runtime پایه است: start/help/number و callbackهای دریافت/آزادسازی. این runtime هنوز تمام امکانات ربات مرکزی را ندارد و نباید به‌عنوان feature parity کامل معرفی شود.

## قابلیت‌های آگاهانه غیرفعال
2FA Checker و Withdraw در کد فعلی به‌عنوان قابلیت ساخته‌شده تأیید نشده‌اند؛ دکمه‌های مربوط غیرفعال/پنهان می‌شوند و نباید فعال معرفی شوند.

## ساختار اصلی
- `src/`: منطق Rust، handlers، API، دیتابیس و runtime.
- `webapp/index.html`: Mini App.
- `tests/`: تست‌های خودکار.
- `docs/`: نقشه فنی، وضعیت، تست و استقرار.
- `.github/workflows/`: CI، Security و Release.

## وضعیت استقرار
وضعیت Railway در 2026-12-07 به‌صورت read-only بررسی شد: سرویس `PRO PRO BOT` آنلاین، یک replica، deployment موفق روی `main` و SQLite schema v6 با integrity `ok`. جزئیات در `docs/DEPLOY_STATE.md` ثبت است. هیچ deployment، variable، دامنه، Volume یا دیتابیس Production توسط این بازبینی تغییر نکرده است.

## اولویت‌های بعدی
1. بررسی و تست restore بکاپ در staging.
2. تکمیل تست‌های end-to-end روی Telegram Android/Desktop.
3. تست واقعی دریافت/ارسال OTP از provider و اتصال bot/channel مشتری.
4. تکمیل و تست tenant runtime پیش از معرفی به مشتریان واقعی.
5. تکمیل UX و ترجمه‌ها با حفظ ظاهر فعلی.
6. backup خارج از Volume و مانیتورینگ متمرکز خطا.

## قوانین تحویل
- تغییرات این مرحله فقط روی شاخهٔ کاری انجام شده‌اند.
- هیچ Production یا دیتابیس زنده تغییر نکرده است.
- شاخهٔ کاری فعلی از آخرین `main` ساخته شده؛ Merge به `main` تا تکمیل CI و تأیید مالک انجام نمی‌شود.
- PASS فقط برای تستی صادر شده که در CI واقعاً اجرا و ثبت شده است.

- Latest main durable queue preserved: `background_jobs` + in-process worker, atomic broadcast enqueue, lease recovery, bounded retry/backoff and progress.
- Latest hardening code CI: 75 tests and release build PASS (`47883407952`); Security PASS (`47883407905`).
