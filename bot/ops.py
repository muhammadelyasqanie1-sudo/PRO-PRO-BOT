"""Operations kit for PRO+PRO bot, installed as an additive layer.

Covers four roadmap areas in one module:

1. Structured logging      - JSON lines on stdout plus an optional rotating file.
2. Smart rate limiting     - per-user token bucket in front of every handler,
                             with a polite bilingual warning; the owner and all
                             Telegram traffic outside private chats are exempt.
3. Reliability             - daily compressed database backups (SQLite online
                             backup API, safe with WAL), pruned automatically;
                             /ops/health and /ops/metrics endpoints for uptime
                             monitors; Prometheus-style counters for updates,
                             throttles, OTP deliveries and payments.
4. Admin controls          - an "Ops & backups" section in the admin panel
                             (backup now, status, metrics snapshot).

Everything is wired through install(), which wraps build_application /
_post_init / _post_shutdown the same way premium_setup does, so existing
modules stay untouched. Additive by design: every optional feature degrades
gracefully when its environment variable is unset.
"""
from __future__ import annotations

import asyncio
import gzip
import json
import logging
import os
import shutil
import sqlite3
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path

from aiohttp import web
from telegram import InlineKeyboardButton, InlineKeyboardMarkup, Update
from telegram.error import TelegramError
from telegram.ext import (
    Application,
    ApplicationHandlerStop,
    CallbackQueryHandler,
    ContextTypes,
    TypeHandler,
)

log = logging.getLogger("ops")

_THROTTLE_TEXT = (
    "Slow down a little - you are sending messages too fast. "
    "Please wait a few seconds and try again.\n\n"
    "کمی آرام‌تر - پیام‌ها را خیلی سریع می‌فرستید. چند ثانیه صبر کنید و دوباره تلاش کنید."
)
_BACKUP_NOTE = (
    "Copy of bot.db made with SQLite's online backup API (safe while the bot "
    "is running), compressed with gzip. Restore by stopping the bot, "
    "decompressing the file and pointing DB_PATH at it."
)


class Metrics:
    """Process-wide counters, flushed to ops_events periodically."""

    KINDS = ("updates", "throttled", "otp_delivered", "stars_paid", "tickets_opened", "backups")

    def __init__(self) -> None:
        self.started = time.monotonic()
        self.counters: dict[str, int] = {kind: 0 for kind in self.KINDS}
        self._pending: dict[str, int] = {kind: 0 for kind in self.KINDS}

    def tick(self, kind: str, value: int = 1) -> None:
        if kind not in self.counters:
            self.counters[kind] = 0
            self._pending[kind] = 0
        self.counters[kind] += value
        self._pending[kind] += value

    async def flush(self, extdb) -> None:
        if extdb is None:
            return
        pending, self._pending = self._pending, {k: 0 for k in self._pending}
        for kind, value in pending.items():
            if value:
                try:
                    await extdb.log_event(kind, value)
                except Exception:  # noqa: BLE001 - metrics must never break the bot
                    log.debug("Could not flush metric %s", kind, exc_info=True)

    def uptime_seconds(self) -> int:
        return int(time.monotonic() - self.started)

    def render(self) -> str:
        lines = [
            "# HELP bot_uptime_seconds Process uptime",
            "# TYPE bot_uptime_seconds gauge",
            f"bot_uptime_seconds {self.uptime_seconds()}",
        ]
        for kind, value in sorted(self.counters.items()):
            lines.append(f"bot_{kind}_total {value}")
        return "\n".join(lines) + "\n"


METRICS = Metrics()


