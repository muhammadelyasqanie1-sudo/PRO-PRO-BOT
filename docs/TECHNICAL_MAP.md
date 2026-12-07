# TECHNICAL MAP — PRO PRO BOT

## اجرا
`src/main.rs`:
1. `Settings::load()` از env (`.env` محلی).
2. `Db::open()` → اسکیمای کامل + migrationهای ستونی + مهر `schema_version`.
3. `buttons::init` / `emoji::reload` / `i18n::apply_button_customizations`.
4. `Tg::new_with_base` (`getMe`) و `setMyCommands`.
5. تسک‌های پس‌زمینه: وب‌سرور (`miniapp::run`)، premium emoji، janitor شماره‌ها (۶۰s)، بکاپ (شروع ۶۰s سپس هر ساعت)، ادامهٔ ارسال همگانی قطع‌شده.
6. حلقهٔ polling با `offset` ذخیره‌شده در `settings.tg_offset`.

## لایه‌ها
| مسیر | مسئولیت |
| --- | --- |
| `src/telegram.rs` | ساخت `Ctx`، guard (ثبت کاربر، بن، تعمیر، عضویت اجباری)، مسیریابی command/callback/text |
| `src/handlers/user.rs` | منوی کاربر، دریافت شماره، شماره‌های من، کیف پول، دعوت، Mini App، زبان |
| `src/handlers/admin.rs` | آمار، ارسال همگانی (شامل Pause/Resume)، بن، کانال‌ها، ادمین‌ها، شماره‌ها/TTL، Audit، `handle_state` فلوهای متنی |
| `src/handlers/{extra_admin,emoji_admin,buttons_admin}.rs` | API Key/امتیاز، ایموجی پرمیوم، ویرایشگر دکمه و منو |
| `src/miniapp.rs` | احراز هویت `initData`، مسیرهای `/api/*`، رابط وب، `/health`، `/ready`، وبهوک KSI |
| `src/db.rs` | تمام SQL، اسکیما، migration، session/audit/broadcast/backup helpers |
| `src/buttons.rs` | چیدمان دکمه‌ها و منوها در `settings.button_layout_v1` |
| `src/keyboards.rs` | ساخت markup (inline/reply)، fallbackهای سازگار با دیتابیس‌های قدیمی |
| `src/i18n.rs` | متن‌های English/دری، جای‌گذاری، شخصی‌سازی لیبل دکمه‌ها |
| `src/api.rs` | کلاینت Bot API با redact توکن و fallback ایموجی |
| `src/otp_api.rs` | همگام‌سازی موجودی ارائه‌دهنده (Augestel) |
| `src/membership.rs` | بررسی عضویت کانال‌های اجباری با کش |
| `src/backup.rs` | `VACUUM INTO`، زمان‌بندی، نگهداری نسخه‌ها |

## مدل داده (SQLite، WAL)
- `users` (id, lang, referrer_id, referrals, points, is_banned, is_active, joined_at, last_seen)
- `phone_numbers` (status: available/assigned، `assigned_at`، ایندکس `(status, service, country)` و `(status, assigned_at)`)
- `otp_messages` (کلید یکتای `provider_key` برای dedup)
- `pending_provider_numbers` (صف بررسی ادمین)
- `admins`, `channels`, `settings`, `api_keys`, `points_ledger`
- `user_sessions` (JSON وضعیت ویزارد؛ `last_request` در حافظه)
- `audit_log` (نگهداری ۲۰۰۰ ردیف آخر)
- `broadcast_job` (تک‌ردیفی: status، cursor، شمارنده‌ها)
- `schema_version` (نسخهٔ اسکیما؛ `Db::SCHEMA_VERSION = 3`)

## مسیرهای HTTP
- عمومی: `GET /`، `GET /health`، `GET /ready`
- وبهوک: `POST /webhooks/ksiiprn` (HMAC-SHA256 روی بدنهٔ خام، ۵۰۳ اگر secret تنظیم نشده)
- کاربر (initData معتبر + کاربر ثبت‌شده + غیرمسدود + خارج از تعمیر): `GET /api/me`, `GET /api/catalog`, `GET /api/sessions`, `POST /api/number`, `POST /api/number/release`
- ادمین: `GET /api/admin/overview`, `GET|POST /api/admin/user`, `GET|POST /api/admin/settings`, `GET|POST /api/admin/broadcast`, `GET|POST /api/admin/buttons`, `POST /api/admin/provider-sync`, `POST /api/admin/number`, `POST /api/admin/service`, `POST /api/admin/services`

همهٔ پاسخ‌ها `no-store`؛ بدنهٔ درخواست حداکثر ۲۵۶KB؛ سقف نرخ ۱۲۰ درخواست در ۶۰ ثانیه به‌ازای هر کاربر؛ شماره‌گیری حداقل ۵ ثانیه فاصله.

ویرایشگر دکمه‌ها در Mini App همان `settings.button_layout_v1` را می‌خواند و می‌نویسد که ویرایشگر ربات استفاده می‌کند؛ اعتبارسنجی در `buttons::replace_layout` انجام می‌شود و پس از ذخیره، `LAYOUT` در حافظه هم به‌روز می‌شود تا تغییر بلافاصله در پیام بعدی ربات دیده شود.

## جریان‌های کلیدی
1. **دریافت شماره**: انتخاب سرویس/کشور → `assign_phone_number` (UPDATE شرطی، اتمیک) → نمایش شماره + دکمهٔ آزادسازی.
2. **OTP**: وبهوک امضا‌شده → `save_otp_once` → تطبیق شماره با مالک → ارسال قالب OTP + کانال اختیاری.
3. **ارسال همگانی**: تأیید ادمین → `BroadcastJob` در DB → حلقهٔ `copyMessage` با ذخیرهٔ `cursor` بعد از هر کاربر → Pause/Resume/ادامه پس از ری‌استارت.
4. **بکاپ**: `VACUUM INTO` در `<db dir>/backups`، چرخش با `keep_count`، قابل باز شدن با `Db::open`.

## تست
`cargo test` — ۳۲ تست: DB/مستندات داده، بکاپ، اعتبارسنجی initData، رندر دکمه‌ها، رابط Mini App، smoke پنل ادمین با سرور جعلی تلگرام.
