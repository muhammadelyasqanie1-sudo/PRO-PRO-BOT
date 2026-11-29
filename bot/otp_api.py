"""Augestel provider integration: inventory sync, OTP polling and delivery.

This module was missing from the repository even though ``bot/miniapp.py``
imports it (``admin_provider_sync`` crashed with ModuleNotFoundError) and the
README documents the 30-second polling behaviour. It now provides:

* ``sync_augestel_numbers(db)``  - pull the provider number list and stage it
  in ``pending_provider_numbers`` for the existing admin review flow.
* ``poll_once(bot, db)``         - fetch delivered SMS for every active API
  key, dedupe through ``Database.save_otp_once`` and hand each new message to
  ``deliver_otp``.
* ``deliver_otp(...)``           - the single delivery pipeline shared by the
  polling loop and the KSI webhook in ``bot/miniapp.py``: template render,
  copyable code button, live "WAITING OTP" status edit and a Nexus-style
  mirror post to the configured OTP channel.
* ``send_waiting_status(...)``   - the live WAITING-OTP status card users get
  right after a number is assigned; edited in place when the SMS arrives.
* ``announce_new_stock(...)``    - Nexus-style NEW STOCK ADDED announcement.
* ``start_polling(app)``         - background task started from
  ``bot/app.py::_post_init`` and cancelled in ``_post_shutdown``.
* ``/setotpchannel``             - owner/admin command that configures the
  mirror chat by forward, @username, numeric id or t.me link; ``off``
  disables mirroring.

Provider response shapes vary between accounts and API versions (the README
already warns about this), so every parser here is deliberately tolerant.
"""
from __future__ import annotations

import asyncio
import hashlib
import html
import json
import logging
import os
import re
from typing import Any

import aiohttp
from telegram import CopyTextButton, InlineKeyboardButton, InlineKeyboardMarkup, Update
from telegram.error import TelegramError
from telegram.ext import ApplicationHandlerStop, ContextTypes

log = logging.getLogger("otp")

# ------------------------------------------------------------------ configuration

def _api_base() -> str:
    return os.getenv("AUGESTEL_API_BASE", "https://augestel.com/api/v1/iprn").strip().rstrip("/")


def _messages_path() -> str:
    return os.getenv("AUGESTEL_MESSAGES_PATH", "/messages").strip() or "/messages"


def _numbers_path() -> str:
    return os.getenv("AUGESTEL_NUMBERS_PATH", "/numbers").strip() or "/numbers"


def _poll_interval() -> float:
    try:
        value = float(os.getenv("OTP_POLL_INTERVAL", "30"))
    except ValueError:
        return 30.0
    return min(max(value, 10.0), 300.0)


# ------------------------------------------------------------------ helpers

# OTP code extraction: 358-733 style pairs first, then plain 4-8 digit codes.
# (The previous inline copy inside bot/miniapp.py double-escaped \\d and never
# matched real digits - this regex is the corrected one.)
_CODE_RE = re.compile(r"(?<!\d)(\d{3}-\d{3}|\d{4,8})(?!\d)")


def extract_code(message: str) -> str:
    match = _CODE_RE.search(str(message or ""))
    if match:
        return match.group(1)
    fallback = re.findall(r"\d{4,8}", str(message or ""))
    return fallback[0] if fallback else "not detected"


def _digits(value: str) -> str:
    return "".join(ch for ch in str(value or "") if ch.isdigit())


def _with_plus(number: str) -> str:
    digits = _digits(number)
    return "+" + digits if digits else str(number or "").strip()


def _mask_number(number: str) -> str:
    digits = _digits(number)
    if len(digits) <= 8:
        return str(number or "")
    return digits[:6] + "XXX" + digits[-2:]


