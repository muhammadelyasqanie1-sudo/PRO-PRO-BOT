"""Smart sliding-window rate limiting, per user and per scope.

Two independent windows protect the bot from floods:
* messages / commands   -> RATE_LIMIT_MSG_PER_MIN (default 20)
* callback button taps  -> RATE_LIMIT_CB_PER_MIN (default 60)

Administrators and the owner are always exempt. When a user exceeds the limit
the update is dropped with a localized notice (at most one notice every 10
seconds, so the limiter itself never becomes a spam channel).
"""
from __future__ import annotations

import asyncio
import logging
import os
import time
from collections import defaultdict, deque

from telegram import Update
from telegram.ext import ApplicationHandlerStop, ContextTypes

from .i18n import t, t_all
from .utils import get_db, is_admin

log = logging.getLogger(__name__)

WINDOW_SECONDS = 60.0
WARN_COOLDOWN_SECONDS = 10.0
_CLEANUP_INTERVAL = 300.0
_last_cleanup = 0.0


def _env_int(name: str, default: int) -> int:
    try:
        return int(os.getenv(name, str(default)).strip() or default)
    except ValueError:
        return default


MSG_PER_MIN = _env_int("RATE_LIMIT_MSG_PER_MIN", 20)
CB_PER_MIN = _env_int("RATE_LIMIT_CB_PER_MIN", 60)

# user_id -> scope -> deque of monotonic timestamps
_hits: dict[int, dict[str, deque]] = defaultdict(lambda: defaultdict(deque))
_warned_at: dict[int, float] = {}
_lock = asyncio.Lock()


def _scope(update: Update) -> str | None:
    if update.callback_query is not None:
        return "cb"
    msg = update.message or update.effective_message
    if msg is not None:
        return "cmd" if (msg.text or "").startswith("/") else "msg"
    return None


def _limit_for(scope: str) -> int:
    return CB_PER_MIN if scope == "cb" else MSG_PER_MIN


def reset(user_id: int) -> None:
    """Clear the windows for one user (e.g. after an admin action)."""
    _hits.pop(user_id, None)
    _warned_at.pop(user_id, None)


async def _cleanup() -> None:
    global _last_cleanup
    now = time.monotonic()
    if now - _last_cleanup < _CLEANUP_INTERVAL:
        return
    _last_cleanup = now
    stale = []
    for user_id, scopes in _hits.items():
        for scope, window in scopes.items():
            cutoff = now - WINDOW_SECONDS
            while window and window[0] < cutoff:
                window.popleft()
        if not any(scopes.values()):
            stale.append(user_id)
    for user_id in stale:
        _hits.pop(user_id, None)


async def allow(user_id: int, scope: str) -> bool:
    """Sliding-window check; True when the action fits inside the limit."""
    async with _lock:
        now = time.monotonic()
        window = _hits[user_id][scope]
        cutoff = now - WINDOW_SECONDS
        while window and window[0] < cutoff:
            window.popleft()
        if len(window) >= _limit_for(scope):
            return False
        window.append(now)
        await _cleanup()
        return True


async def rate_limit_guard(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    """TypeHandler registered at group=-2, so it runs before every other handler."""
    user = update.effective_user
    if user is None or user.is_bot:
        return
    if MSG_PER_MIN <= 0 and CB_PER_MIN <= 0:
        return
    try:
        if await is_admin(context, user.id):
            return
    except Exception:
        pass
    scope = _scope(update)
    if scope is None:
        return
    if await allow(user.id, scope):
        return

    now = time.monotonic()
    notify = now - _warned_at.get(user.id, 0.0) > WARN_COOLDOWN_SECONDS
    _warned_at[user.id] = now
    log.warning("rate limit hit", extra={"user_id": user.id, "scope": scope})

    if not notify:
        raise ApplicationHandlerStop

    lang = None
    try:
        row = await get_db(context).get_user(user.id)
        lang = row.get("lang") if row else None
    except Exception:
        pass
    text = t(lang, "rate_limited") if lang else t_all("rate_limited")
    try:
        if update.callback_query is not None:
            await update.callback_query.answer(text, show_alert=False)
        elif update.effective_message is not None:
            await update.effective_message.reply_text(text)
    except Exception:
        pass
    raise ApplicationHandlerStop
