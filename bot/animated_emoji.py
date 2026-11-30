"""Animated emoji for every deployment — the full fallback chain (Task 4).

Bot API reality (documented Telegram limits):
* ``custom_emoji`` message entities and ``icon_custom_emoji_id`` keyboard icons
  are only accepted from bots that own a collectible username purchased on
  Fragment. Every other bot receives ``BAD_REQUEST``. "Telegram Premium" is a
  *user* feature — bots cannot be Premium at all.
* Non-Premium users cannot type custom emoji in any chat, so the only reliable
  delivery paths are (a) rendering inside the Mini App (EmojiFX CSS / Lottie in
  webapp/index.html) and (b) the bot sending an animated sticker / GIF itself.

This module implements the bot-delivered chain for a single emoji:

    1. ``<tg-emoji>``   — attempted only when bot/emoji.py has a mapped custom
                          emoji id (works exclusively for Fragment-username
                          bots; failure falls through automatically);
    2. mapped sticker   — ``send_sticker`` with the file_id/URL from
                          ``EMOJI_ANIMATION_PACKS``;
    3. mapped GIF       — ``send_animation`` from the same mapping;
    4. static emoji     — plain unicode text, always works.

``EMOJI_ANIMATION_PACKS`` is a JSON env var, e.g.::

    EMOJI_ANIMATION_PACKS={"🔥": {"sticker": "<file_id>", "gif": "https://..."},
                           "🚀": "CAACAgIAAx..."}   # simple form = sticker file_id

/emojifx <emoji> (admin) demonstrates the chain live in the current chat and
reports which step fired; /emojipack lists the configured mapping.
"""
from __future__ import annotations

import json
import logging
import os

from telegram import Update
from telegram.error import BadRequest, TelegramError
from telegram.ext import CommandHandler, ContextTypes, filters

from .emoji import REGISTRY, norm
from .utils import is_admin

log = logging.getLogger(__name__)


def packs() -> dict:
    raw = os.getenv("EMOJI_ANIMATION_PACKS", "").strip()
    if not raw:
        return {}
    try:
        data = json.loads(raw)
        return data if isinstance(data, dict) else {}
    except (ValueError, TypeError):
        log.warning("EMOJI_ANIMATION_PACKS is not valid JSON; animated fallback disabled")
        return {}


def entry_for(emoji: str) -> tuple[str | None, str | None, str | None]:
    """Return (sticker, gif, tg_emoji_id) configured for one unicode emoji."""
    data = packs()
    key = norm(emoji)
    entry = data.get(key) or data.get(emoji)
    if entry is None:
        # second chance without variation selector / skin tone noise
        stripped = key.replace("\ufe0f", "").replace("\U0001f3fb", "").replace("\U0001f3fc", "").replace("\U0001f3fd", "").replace("\U0001f3fe", "").replace("\U0001f3ff", "")
        entry = data.get(stripped)
    if entry is None:
        return None, None, None
    if isinstance(entry, str):
        return entry, None, None
    if isinstance(entry, dict):
        return entry.get("sticker"), entry.get("gif") or entry.get("animation"), entry.get("tg_emoji_id")
    return None, None, None


async def send_animated_emoji(bot, chat_id: int, emoji: str, reply_to_message_id: int | None = None) -> str:
    """Best-effort animated emoji delivery; returns which fallback fired."""
    sticker, gif, tg_id = entry_for(emoji)

    # 1) real custom emoji — only Fragment-username bots can do this
    cid = tg_id or REGISTRY.map.get(norm(emoji))
    if cid and REGISTRY.active():
        try:
            await bot.send_message(chat_id, f'<tg-emoji emoji-id="{cid}">{emoji}</tg-emoji>')
            return "tg-emoji"
        except BadRequest:
            pass  # expected for bots without a Fragment username; keep falling back

    # 2) animated sticker
    if sticker:
        try:
            await bot.send_sticker(chat_id, sticker=sticker, reply_to_message_id=reply_to_message_id)
            return "sticker"
        except (BadRequest, TelegramError) as exc:
            log.warning("sticker fallback failed for %s: %s", emoji, exc)

    # 3) GIF / video animation
    if gif:
        try:
            await bot.send_animation(chat_id, animation=gif, reply_to_message_id=reply_to_message_id)
            return "gif"
        except (BadRequest, TelegramError) as exc:
            log.warning("gif fallback failed for %s: %s", emoji, exc)

    # 4) static emoji — the guaranteed path
    await bot.send_message(chat_id, emoji)
    return "static"


async def emojifx_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    """Admin demo: fire the fallback chain for one emoji in the current chat."""
    if not await is_admin(context, update.effective_user.id):
        return
    parts = (update.effective_message.text or "").split(maxsplit=1)
    emoji = parts[1].strip() if len(parts) > 1 else ""
    if not emoji:
        configured = ", ".join(sorted(packs().keys())) or "(EMOJI_ANIMATION_PACKS not configured)"
        await update.effective_message.reply_text("Usage: /emojifx &lt;emoji&gt;\nConfigured: " + configured)
        return
    path = await send_animated_emoji(context.bot, update.effective_chat.id, emoji)
    await update.effective_message.reply_text(
        f"EmojiFX path: <b>{path}</b> (chain: tg-emoji → sticker → gif → static)"
    )


async def emojipack_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    """Admin: show the currently configured emoji mapping."""
    if not await is_admin(context, update.effective_user.id):
        return
    data = packs()
    if not data:
        await update.effective_message.reply_text(
            "EMOJI_ANIMATION_PACKS is not set. Example:\n"
            '<code>{"🔥": {"sticker": "file_id", "gif": "https://t.me/c/..."}}</code>'
        )
        return
    lines = [f"{json.dumps(k, ensure_ascii=False)} → {json.dumps(v, ensure_ascii=False)[:120]}" for k, v in sorted(data.items())]
    await update.effective_message.reply_text("<b>Animated emoji pack</b>\n" + "\n".join(lines[:40]))


def register(app) -> None:
    private = filters.ChatType.PRIVATE
    app.add_handler(CommandHandler("emojifx", emojifx_cmd, filters=private))
    app.add_handler(CommandHandler("emojipack", emojipack_cmd, filters=private))