_COUNTRY_STYLES: dict[str, tuple[str, str]] = {
    "afghanistan": ("AF", "\U0001F1E6\U0001F1EB"),
    "senegal": ("SN", "\U0001F1F8\U0001F1F3"),
    "egypt": ("EG", "\U0001F1EA\U0001F1EC"),
    "ethiopia": ("ET", "\U0001F1EA\U0001F1F9"),
    "georgia": ("GE", "\U0001F1EC\U0001F1EA"),
    "guinea": ("GN", "\U0001F1EC\U0001F1F3"),
    "bissau": ("GW", "\U0001F1EC\U0001F1FC"),
    "iraq": ("IQ", "\U0001F1EE\U0001F1F6"),
    "ivory": ("CI", "\U0001F1E8\U0001F1EE"),
    "cote": ("CI", "\U0001F1E8\U0001F1EE"),
    "kyrgyz": ("KG", "\U0001F1F0\U0001F1EC"),
    "liberia": ("LR", "\U0001F1F1\U0001F1F7"),
    "maldives": ("MV", "\U0001F1F2\U0001F1FB"),
    "mali": ("ML", "\U0001F1F2\U0001F1F1"),
    "tanzania": ("TZ", "\U0001F1F9\U0001F1FF"),
    "timor": ("TL", "\U0001F1F9\U0001F1F1"),
    "togo": ("TG", "\U0001F1F9\U0001F1EC"),
    "kingdom": ("GB", "\U0001F1EC\U0001F1E7"),
    "yemen": ("YE", "\U0001F1FE\U0001F1EA"),
    "united states": ("US", "\U0001F1FA\U0001F1F8"),
    "india": ("IN", "\U0001F1EE\U0001F1F3"),
    "pakistan": ("PK", "\U0001F1F5\U0001F1F0"),
    "indonesia": ("ID", "\U0001F1EE\U0001F1E9"),
    "nigeria": ("NG", "\U0001F1F3\U0001F1EC"),
    "russia": ("RU", "\U0001F1F7\U0001F1FA"),
    "turkey": ("TR", "\U0001F1F9\U0001F1F7"),
    "iran": ("IR", "\U0001F1EE\U0001F1F7"),
    "emirates": ("AE", "\U0001F1E6\U0001F1EA"),
    "saudi": ("SA", "\U0001F1F8\U0001F1E6"),
    "philippines": ("PH", "\U0001F1F5\U0001F1ED"),
    "vietnam": ("VN", "\U0001F1FB\U0001F1F3"),
    "thailand": ("TH", "\U0001F1F9\U0001F1ED"),
    "malaysia": ("MY", "\U0001F1F2\U0001F1FE"),
    "brazil": ("BR", "\U0001F1E7\U0001F1F7"),
    "germany": ("DE", "\U0001F1E9\U0001F1EA"),
    "france": ("FR", "\U0001F1EB\U0001F1F7"),
}


def country_style(country: str) -> tuple[str, str]:
    """Return (ISO2, flag) for a stored country label; best effort."""
    key = str(country or "").casefold().strip()
    for name, style in _COUNTRY_STYLES.items():
        if name in key:
            return style
    iso = re.sub(r"[^A-Z]", "", key[:2].upper())
    return (iso or "XX", "\U0001F30D")


_SERVICE_ICONS = {
    "whatsapp": "\U0001F7E2",
    "telegram": "\u2708\uFE0F",
    "facebook": "\U0001F535",
    "instagram": "\U0001F4F8",
    "tiktok": "\U0001F3B5",
    "gmail": "\u2709\uFE0F",
    "google": "\U0001F50E",
    "other": "\U0001F9E9",
}


def service_icon(service: str) -> str:
    key = str(service or "").casefold()
    for name, icon in _SERVICE_ICONS.items():
        if name in key:
            return icon
    return "\U0001F4F1"


DEFAULT_OTP_TEMPLATE = (
    "\U0001F510 <b>PRO+PRO</b>\n"
    "\U0001F4F1 {service}\n"
    "\U0001F30D {country}\n"
    "\U0001F4DE <code>{number}</code>\n"
    "\U0001F522 Code: <code>{code}</code>\n"
    "\U0001F552 {time}\n"
    "\U0001F5E3 {language}\n"
    "<pre>{message}</pre>"
)


# ------------------------------------------------------- live "WAITING OTP" status

class WaitingRegistry:
    """chat/message ids of live WAITING-OTP status messages, keyed by number digits."""

    def __init__(self) -> None:
        self._items: dict[str, list[dict[str, int]]] = {}

    def register(self, number: str, chat_id: int, message_id: int) -> None:
        self._items.setdefault(_digits(number), []).append(
            {"chat_id": chat_id, "message_id": message_id}
        )

    def take(self, number: str) -> list[dict[str, int]]:
        return self._items.pop(_digits(number), [])


WAITING = WaitingRegistry()


# ------------------------------------------------------------------ database lookups

async def _number_row(db, number: str) -> dict[str, Any] | None:
    row = await db._one("SELECT * FROM phone_numbers WHERE number=?", (_with_plus(number),))
    if row:
        return row
    target = _digits(number)
    if not target:
        return None
    rows = await db._all("SELECT * FROM phone_numbers", ())
    return next((item for item in rows if _digits(item["number"]) == target), None)