class RateLimiter:
    """Token bucket per private-chat user, checked before every handler.

    RATE_LIMIT_RATE   sustained messages per second (default 0.5 = 30/minute)
    RATE_LIMIT_BURST  maximum short burst (default 12)
    """

    def __init__(self, rate: float, burst: int) -> None:
        self.rate = max(0.05, float(rate))
        self.burst = max(1.0, float(burst))
        self.buckets: dict[int, tuple[float, float]] = {}
        self._last_notice: dict[int, float] = {}

    def _allow(self, user_id: int) -> tuple[bool, int]:
        now = time.monotonic()
        tokens, last = self.buckets.get(user_id, (self.burst, now))
        tokens = min(self.burst, tokens + (now - last) * self.rate)
        if tokens >= 1.0:
            self.buckets[user_id] = (tokens - 1.0, now)
            return True, 0
        self.buckets[user_id] = (tokens, now)
        retry = max(1, int((1.0 - tokens) / self.rate + 0.99))
        return False, retry

    async def __call__(self, update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
        METRICS.tick("updates")
        user = update.effective_user
        chat = update.effective_chat
        if user is None or user.is_bot or chat is None or chat.type != "private":
            return
        settings = context.bot_data.get("settings")
        if settings and user.id == settings.owner_id:
            return
        allowed, retry = self._allow(user.id)
        if allowed:
            return
        METRICS.tick("throttled")
        now = time.monotonic()
        if now - self._last_notice.get(user.id, 0) > 10:
            self._last_notice[user.id] = now
            try:
                await context.bot.send_message(chat_id=chat.id, text=_THROTTLE_TEXT)
            except TelegramError:
                pass
        raise ApplicationHandlerStop


class JsonFormatter(logging.Formatter):
    """One JSON object per line so log shippers can parse without regexes."""

    def format(self, record: logging.LogRecord) -> str:
        payload = {
            "ts": datetime.now(timezone.utc).isoformat(timespec="milliseconds"),
            "level": record.levelname,
            "logger": record.name,
            "msg": record.getMessage(),
        }
        if record.exc_info:
            payload["exc"] = self.formatException(record.exc_info)[-2000:]
        return json.dumps(payload, ensure_ascii=False)


def setup_logging(level: str = "INFO") -> None:
    """Structured logs to stdout, plus a rotating file when OPS_LOG_DIR is set."""
    root = logging.getLogger()
    level_value = getattr(logging, str(level).upper(), logging.INFO)
    root.setLevel(level_value)
    handler = logging.StreamHandler()
    if os.getenv("OPS_STRUCTURED_LOGS", "1").strip().lower() not in ("0", "false", "no"):
        handler.setFormatter(JsonFormatter())
    else:
        handler.setFormatter(
            logging.Formatter("%(asctime)s | %(levelname)s | %(name)s | %(message)s")
        )
    root.handlers[:] = [handler]
    log_dir = os.getenv("OPS_LOG_DIR", "").strip()
    if log_dir:
        try:
            Path(log_dir).mkdir(parents=True, exist_ok=True)
            from logging.handlers import RotatingFileHandler

            file_handler = RotatingFileHandler(
                Path(log_dir) / "bot.log", maxBytes=5_000_000, backupCount=5, encoding="utf-8"
            )
            file_handler.setFormatter(handler.formatter)
            root.addHandler(file_handler)
        except OSError:
            log.warning("Could not create log directory %s", log_dir)


# ------------------------------------------------------------------ backups
def _backup_blocking(db_path: str, out_path: str) -> None:
    tmp = out_path + ".tmp"
    src = sqlite3.connect(db_path)
    dst = sqlite3.connect(tmp)
    try:
        with dst:
            src.backup(dst)
    finally:
        dst.close()
        src.close()
    with open(tmp, "rb") as f_in, gzip.open(out_path, "wb") as f_out:
        shutil.copyfileobj(f_in, f_out)
    os.remove(tmp)


async def backup_now(db_path: str, backup_dir: str | None = None) -> Path:
    backup_dir = backup_dir or os.getenv("BACKUP_DIR", "backups")
    Path(backup_dir).mkdir(parents=True, exist_ok=True)
    stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
    out_path = str(Path(backup_dir) / f"bot-{stamp}.db.gz")
    await asyncio.to_thread(_backup_blocking, db_path, out_path)
    METRICS.tick("backups")
    return Path(out_path)


def _prune_backups(backup_dir: str, keep: int) -> int:
    files = sorted(Path(backup_dir).glob("bot-*.db.gz"))
    removed = 0
    for old in files[:-keep] if keep > 0 else files:
        try:
            old.unlink()
            removed += 1
        except OSError:
            pass
    return removed


def _backup_settings() -> tuple[str, int]:
    hour = os.getenv("BACKUP_HOUR", "3").strip()
    try:
        hour = max(0, min(23, int(hour)))
    except ValueError:
        hour = 3
    try:
        keep = max(1, int(os.getenv("BACKUP_KEEP", "7").strip() or 7))
    except ValueError:
        keep = 7
    return f"{hour:02d}:00", keep


async def backup_loop(app: Application) -> None:
    """Daily compressed backup at BACKUP_HOUR UTC (default 03:00), keeps BACKUP_KEEP."""
    db_path = str(app.bot_data["settings"].db_path)
    while True:
        target, keep = _backup_settings()
        now = datetime.now(timezone.utc)
        run_at = now.replace(
            hour=int(target[:2]), minute=int(target[3:5]), second=0, microsecond=0
        )
        if run_at <= now:
            run_at += timedelta(days=1)
        await asyncio.sleep(max(5.0, (run_at - now).total_seconds()))
        try:
            path = await backup_now(db_path)
            removed = _prune_backups(str(path.parent), keep)
            size_kb = path.stat().st_size // 1024
            log.info("Daily backup ready: %s (%s KB, pruned %s)", path.name, size_kb, removed)
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001
            log.exception("Daily backup failed")


async def metrics_flush_loop(app: Application) -> None:
    while True:
        await asyncio.sleep(60)
        try:
            await METRICS.flush(app.bot_data.get("extdb"))
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001
            log.debug("metrics flush failed", exc_info=True)


# ------------------------------------------------------------------ web routes
async def ops_health(request: web.Request) -> web.Response:
    telegram_app = request.app["telegram_app"]
    db_ok = "ok"
    try:
        db = telegram_app.bot_data.get("db")
        if db is None:
            db_ok = "starting"
        else:
            await db._all("SELECT 1")
    except Exception:  # noqa: BLE001
        db_ok = "error"
    body = {
        "ok": db_ok == "ok",
        "service": "pro-pro-bot",
        "db": db_ok,
        "uptime_s": METRICS.uptime_seconds(),
    }
    return web.json_response(body, status=200 if body["ok"] else 503,
                             headers={"Cache-Control": "no-store"})


async def ops_metrics(request: web.Request) -> web.Response:
    token = os.getenv("OPS_METRICS_TOKEN", "").strip()
    if token:
        supplied = request.headers.get("X-Ops-Token", "") or request.query.get("token", "")
        if supplied != token:
            return web.Response(status=401, text="unauthorized\n")
    return web.Response(text=METRICS.render(), content_type="text/plain")


def register_ops_routes(web_app: web.Application) -> None:
    """Add the ops endpoints to a Mini App web application (before it freezes)."""
    web_app.router.add_get("/ops/health", ops_health)
    web_app.router.add_get("/ops/metrics", ops_metrics)


def _injecting_runner_class(base_cls):
    """AppRunner subclass that adds the ops routes just before the server starts.

    aiohttp freezes the router inside AppRunner.setup(), so routes must be
    registered before that call - not after. The subclass hook gives us that
    window without touching bot/miniapp.py: start_web_server still builds the
    same application, only the runner class is swapped for its duration.
    """

    class _OpsRoutesRunner(base_cls):
        async def setup(self):
            try:
                register_ops_routes(self.app)
                from . import otp_api

                otp_api.register(self.app)
                log.info("Ops routes registered: /ops/health /ops/metrics /webhooks/augestel")
            except Exception:  # noqa: BLE001
                log.exception("Could not register ops routes on the Mini App server")
            return await super().setup()

    return _OpsRoutesRunner


async def _start_web_server_extension(original_start, telegram_app):
    from aiohttp import web as _web

    original_cls = _web.AppRunner
    _web.AppRunner = _injecting_runner_class(original_cls)
    try:
        return await original_start(telegram_app)
    finally:
        _web.AppRunner = original_cls


# ------------------------------------------------------------------ admin panel
async def _ops_admin_callback(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    q = update.callback_query
    uid = q.from_user.id
    settings = context.bot_data.get("settings")
    db = context.bot_data.get("db")
    if not settings or not db or uid != settings.owner_id:
        await q.answer("Owner only. / فقط مالک.", show_alert=True)
        raise ApplicationHandlerStop
    await q.answer()
    action = (q.data or "").split(":", 1)[1].partition(":")[0]

    if action == "home":
        target, keep = _backup_settings()
        counts: dict[str, int] = {}
        try:
            extdb = context.bot_data.get("extdb")
            if extdb:
                counts = await extdb.stars_totals()
        except Exception:  # noqa: BLE001
            pass
        text = (
            "🧰 <b>Ops &amp; backups</b>\n\n"
            f"⏱ Uptime: <b>{METRICS.uptime_seconds() // 60} min</b>\n"
            f"🗂 Daily backup at <b>{target} UTC</b>, keeping <b>{keep}</b> files\n"
            f"📈 Updates: <b>{METRICS.counters.get('updates', 0)}</b> · "
            f"Throttled: <b>{METRICS.counters.get('throttled', 0)}</b>\n"
            f"🔐 OTP delivered: <b>{METRICS.counters.get('otp_delivered', 0)}</b> · "
            f"⭐ Stars payments: <b>{counts.get('payments', 0)}</b>\n\n"
            "Backups use SQLite's online backup API and are gzip-compressed."
        )
        keyboard = InlineKeyboardMarkup(
            [
                [InlineKeyboardButton("💾 Backup now", callback_data="adm:ops:backup")],
                [InlineKeyboardButton("ℹ️ How to restore", callback_data="adm:ops:info")],
            ]
        )
        try:
            await q.edit_message_text(text, reply_markup=keyboard)
        except TelegramError as exc:
            if "not modified" not in str(exc).lower():
                log.debug("ops panel edit failed: %s", exc)

    elif action == "backup":
        path = await backup_now(str(settings.db_path))
        size_kb = path.stat().st_size // 1024
        await q.message.reply_text(f"✅ Backup ready: <code>{path.name}</code> ({size_kb} KB)")
        try:
            with open(path, "rb") as handle:
                await context.bot.send_document(chat_id=uid, document=handle, filename=path.name)
        except TelegramError:
            pass
        try:
            await q.edit_message_reply_markup(
                reply_markup=InlineKeyboardMarkup(
                    [[InlineKeyboardButton("🧰 Ops panel", callback_data="adm:ops:home")]]
                )
            )
        except TelegramError as exc:
            if "not modified" not in str(exc).lower():
                log.debug("ops panel edit failed: %s", exc)

    elif action == "info":
        await q.message.reply_text(_BACKUP_NOTE)
        try:
            await q.edit_message_reply_markup(
                reply_markup=InlineKeyboardMarkup(
                    [[InlineKeyboardButton("🧰 Ops panel", callback_data="adm:ops:home")]]
                )
            )
        except TelegramError as exc:
            if "not modified" not in str(exc).lower():
                log.debug("ops panel edit failed: %s", exc)

    raise ApplicationHandlerStop


# ------------------------------------------------------------------ wiring
def _start_tasks(app: Application) -> None:
    tasks: list[asyncio.Task] = list(app.bot_data.get("ops_tasks", []))
    tasks.append(asyncio.create_task(backup_loop(app), name="ops-backup"))
    tasks.append(asyncio.create_task(metrics_flush_loop(app), name="ops-metrics"))
    poll_seconds = os.getenv("OTP_POLL_SECONDS", "30").strip()
    try:
        poll_seconds = max(0, int(poll_seconds))
    except ValueError:
        poll_seconds = 30
    if poll_seconds > 0:
        from . import otp_api

        tasks.append(asyncio.create_task(otp_api.poll_loop(app, poll_seconds), name="otp-poll"))
    app.bot_data["ops_tasks"] = tasks
    log.info("Operations background tasks started (%s)", [t.get_name() for t in tasks])


async def _post_init_extension(app: Application) -> None:
    setup_logging(app.bot_data["settings"].log_level)
    _start_tasks(app)


async def _post_shutdown_extension(app: Application) -> None:
    for task in app.bot_data.get("ops_tasks", []):
        task.cancel()
    for task in app.bot_data.get("ops_tasks", []):
        try:
            await task
        except (asyncio.CancelledError, Exception):  # noqa: BLE001
            pass


def install_on(app: Application) -> None:
    app.add_handler(TypeHandler(Update, RateLimiter(
        float(os.getenv("RATE_LIMIT_RATE", "0.5") or 0.5),
        int(os.getenv("RATE_LIMIT_BURST", "12") or 12),
    )), group=-3)
    app.add_handler(CallbackQueryHandler(_ops_admin_callback, pattern=r"^adm:ops:"), group=-2)


def install() -> None:
    """Wrap the (already premium-wrapped) application hooks. Idempotent."""
    from . import app as app_module

    if getattr(app_module, "_ops_installed", False):
        return
    original_start = app_module.start_web_server

    async def start_web_server(telegram_app):
        return await _start_web_server_extension(original_start, telegram_app)

    app_module.start_web_server = start_web_server
    original_build = app_module.build_application

    def build_application(settings):
        application = original_build(settings)
        install_on(application)
        return application

    app_module.build_application = build_application
    original_post_init = app_module._post_init

    async def post_init(app):
        await original_post_init(app)
        try:
            await _post_init_extension(app)
        except Exception:  # noqa: BLE001
            log.exception("Ops post-init extension failed")

    app_module._post_init = post_init
    original_shutdown = app_module._post_shutdown

    async def post_shutdown(app):
        try:
            await _post_shutdown_extension(app)
        finally:
            await original_shutdown(app)

    app_module._post_shutdown = post_shutdown
    app_module._ops_installed = True
