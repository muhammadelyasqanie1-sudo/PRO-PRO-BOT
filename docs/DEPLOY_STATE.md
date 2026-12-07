# DEPLOY STATE — PRO PRO BOT

## میزبان فعلی
- پلتفرم: Railway (project `PRO-PRO-BOT`)
- سرویس: `pro-pro-bot` (region: iad، ۱ replica)
- دامنهٔ عمومی: `https://pro-pro-bot-production.up.railway.app`
- بیلد: `Dockerfile` (مرحلهٔ build با `rust:1-slim`، اجرا با `debian:bookworm-slim`)
- Volume: `/data` → `DB_PATH=/data/bot.db`
- Healthcheck: `GET /ready` (اجرای `SELECT 1`)، همچنین `GET /health`
- سیاست ری‌استارت: `ON_FAILURE` با حداکثر ۱۰ تلاش
- دیپلوی: خودکار از شاخهٔ `main`

## متغیرهای محیطی لازم (مقادیر در Railway → Variables، هرگز در Git)
`BOT_TOKEN`, `OWNER_ID`, `DB_PATH=/data/bot.db`, `LOG_LEVEL`, `BROADCAST_RATE`, `MINI_APP_URL`, `PORT` (Railway)
اختیاری: `AUGESTEL_API_BASE`, `AUGESTEL_API_KEY`, `AUGESTEL_MESSAGES_PATH`, `KSI_WEBHOOK_SECRET`, `OTP_CHANNEL_ID`, `BUTTON_STYLES`

قاعدهٔ امنیتی: `KSI_WEBHOOK_SECRET` خالی باشد، مسیر وبهوک ۵۰۳ می‌دهد؛ `AUGESTEL_API_KEY` خالی باشد همگام‌سازی غیرفعال است.

## وضعیت آخرین دیپلوی
- آخرین دیپلوی تأییدشده: کامیت `5ca8a68` — وضعیت **SUCCESS**، `/health` و `/ready` = ۲۰۰.
- لاگ استارت: `Started as @MyNuMbErFinalBOT`، `Mini App web server listening on 0.0.0.0:8080`، `Resuming Telegram updates from offset …`.

## CI/CD
- `.github/workflows/ci.yml`: `rustfmt` → `clippy` → `cargo build` + `cargo test` → release build.
- `.github/workflows/security.yml`: gitleaks (اسکن secret) + `cargo audit` (در حال حاضر به‌دلیل advisoryهای وابستگی قرمز است و بیلد/دیپلوی را متوقف نمی‌کند).
- `.github/workflows/release.yml`: ساخت artifact و GitHub Release برای تگ‌های `v*`.

## رویهٔ انتشار
1. `cargo fmt --check && cargo clippy --all-targets && cargo test`.
2. Commit کوچک و قابل بازبینی، سپس push به `main`.
3. انتظار برای دیپلوی Railway و بررسی وضعیت `SUCCESS`.
4. بررسی `/health` و `/ready` و لاگ استارت.
5. در صورت خطا: Rollback از پنل Railway به دیپلوی سالم قبلی؛ دیتابیس روی Volume دست‌نخورده می‌ماند و از `/data/backups` قابل بازیابی است.

## بازیابی اضطراری
1. دیپلوی سالم قبلی را در Railway → Deployments فعال کنید.
2. فایل بکاپ را از `/data/backups/bot-*.db` بردارید.
3. با `DB_PATH` به فایل بکاپ سرویس را موقتاً اجرا و صحت داده را بررسی کنید، سپس جایگزین `bot.db` کنید.