async def _assigned_users(db, number: str) -> list[int]:
    exact = await db.assigned_users_for_number(_with_plus(number))
    if exact:
        return exact
    target = _digits(number)
    if not target:
        return []
    rows = await db._all(
        "SELECT number, assigned_user_id FROM phone_numbers "
        "WHERE status='assigned' AND assigned_user_id IS NOT NULL"
    )
    return [int(row["assigned_user_id"]) for row in rows if _digits(row["number"]) == target]


# ------------------------------------------------------------------ delivery pipeline

async def _render_otp_text(db, service: str, country: str, number: str, code: str,
                           received: str, message: str) -> str:
    template = await db.get_setting("otp_template", DEFAULT_OTP_TEMPLATE)
    values = {
        "{language}": "English / \u062F\u0631\u06CC",
        "{service}": str(service or "SMS"),
        "{country}": str(country or "N/A"),
        "{number}": str(number or "N/A"),
        "{code}": str(code or "not detected"),
        "{time}": str(received or "N/A"),
        "{message}": str(message or "")[:2500],
    }
    text_message = template
    for token, value in values.items():
        text_message = text_message.replace(token, html.escape(value))
    return text_message


def _code_button(code: str) -> list[InlineKeyboardButton]:
    return [InlineKeyboardButton(f"\U0001F4CB {code}", copy_text=CopyTextButton(text=code))]


async def _mirror_target(db) -> str:
    target = (await db.get_setting("otp_mirror_chat")).strip()
    if not target:
        target = os.getenv("OTP_CHANNEL_ID", "").strip()
    return target


async def _mirror(bot, db, service: str, country: str, number: str, code: str,
                  received: str, message: str) -> None:
    """Nexus-style public post: flag, hashtag, service, masked number, copyable code."""
    target = await _mirror_target(db)
    if not target:
        return
    chat_ref: int | str = target
    if target.lstrip("-").isdigit():
        chat_ref = int(target)
    iso, flag = country_style(country)
    bot_username = ""
    try:
        bot_username = (await bot.get_me()).username or ""
    except TelegramError:
        pass
    rows = [_code_button(code)]
    if bot_username:
        rows.append([InlineKeyboardButton("\U0001F916 Bot Link", url=f"https://t.me/{bot_username}")])
    text = (
        f"{flag} <b>#{iso}</b> {service_icon(service)} <b>{html.escape(str(service))}</b>"
        f" \u2014 <code>{html.escape(_mask_number(number))}</code>\n"
        f"<blockquote><#> Code {html.escape(str(service))} : <b>{html.escape(code)}</b>"
        " \u2014 don't share / \u0628\u0627\u0632\u0646\u0634\u0631 \u0645\u0645\u0646\u0648\u0639</blockquote>\n"
        f"\U0001F552 {html.escape(str(received or 'N/A'))}\n"
        f"<pre>{html.escape(str(message or '')[:400])}</pre>"
    )
    try:
        await bot.send_message(chat_id=chat_ref, text=text, reply_markup=InlineKeyboardMarkup(rows))
    except TelegramError as exc:
        log.warning("OTP mirror post to %s failed: %s", target, exc)


async def deliver_otp(bot, db, number: str, message: str, received: str, source: str = "SMS") -> bool:
    """Deliver one SMS to the assigned user(s) and mirror it to the OTP channel.

    Returns True when at least one assigned user received the message.
    """
    clean_number = str(number or "").strip()
    clean_message = str(message or "").strip()
    if not clean_number or not clean_message:
        return False
    code = extract_code(clean_message)
    row = await _number_row(db, clean_number)
    service = str(row["service"]) if row else source
    country = str(row["country"]) if row else "N/A"
    text_message = await _render_otp_text(db, service, country, clean_number, code, received, clean_message)
    user_markup = InlineKeyboardMarkup([_code_button(code)])

    delivered = False
    for uid in set(await _assigned_users(db, clean_number)):
        try:
            await bot.send_message(chat_id=uid, text=text_message, reply_markup=user_markup)
            delivered = True
        except TelegramError as exc:
            log.warning("OTP delivery to user %s failed: %s", uid, exc)

    # Close any live WAITING-OTP status message for this number.
    for item in WAITING.take(clean_number):
        try:
            await bot.edit_message_text(
                "\u2705 <b>OTP received</b> / \u06A9\u062F \u0631\u0633\u06CC\u062F\n"
                f"\U0001F522 <code>{html.escape(code)}</code>",
                chat_id=item["chat_id"],
                message_id=item["message_id"],
                reply_markup=user_markup,
            )
        except TelegramError:
            pass

    await _mirror(bot, db, service, country, clean_number, code, received, clean_message)
    return delivered


