# DEPLOY STATE — PRO PRO BOT

## میزبان ثبت‌شده
- پلتفرم مستندشده: Railway (project `PRO-PRO-BOT`)
- سرویس مستندشده: `pro-pro-bot` (region: iad، ۱ replica)
- دامنهٔ ثبت‌شده: `https://pro-pro-bot-production.up.railway.app`
- بیلد: Dockerfile (Rust builder و Debian runtime)
- Volume: `/data` → `DB_PATH=/data/bot.db`
- Healthcheck ثبت‌شده: `GET /ready`، همچنین `GET /health`
- سیاست ری‌استارت ثبت‌شده: `ON_FAILURE` با حداکثر ۱۰ تلاش
- منبع deploy ثبت‌شده: شاخهٔ `main`

**محدودیت اعتبار:** موارد بالا از سابقهٔ مستند پروژه هستند و در این ممیزی به‌صورت زنده از Railway بازخوانی نشده‌اند. فعال بودن این سرویس/دامنه و deployment فعلی تأیید نشده است. تا بررسی read-only از Railway، این اطلاعات را نباید شاهد وضعیت کنونی Production دانست.

## متغیرهای محیطی
لازم: `BOT_TOKEN`, `OWNER_ID`, `DB_PATH=/data/bot.db`, `PORT` (Railway).
بسته به قابلیت: `MINI_APP_URL`, `LOG_LEVEL`, `BROADCAST_RATE`, `AUGESTEL_API_BASE`, `AUGESTEL_API_KEY`, `AUGESTEL_MESSAGES_PATH`, `KSI_WEBHOOK_SECRET`, `OTP_CHANNEL_ID`.
برای اتصال botهای مشتری: `BOT_TOKEN_ENCRYPTION_KEY` (کلید 32-byte hex؛ برای رمزگشایی داده‌های موجود باید ثابت بماند).

مقادیر واقعی Secrets در این فایل یا Git نوشته نمی‌شوند.

## سابقهٔ آخرین deployment ثبت‌شده
- مستندات قدیمی آخرین موفقیت را روی Commit `5ca8a68` ثبت کرده‌اند.
- این سابقه، موفقیت deployment روی Commit فعلی `main` را اثبات نمی‌کند.
- هیچ متغیر، دامنه، Volume یا deployment در این مرحله تغییر نکرده است.

## CI/CD
- `.github/workflows/ci.yml`: rustfmt، clippy، build، test و release build.
- `.github/workflows/security.yml`: gitleaks و cargo audit.
- `.github/workflows/release.yml`: release مبتنی بر tagهای `v*`.
- CI روی Commit مبنای فعلی `ee3ffa320761beb1d750274d1b4484e58643fb2e` با 62 تست موفق ثبت شده است (CI run `47882449538`). Security نیز موفق است (run `47882449490`). شاخهٔ کاری `work/phase2-3-hardening-20261207` روی کد Commit `cc436fd1`، CI شامل 75 تست و release build موفق دارد (run `47883407952`) و Security نیز موفق است (run `47883407905`). این تغییرات هنوز روی main یا Production منتشر نشده‌اند.

## انتشار و Rollback
هرگونه انتشار Production نیازمند تأیید جداگانه است. قبل از انتشار: تست CI، بررسی diff، تأیید backup و health/readiness لازم است. این شاخهٔ کاری از main جداست و خودکار به Production متصل نشده است، مگر اینکه Railway خارج از این ممیزی تنظیم متفاوتی داشته باشد.

## بازیابی
Snapshotها در `<db dir>/backups` روی همان Volume ذخیره می‌شوند. این روش برای snapshotهای دیتابیس مفید است اما در حذف کل Volume محافظت خارج‌از‌سایت نیست. بازیابی واقعی باید ابتدا روی محیط آزمایشی انجام شود.


## Latest repository baseline and isolated hardening branch — 2026-12-07
- Latest main: `ee3ffa320761beb1d750274d1b4484e58643fb2e`; CI `47882449538` passed with 62 tests and release build; Security `47882449490` passed.
- Working branch `work/phase2-3-hardening-20261207`: code commit `cc436fd1`; CI `47883407952` passed with 75 tests and release build; Security `47883407905` passed.
- The branch includes the durable queue from latest main. It has not been merged or deployed. No Railway environment variables, production database or user data were changed.
