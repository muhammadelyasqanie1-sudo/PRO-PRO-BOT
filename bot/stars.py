"""Telegram Stars top-up for Buy Coin (currency XTR, no provider token needed).

/buy shows the configured packages (STARS_PACKS, default 25/50/100/500 Stars).
Choosing one sends an XTR invoice; on SuccessfulPayment the coins are credited
atomically through points_ledger with reason ``stars_topup:<stars>`` at the
configured rate STARS_RATE (default 100 coins per Star).

Env vars:
    STARS_RATE   Buy Coin credited per 1 Star (default 100)
    STARS_PACKS  comma-separated package sizes in Stars (default 25,50,100,500)
"""
from __future__ import annotations

import logging
import os
import re

from telegram import InlineKeyboardButton, InlineKeyboardMarkup, LabeledPrice, Update
from telegram.ext import CommandHandler, ContextTypes, MessageHandler, PreCheckoutQueryHandler, filters

from .i18n import t, t_all
from .utils import get_db

log = logging.getLogger(__name__)

PAYLOAD_RE = re.compile(r"^stars:(\d{1,5})$")


def rate() -> int:
    """Buy Coin credited per 1 Star."""
    try:
        return max(1, min(1_000_000, int(os.getenv("STARS_RATE", "100").strip() or 100)))
    except ValueError:
        return 100


def packs() -> list[int]:
    raw = os.getenv("STARS_PACKS", "25,50,100,500").strip()
    found: list[int] = []
    for part in raw.split(","):
        part = part.strip()
        if part.isdigit() and 1 <= int(part) <= 10000 and int(part) not in found:
            found.append(int(part))
    return sorted(found) or [25, 50, 100, 500]


async def _lang_of(context: ContextTypes.DEFAULT_TYPE, user_id: int) -> tuple[str | None, int]:
    row = await get_db(context).get_user(user_id)
    if not row:
        return None, 0
    return row.get("lang"), int(row.get("points", 0))


async def buy_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    lang, balance = await _lang_of(context, user.id)
    intro = t(lang, "stars_prompt", balance=balance) if lang else t_all("stars_prompt", balance=balance)
    title = t(lang, "stars_title") if lang else t_all("stars_title")

    coins_rate = rate()
    rows: list[list[InlineKeyboardButton]] = []
    row: list[InlineKeyboardButton] = []
    for stars in packs()[:8]:
        row.append(InlineKeyboardButton(f"{stars}★ → {stars * coins_rate} 🪙", callback_data=f"stars:{stars}"))
        if len(row) == 2:
            rows.append(row)
            row = []
    if row:
        rows.append(row)
    await update.effective_message.reply_text(
        f"{title}\n\n{intro}",
        reply_markup=InlineKeyboardMarkup(rows),
    )


async def on_pack_selected(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    query = update.callback_query
    if query is None:
        return
    match = PAYLOAD_RE.match(query.data or "")
    if not match:
        await query.answer()
        return
    stars = max(1, min(10000, int(match.group(1))))
    coins = stars * rate()
    await query.answer()
    try:
        await context.bot.send_invoice(
            chat_id=query.message.chat_id,
            title="Buy Coin top-up",
            description=f"{coins} Buy Coin",
            payload=f"stars:{stars}",
            provider_token="",  # empty provider token = Telegram Stars payment
            currency="XTR",
            prices=[LabeledPrice(label=f"{coins} Buy Coin", amount=stars)],
        )
    except Exception as exc:
        log.warning("could not send Stars invoice to %s: %s", query.from_user.id, type(exc).__name__)
        await context.bot.send_message(query.message.chat_id, t(None, "stars_failed"))


async def pre_checkout(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    query = update.pre_checkout_query
    match = PAYLOAD_RE.match(query.invoice_payload or "")
    ok = bool(match) and query.currency == "XTR" and query.total_amount == int(match.group(1))
    await query.answer(ok=ok, error_message=None if ok else t(None, "stars_failed"))


async def on_paid(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    payment = update.effective_message.successful_payment
    user_id = update.effective_user.id
    match = PAYLOAD_RE.match(payment.invoice_payload or "")
    stars = int(match.group(1)) if match else max(1, payment.total_amount)
    coins = stars * rate()

    db = get_db(context)
    credited = await db.adjust_points(user_id, coins, f"stars_topup:{stars}", user_id)
    row = await db.get_user(user_id)
    lang = row.get("lang") if row else None
    balance = int(row.get("points", 0)) if row else 0
    text = (
        t(lang, "stars_paid", coins=coins, stars=stars, balance=balance)
        if lang
        else t_all("stars_paid", coins=coins, stars=stars, balance=balance)
    )
    try:
        await context.bot.send_message(user_id, text)
    except Exception:
        pass
    log.info("Stars payment", extra={"user_id": user_id, "status": f"{stars} stars -> {coins} coins ok={credited}"})

    analytics = context.bot_data.get("analytics")
    if analytics is not None:
        try:
            await analytics.log(user_id, "stars_topup", str(stars))
        except Exception:
            pass


def register(app) -> None:
    private = filters.ChatType.PRIVATE
    app.add_handler(CommandHandler("buy", buy_cmd, filters=private))
    app.add_handler(CommandHandler("stars", buy_cmd, filters=private))
    app.add_handler(MessageHandler(private & filters.SUCCESSFUL_PAYMENT, on_paid))
    app.add_handler(PreCheckoutQueryHandler(pre_checkout))