async def send_waiting_status(bot, chat_id: int, service: str, country: str, number: str) -> None:
    """Send the live 'WAITING OTP' status card (Nexus-style) and register it.

    When deliver_otp() later receives the SMS for this number, every status
    card registered here is edited in place into 'OTP received' with the
    copyable-code button.
    """
    _, flag = country_style(country)
    text = (
        f"{flag} <b>{html.escape(str(service))}</b> \u2014 {html.escape(str(country))}\n"
        f"\U0001F4DE <code>{html.escape(str(number))}</code>\n"
        "\u23F3 <b>WAITING OTP......</b> / \u062F\u0631 \u0627\u0646\u062A\u0638\u0627\u0631 \u06A9\u062F \u062A\u0623\u06CC\u06CC\u062F"
    )
    try:
        msg = await bot.send_message(chat_id=chat_id, text=text)
    except TelegramError:
        return
    WAITING.register(number, msg.chat_id, msg.message_id)


async def announce_new_stock(bot, db, service: str, country: str, quantity: int) -> None:
    """Nexus-style 'NEW STOCK ADDED' announcement to the OTP mirror channel."""
    target = await _mirror_target(db)
    if not target:
        return
    chat_ref: int | str = target
    if target.lstrip("-").isdigit():
        chat_ref = int(target)
    iso, flag = country_style(country)
    bot_username = ""
    try:
        bot_username = (await bot.get_me()).username or ""
    except TelegramError:
        pass
    rows = []
    if bot_username:
        rows.append([InlineKeyboardButton(f"{flag} \U0001F916 Number Bot", url=f"https://t.me/{bot_username}")])
    text = (
        "\U0001F514 <b>NEW STOCK ADDED</b> / \u0627\u0646\u0628\u0627\u0631 \u062C\u062F\u06CC\u062F \u0627\u0636\u0627\u0641\u0647 \u0634\u062F\n\n"
        f"\U0001F310 COUNTRY / \u06A9\u0634\u0648\u0631: {flag} <b>{html.escape(str(country))}</b> ({iso})\n"
        f"\U0001F4F1 SERVICE / \u0633\u0631\u0648\u06CC\u0633: {service_icon(service)} <b>{html.escape(str(service))}</b>\n"
        f"\U0001F4C8 QUANTITY / \u062A\u0639\u062F\u0627\u062F: <b>{quantity}</b>"
    )
    try:
        await bot.send_message(
            chat_id=chat_ref,
            text=text,
            reply_markup=InlineKeyboardMarkup(rows) if rows else None,
        )
    except TelegramError as exc:
        log.warning("Stock announcement to %s failed: %s", target, exc)


# ------------------------------------------------------------------ provider HTTP

def _field(item: dict[str, Any], names: tuple[str, ...]) -> str:
    for name in names:
        if name in item and item[name] not in (None, ""):
            return str(item[name])
    return ""


def _iter_message_items(payload: Any) -> list[dict[str, Any]]:
    if isinstance(payload, list):
        return [item for item in payload if isinstance(item, dict)]
    if isinstance(payload, dict):
        for key in ("messages", "data", "result", "list", "items", "sms"):
            value = payload.get(key)
            if isinstance(value, list):
                return [item for item in value if isinstance(item, dict)]
    return []


async def _fetch_provider_json(session: aiohttp.ClientSession, url: str, key: str) -> Any:
    headers = {
        "Accept": "application/json",
        # Different provider deployments read the key from different headers;
        # sending both plus the query parameter keeps one client compatible.
        "Authorization": f"Bearer {key}",
        "X-API-Key": key,
    }
    async with session.get(url, headers=headers, params={"key": key}) as response:
        body = await response.text()
        if response.status >= 400:
            raise RuntimeError(f"HTTP {response.status}: {body[:180]}")
        try:
            return json.loads(body)
        except json.JSONDecodeError as exc:
            raise RuntimeError(f"Non-JSON provider response: {body[:180]}") from exc


