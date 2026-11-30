from __future__ import annotations

import asyncio
import logging

from telegram import BotCommand, InlineKeyboardButton, InlineKeyboardMarkup, Update, WebAppInfo
from telegram.constants import ParseMode
from telegram.ext import (
    Application,
    ApplicationBuilder,
    CallbackQueryHandler,
    CommandHandler,
    ContextTypes,
    Defaults,
    MessageHandler,
    TypeHandler,
    filters,
)

from .analytics import AnalyticsStore
from .backup import BackupService
from .config import Settings, load_settings
from .db_factory import open_database
from .guards import guard
from .handlers import admin, router, user
from .logging_setup import setup_logging
from .miniapp import start_web_server
from .ratelimit import rate_limit_guard
from .tickets import TicketStore
from . import analytics as analytics_handlers
from . import stars as stars_handlers
from . import tickets as tickets_handlers
from . import animated_emoji

log = logging.getLogger("bot")


async def _post_init(app: Application) -> None:
    settings: Settings = app.bot_data["settings"]
    # PostgreSQL when DATABASE_URL is set, otherwise the classic SQLite file.
    db = await open_database(settings)
    app.bot_data["db"] = db
    import json
    from .keyboards import set_button_customizations
    from .i18n import apply_button_customizations
    try:
        button_customizations = json.loads(await db.get_setting("button_customizations", "{}"))
    except (TypeError, ValueError):
        button_customizations = {}
    set_button_customizations(button_customizations)
    apply_button_customizations(button_customizations)
    await db.ensure_owner_points(settings.owner_id, 100000)

    analytics = AnalyticsStore(db)
    await analytics.init()
    app.bot_data["analytics"] = analytics
    tickets = TicketStore(db)
    await tickets.init()
    app.bot_data["tickets"] = tickets

    backup = BackupService(db)
    await backup.start()
    app.bot_data["backup"] = backup

    await app.bot.set_my_commands(
        [
            BotCommand("start", "Start / menu"),
            BotCommand("app", "Open Mini App"),
            BotCommand("buy", "Buy Coin (Telegram Stars)"),
            BotCommand("ticket", "Support ticket"),
            BotCommand("help", "Help"),
            BotCommand("cancel", "Cancel current action"),
        ]
    )
    me = await app.bot.get_me()
    engine = "PostgreSQL" if getattr(db, "dialect", "sqlite") == "postgres" else "SQLite"
    log.info("Started as @%s (db engine: %s)", me.username, engine)
    # The Mini App and Telegram bot share the same database and process.
    app.bot_data["miniapp_runner"] = await start_web_server(app)


async def _post_shutdown(app: Application) -> None:
    backup: BackupService | None = app.bot_data.get("backup")
    if backup:
        await backup.stop()
    runner = app.bot_data.get("miniapp_runner")
    if runner:
        await runner.cleanup()
    db = app.bot_data.get("db")
    if db:
        await db.close()


async def _on_error(update: object, context: ContextTypes.DEFAULT_TYPE) -> None:
    log.error("Unhandled error while processing an update", exc_info=context.error)


async def open_mini_app(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    """Offer the admin console only to the owner and configured admins."""
    import os
    from .utils import is_admin

    if not await is_admin(context, update.effective_user.id):
        await update.effective_message.reply_text("This Mini App is available only to the bot owner and administrators.")
        return

    url = os.getenv("MINI_APP_URL", "").strip()
    if not url:
        domain = os.getenv("RAILWAY_PUBLIC_DOMAIN", "").strip()
        if domain:
            url = domain if domain.startswith("https://") else f"https://{domain}"
    if not url.startswith("https://"):
        await update.effective_message.reply_text(
            "Mini App is not configured yet. Set MINI_APP_URL to this Railway service's public HTTPS URL."
        )
        return
    keyboard = InlineKeyboardMarkup([[
        InlineKeyboardButton("🚀 Open NUM BOT Mini App / باز کردن مینی‌اپ", web_app=WebAppInfo(url=url.rstrip("/") + "/"))
    ]])
    await update.effective_message.reply_text(
        "Open your premium number workspace / فضای مدیریت شماره‌های خود را باز کنید:",
        reply_markup=keyboard,
    )


def build_application(settings: Settings) -> Application:
    app = (
        ApplicationBuilder()
        .token(settings.bot_token)
        .defaults(Defaults(parse_mode=ParseMode.HTML))
        .post_init(_post_init)
        .post_shutdown(_post_shutdown)
        .build()
    )
    app.bot_data["settings"] = settings

    private = filters.ChatType.PRIVATE
    # Flood protection runs before everything (group -2), then the
    # registration / ban / maintenance guard (group -1).
    app.add_handler(TypeHandler(Update, rate_limit_guard), group=-2)
    app.add_handler(TypeHandler(Update, guard), group=-1)  # runs first for every update

    app.add_handler(CommandHandler("start", user.start, filters=private))
    app.add_handler(CommandHandler("help", user.help_cmd, filters=private))
    app.add_handler(CommandHandler("cancel", user.cancel, filters=private))
    app.add_handler(CommandHandler("admin", admin.open_panel, filters=private))
    app.add_handler(CommandHandler("app", open_mini_app, filters=private))

    # Feature modules register their own commands/handlers; they must be added
    # before the generic router so e.g. successful Stars payments never reach it.
    stars_handlers.register(app)
    tickets_handlers.register(app)
    analytics_handlers.register(app)
    animated_emoji.register(app)

    app.add_handler(CallbackQueryHandler(user.on_verify, pattern=r"^verify_join$"))
    app.add_handler(CallbackQueryHandler(user.on_set_language, pattern=r"^(setlang|lang):"))
    app.add_handler(CallbackQueryHandler(admin.on_callback, pattern=r"^adm:"))
    app.add_handler(CallbackQueryHandler(user.on_number_request, pattern=r"^number:"))
    app.add_handler(CallbackQueryHandler(user.on_close, pattern=r"^ui:close$"))

    app.add_handler(
        MessageHandler(private & filters.UpdateType.MESSAGE & ~filters.COMMAND, router.on_message)
    )
    app.add_error_handler(_on_error)
    return app


def main() -> None:
    settings = load_settings()
    setup_logging(settings.log_level)  # LOG_FORMAT=json switches to structured logs
    # Python 3.14 no longer guarantees a current event loop in the main thread.
    # python-telegram-bot's run_polling() expects one to exist before it starts.
    try:
        asyncio.get_event_loop()
    except RuntimeError:
        asyncio.set_event_loop(asyncio.new_event_loop())
    build_application(settings).run_polling()
