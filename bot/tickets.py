"""Support ticket system: storage + user/admin commands.

Commands (private chat):
    /ticket <text>    create a ticket and alert the admins
    /mytickets        list the caller's tickets
    /reply <id> <text>  append a message; admins answer, users add details
    /closeticket <id> close a ticket (creator or admin)

Storage lives in the ``tickets`` / ``ticket_messages`` tables and works on both
engines: the DDL is dialect-aware (SQLite AUTOINCREMENT vs PostgreSQL
BIGSERIAL) and every query uses ``?`` placeholders that the PostgreSQL adapter
converts to ``$n`` (see bot/db_postgres.py).
"""
from __future__ import annotations

import html
import logging
from datetime import datetime, timezone

from telegram import Update
from telegram.ext import CommandHandler, ContextTypes, filters

from .i18n import t, t_all
from .utils import get_db, get_settings, is_admin

log = logging.getLogger(__name__)

STATUS_EMOJI = {"open": "🟡", "answered": "🔵", "closed": "✅"}

_DDL = {
    "sqlite": """
CREATE TABLE IF NOT EXISTS tickets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    subject TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tickets_user ON tickets(user_id, status);
CREATE TABLE IF NOT EXISTS ticket_messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ticket_id INTEGER NOT NULL,
    sender_id INTEGER NOT NULL,
    is_admin INTEGER NOT NULL DEFAULT 0,
    body TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ticket_messages_ticket ON ticket_messages(ticket_id);
""",
    "postgres": """
CREATE TABLE IF NOT EXISTS tickets (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    subject TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'open',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tickets_user ON tickets(user_id, status);
CREATE TABLE IF NOT EXISTS ticket_messages (
    id BIGSERIAL PRIMARY KEY,
    ticket_id BIGINT NOT NULL,
    sender_id BIGINT NOT NULL,
    is_admin INTEGER NOT NULL DEFAULT 0,
    body TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ticket_messages_ticket ON ticket_messages(ticket_id);
""",
}


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


class TicketStore:
    """CRUD helper shared by the bot handlers and the admin panel."""

    def __init__(self, db):
        self.db = db

    async def init(self) -> None:
        engine = getattr(self.db, "dialect", "sqlite")
        for statement in _DDL["postgres" if engine == "postgres" else "sqlite"].split(";"):
            statement = statement.strip()
            if statement:
                await self.db._exec(statement)

    async def create(self, user_id: int, subject: str) -> int:
        now = _now()
        await self.db._exec(
            "INSERT INTO tickets(user_id,subject,status,created_at,updated_at) VALUES(?,?,'open',?,?)",
            (user_id, subject[:500], now, now),
        )
        row = await self.db._one(
            "SELECT id FROM tickets WHERE user_id=? ORDER BY id DESC LIMIT 1", (user_id,)
        )
        return int(row["id"]) if row else 0

    async def get(self, ticket_id: int):
        return await self.db._one("SELECT * FROM tickets WHERE id=?", (ticket_id,))

    async def add_message(self, ticket_id: int, sender_id: int, is_admin: bool, body: str) -> None:
        now = _now()
        await self.db._exec(
            "INSERT INTO ticket_messages(ticket_id,sender_id,is_admin,body,created_at) VALUES(?,?,?,?,?)",
            (ticket_id, sender_id, 1 if is_admin else 0, body[:2500], now),
        )
        await self.db._exec(
            "UPDATE tickets SET status=?, updated_at=? WHERE id=?",
            ("answered" if is_admin else "open", now, ticket_id),
        )

    async def list_user(self, user_id: int, limit: int = 10):
        return await self.db._all(
            "SELECT * FROM tickets WHERE user_id=? ORDER BY id DESC LIMIT ?",
            (user_id, max(1, min(limit, 50))),
        )

    async def list_open(self, limit: int = 20):
        return await self.db._all(
            "SELECT * FROM tickets WHERE status!='closed' ORDER BY id DESC LIMIT ?",
            (max(1, min(limit, 50)),),
        )

    async def close(self, ticket_id: int) -> bool:
        return await self.db._exec(
            "UPDATE tickets SET status='closed', updated_at=? WHERE id=?", (_now(), ticket_id)
        ) == 1

    async def count_open(self) -> int:
        row = await self.db._one("SELECT COUNT(*) AS n FROM tickets WHERE status!='closed'")
        return int(row["n"]) if row else 0


def _fmt_ticket(row) -> str:
    subject = html.escape((row.get("subject") or "")[:60])
    return f"{STATUS_EMOJI.get(row.get('status'), '⚪️')} #{row['id']} · {row.get('status')} · {subject}"


def _fmt_date(value: str) -> str:
    return (value or "")[:16].replace("T", " ")


async def _admin_ids(context: ContextTypes.DEFAULT_TYPE) -> list[int]:
    settings = get_settings(context)
    db = get_db(context)
    ids = {settings.owner_id}
    try:
        ids.update(await db.list_admins())
    except Exception:
        pass
    return sorted(ids)


async def _notify(context: ContextTypes.DEFAULT_TYPE, targets: list[int], text: str) -> None:
    for uid in targets:
        try:
            await context.bot.send_message(uid, text)
        except Exception:
            pass