async def _active_keys(db) -> list[str]:
    keys = [str(row["api_key"]) for row in await db.list_active_api_keys() if row["api_key"]]
    if not keys:
        env_key = os.getenv("AUGESTEL_API_KEY", "").strip()
        if env_key:
            keys.append(env_key)
    return keys


# ------------------------------------------------------------------ polling

async def poll_once(bot, db) -> int:
    """Fetch provider messages once; deliver the new ones. Returns delivered count."""
    keys = await _active_keys(db)
    if not keys:
        return 0
    url = _api_base() + _messages_path()
    delivered = 0
    timeout = aiohttp.ClientTimeout(total=25)
    async with aiohttp.ClientSession(timeout=timeout) as session:
        for key in keys:
            try:
                payload = await _fetch_provider_json(session, url, key)
            except Exception as exc:  # noqa: BLE001 - one bad key must not stop the others
                log.warning("Augestel poll failed for key %s...%s: %s", key[:4], key[-4:], exc)
                continue
            for item in _iter_message_items(payload):
                number = _field(item, ("number", "phone", "phone_number", "msisdn", "destination", "to"))
                message = _field(item, ("message", "text", "body", "sms", "content", "otp"))
                received = _field(item, ("received_at", "receivedAt", "datetime", "date", "time", "timestamp", "created_at"))
                raw_id = _field(item, ("id", "message_id", "uid", "sms_id"))
                if not number or not message:
                    continue
                provider_key = raw_id or hashlib.sha256(
                    f"{key}|{number}|{received}|{message}".encode("utf-8")
                ).hexdigest()[:40]
                if not await db.save_otp_once(provider_key, _with_plus(number), message, received or "N/A"):
                    continue  # duplicate from an earlier poll
                if await deliver_otp(bot, db, number, message, received or "N/A", source="Augestel"):
                    delivered += 1
    return delivered


_warned_no_keys = False


async def _poll_loop(application, interval: float) -> None:
    global _warned_no_keys
    bot = application.bot
    db = application.bot_data["db"]
    await asyncio.sleep(10)  # let post_init and the web server settle first
    while True:
        try:
            keys = await _active_keys(db)
            if keys:
                _warned_no_keys = False
                count = await poll_once(bot, db)
                if count:
                    log.info("Delivered %s new OTP message(s) from the provider poll.", count)
            elif not _warned_no_keys:
                log.info("OTP polling idle: no active Augestel API key configured yet.")
                _warned_no_keys = True
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001 - the loop must survive any provider hiccup
            log.exception("OTP polling cycle failed")
        await asyncio.sleep(interval)


async def start_polling(application) -> asyncio.Task | None:
    interval = _poll_interval()
    task = asyncio.create_task(_poll_loop(application, interval))
    log.info("Augestel OTP polling started (every %ss).", interval)
    return task


# ------------------------------------------------------------------ inventory sync

async def sync_augestel_numbers(db) -> dict[str, int]:
    """Pull the provider number list and stage it for the admin review flow."""
    keys = await _active_keys(db)
    if not keys:
        raise RuntimeError(
            "No active Augestel API key configured. Add one in the admin panel or set AUGESTEL_API_KEY."
        )
    url = _api_base() + _numbers_path()
    timeout = aiohttp.ClientTimeout(total=25)
    payload: Any | None = None
    last_error: Exception | None = None
    async with aiohttp.ClientSession(timeout=timeout) as session:
        for key in keys:
            try:
                payload = await _fetch_provider_json(session, url, key)
                break
            except Exception as exc:  # noqa: BLE001 - try the next managed key
                last_error = exc
    if payload is None:
        raise RuntimeError(f"Provider API sync failed: {last_error}")
    records: list[dict[str, str]] = []
    for item in _iter_message_items(payload):
        number = _field(item, ("number", "phone", "phone_number", "msisdn", "range", "destination"))
        if not number:
            continue
        country = _field(item, ("country", "country_name", "range_name", "region")) or "Unknown"
        records.append({
            "number": number,
            "country": country,
            "range_name": _field(item, ("range_name", "operator", "network")),
        })
    if not records:
        raise RuntimeError(
            "Provider response contained no numbers; check AUGESTEL_NUMBERS_PATH against the account documentation."
        )
    added, duplicates = await db.add_pending_provider_numbers(records)
    return {"added": added, "duplicates": duplicates, "total": len(records)}


# ------------------------------------------------------------------ /setotpchannel