async def _lang_of(context: ContextTypes.DEFAULT_TYPE, user_id: int):
    row = await get_db(context).get_user(user_id)
    return row.get("lang") if row else None


async def ticket_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    db = get_db(context)
    lang = await _lang_of(context, user.id)
    parts = (update.effective_message.text or "").split(maxsplit=1)
    subject = parts[1].strip() if len(parts) > 1 else ""
    if not subject:
        await update.effective_message.reply_text(t(lang, "ticket_usage") if lang else t_all("ticket_usage"))
        return
    store: TicketStore = context.bot_data["tickets"]
    ticket_id = await store.create(user.id, subject)
    await update.effective_message.reply_text(t(lang, "ticket_created", id=ticket_id) if lang else t_all("ticket_created", id=ticket_id))
    log.info("ticket created", extra={"user_id": user.id, "event": f"ticket:{ticket_id}"})

    admins = [uid for uid in await _admin_ids(context) if uid != user.id]
    name = html.escape(user.first_name or "-")
    body = html.escape(subject[:800])
    await _notify(
        context,
        admins,
        t("en", "ticket_admin_notify", id=ticket_id, name=name, status="open", body=body),
    )
    analytics = context.bot_data.get("analytics")
    if analytics is not None:
        try:
            await analytics.log(user.id, "ticket_created", str(ticket_id))
        except Exception:
            pass


async def mytickets_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    lang = await _lang_of(context, user.id)
    store: TicketStore = context.bot_data["tickets"]
    rows = await store.list_user(user.id)
    if not rows:
        await update.effective_message.reply_text(t(lang, "ticket_empty") if lang else t_all("ticket_empty"))
        return
    listing = "\n".join(_fmt_ticket(r) for r in rows)
    await update.effective_message.reply_text(
        t(lang, "ticket_list", list=listing) if lang else t_all("ticket_list", list=listing)
    )


def _parse_id_and_text(args: list[str]) -> tuple[int | None, str]:
    if not args:
        return None, ""
    if args[0].isdigit():
        return int(args[0]), " ".join(args[1:]).strip()
    return None, " ".join(args).strip()


async def reply_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    db = get_db(context)
    lang = await _lang_of(context, user.id)
    ticket_id, body = _parse_id_and_text(context.args or [])
    if ticket_id is None or not body:
        await update.effective_message.reply_text(t(lang, "ticket_usage") if lang else t_all("ticket_usage"))
        return
    store: TicketStore = context.bot_data["tickets"]
    ticket = await store.get(ticket_id)
    if not ticket:
        await update.effective_message.reply_text(t(lang, "ticket_not_found", id=ticket_id) if lang else t_all("ticket_not_found", id=ticket_id))
        return
    admin = await is_admin(context, user.id)
    await store.add_message(ticket_id, user.id, admin, body)
    await update.effective_message.reply_text(t(lang, "ticket_replied", id=ticket_id) if lang else t_all("ticket_replied", id=ticket_id))

    owner_row = await db.get_user(ticket["user_id"])
    owner_lang = owner_row.get("lang") if owner_row else None
    safe_body = html.escape(body[:800])
    if admin and int(ticket["user_id"]) != user.id:
        try:
            await context.bot.send_message(
                ticket["user_id"],
                t(owner_lang, "ticket_user_notify", id=ticket_id, body=safe_body),
            )
        except Exception:
            pass
    elif not admin:
        admins = [uid for uid in await _admin_ids(context) if uid != user.id]
        name = html.escape(user.first_name or "-")
        await _notify(
            context,
            admins,
            t("en", "ticket_admin_notify", id=ticket_id, name=name, status=ticket["status"], body=safe_body),
        )


async def close_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    lang = await _lang_of(context, user.id)
    ticket_id, _ = _parse_id_and_text(context.args or [])
    if ticket_id is None:
        await update.effective_message.reply_text(t(lang, "ticket_usage") if lang else t_all("ticket_usage"))
        return
    store: TicketStore = context.bot_data["tickets"]
    ticket = await store.get(ticket_id)
    if not ticket:
        await update.effective_message.reply_text(t(lang, "ticket_not_found", id=ticket_id) if lang else t_all("ticket_not_found", id=ticket_id))
        return
    if int(ticket["user_id"]) != user.id and not await is_admin(context, user.id):
        await update.effective_message.reply_text(t(lang, "ticket_not_found", id=ticket_id) if lang else t_all("ticket_not_found", id=ticket_id))
        return
    await store.close(ticket_id)
    await update.effective_message.reply_text(t(lang, "ticket_closed", id=ticket_id) if lang else t_all("ticket_closed", id=ticket_id))


def register(app) -> None:
    private = filters.ChatType.PRIVATE
    app.add_handler(CommandHandler("ticket", ticket_cmd, filters=private))
    app.add_handler(CommandHandler("mytickets", mytickets_cmd, filters=private))
    app.add_handler(CommandHandler("reply", reply_cmd, filters=private))
    app.add_handler(CommandHandler("closeticket", close_cmd, filters=private))