async def cmd_set_otp_channel(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    from .utils import get_db, is_admin

    if not await is_admin(context, update.effective_user.id):
        await update.effective_message.reply_text("Owner/admin only. \u0641\u0642\u0637 \u0645\u0627\u0644\u06A9 \u0648 \u0627\u062F\u0645\u06CC\u0646\u200C\u0647\u0627.")
        return
    context.user_data["state"] = "otp_channel_setup"
    await update.effective_message.reply_text(
        "\U0001F4E2 OTP mirror setup / \u062A\u0646\u0638\u06CC\u0645 \u06A9\u0627\u0646\u0627\u0644 \u06A9\u062F\u0647\u0627\n\n"
        "Forward any post from the target channel/group, or send its @username or numeric chat id (like -100...).\n"
        "\u06CC\u06A9 \u067E\u0633\u062A \u0627\u0632 \u06A9\u0627\u0646\u0627\u0644 \u0631\u0627 \u0641\u0648\u0631\u0648\u0627\u0631\u062F \u06A9\u0646\u06CC\u062F\u060C \u06CC\u0627 @\u06CC\u0648\u0632\u0631\u0646\u06CC\u0645 \u06CC\u0627 \u0622\u06CC\u200C\u062F\u06CC \u0639\u062F\u062F\u06CC \u0631\u0627 \u0628\u0641\u0631\u0633\u062A\u06CC\u062F.\n\n"
        "Send <code>off</code> to disable mirroring \u00B7 /cancel to abort."
    )


async def on_otp_channel_text(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    """Consume the reply during OTP-channel setup only; otherwise pass through."""
    if context.user_data.get("state") != "otp_channel_setup":
        return
    from .utils import get_db

    msg = update.effective_message
    db = get_db(context)
    context.user_data.pop("state", None)
    text = (msg.text or "").strip()

    if text.casefold() in ("off", "\u062E\u0627\u0645\u0648\u0634", "/cancel"):
        await db.set_setting("otp_mirror_chat", "")
        await msg.reply_text(
            "\U0001F507 OTP mirroring disabled. / \u06A9\u0627\u0646\u0627\u0644 \u06A9\u062F\u0647\u0627 \u062E\u0627\u0645\u0648\u0634 \u0634\u062F."
        )
        raise ApplicationHandlerStop

    forward_chat = getattr(msg, "forward_from_chat", None)
    target = ""
    title = ""
    if forward_chat is not None:
        target = str(forward_chat.id)
        title = forward_chat.title or target
    else:
        username = text[1:] if text.startswith("@") else text
        link_match = re.search(r"t\.me/(@?[A-Za-z0-9_]{4,64})", text)
        if link_match:
            username = link_match.group(1).lstrip("@")
        if text.lstrip("-").isdigit():
            target = text
        elif username and not username.lstrip("-").isdigit():
            target = "@" + username.lstrip("@")
        else:
            await msg.reply_text(
                "\u26A0\uFE0F Unrecognised target. / \u0647\u062F\u0641 \u0631\u0627 \u0641\u0648\u0631\u0648\u0627\u0631\u062F \u06A9\u0646\u06CC\u062F \u06CC\u0627 @\u06CC\u0648\u0632\u0631\u0646\u06CC\u0645 \u06CC\u0627 \u0622\u06CC\u200C\u062F\u06CC \u0639\u062F\u062F\u06CC \u0628\u0641\u0631\u0633\u062A\u06CC\u062F."
            )
            raise ApplicationHandlerStop

    try:
        chat_obj = await context.bot.get_chat(target)
        title = chat_obj.title or title or target
    except TelegramError as exc:
        await msg.reply_text(
            f"\u26A0\uFE0F Could not resolve {html.escape(target)}: {html.escape(str(exc))}\n"
            "Add the bot as an administrator there, or send a numeric id like -100... ."
        )
        raise ApplicationHandlerStop

    await db.set_setting("otp_mirror_chat", str(chat_obj.id))
    await msg.reply_text(
        f"\u2705 OTP mirror enabled: <b>{html.escape(title)}</b> (<code>{chat_obj.id}</code>)\n"
        "\u06A9\u062F\u0647\u0627\u06CC \u062F\u0631\u06CC\u0627\u0641\u062A\u06CC \u0627\u0632 \u0627\u06CC\u0646 \u0628\u0639\u062F \u062F\u0631 \u06A9\u0627\u0646\u0627\u0644 \u0646\u06CC\u0632 \u067E\u0633\u062A \u0645\u06CC\u200C\u0634\u0648\u0646\u062F."
    )
    raise ApplicationHandlerStop
