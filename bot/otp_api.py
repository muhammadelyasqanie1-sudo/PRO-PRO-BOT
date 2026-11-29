"""Augestel IPRN provider integration: inventory sync, message polling, instant webhook.

``bot/miniapp.py`` already imports ``sync_augestel_numbers`` from this module for
the Mini App "Provider sync" button; this module completes that integration.

Features
  * multi-key fallback: managed keys from the admin panel (api_keys table) are
    tried in order, then the AUGESTEL_API_KEY environment variable;
  * a 60-second minimum interval between inventory syncs (stored in settings);
  * flexible response parsing - the provider's response shape differs between
    account versions, so common field names are all recognised;
  * instant OTP delivery through ``POST /webhooks/augestel`` (signed with a
    shared secret) so users get codes without waiting for the polling cycle;
  * optional background polling every ``OTP_POLL_SECONDS`` (default 30, 0 = off)
    as a fallback when no webhook is configured.

Delivery always goes through the admin-editable ``otp_template`` setting, the
same template the KSI webhook uses.
"""
from __future__ import annotations

import asyncio
import hashlib
import hmac
import html
import json
import logging
import os
import re
import time
from typing import Any

import aiohttp
from aiohttp import web

log = logging.getLogger("otp_api")

DEFAULT_TEMPLATE = (
    "\U0001F510 <b>PRO+PRO</b>\n\U0001F4F1 {service}\n\U0001F30D {country}\n\U0001F4E1 <code>{number}</code>\n"
    "\U0001F522 Code: <code>{code}</code>\n\U0001F552 {time}\n\U0001F5E3 {language}\n<pre>{message}</pre>"
)
CODE_RE = re.compile(r"(?<!\d)(\d{3}-\d{3}|\d{4,8})(?!\d)")
MIN_SYNC_INTERVAL_SECONDS = 60

_NUMBER_KEYS = ("number", "phone", "phone_number", "msisdn", "did", "destination", "receiver", "to")
_MESSAGE_KEYS = ("message", "text", "sms", "body", "content", "sms_text")
_TIME_KEYS = ("received_at", "timestamp", "date", "time", "created_at", "datetime")
_COUNTRY_KEYS = ("country", "country_name", "region", "country_code")
_RANGE_KEYS = ("range", "range_name", "operator", "network", "source", "service", "type")
_ID_KEYS = ("id", "message_id", "msg_id", "sms_id", "uuid")


def _pick(mapping: dict, keys: tuple[str, ...]) -> str:
    for key in keys:
        value = mapping.get(key)
        if value not in (None, ""):
            return str(value).strip()
    return ""


def _digits(value: str) -> str:
    return "".join(ch for ch in str(value or "") if ch.isdigit())


# ------------------------------------------------------------------ provider calls
def _api_base() -> str:
    return os.getenv("AUGESTEL_API_BASE", "https://augestel.com/api/v1/iprn").strip().rstrip("/")


def _messages_path() -> str:
    return os.getenv("AUGESTEL_MESSAGES_PATH", "/messages").strip() or "/messages"


def _numbers_path() -> str:
    return os.getenv("AUGESTEL_NUMBERS_PATH", "/numbers").strip() or "/numbers"


async def _active_keys(db) -> list[str]:
    keys: list[str] = []
    try:
        rows = await db.list_active_api_keys()
        keys.extend(str(row["api_key"]).strip() for row in rows if row.get("api_key"))
    except Exception:  # noqa: BLE001
        log.warning("Could not read managed API keys; falling back to the env key.")
    env_key = os.getenv("AUGESTEL_API_KEY", "").strip()
    if env_key and env_key not in ("put-your-Augestel-API-key-here",):
        keys.append(env_key)
    seen: set[str] = set()
    return [k for k in keys if not (k in seen or seen.add(k))]


async def _fetch_json(session: aiohttp.ClientSession, path: str, key: str) -> Any:
    url = _api_base() + path
    headers = {
        "Accept": "application/json",
        "X-API-Key": key,
        "Authorization": f"Bearer {key}",
    }
    async with session.get(url, headers=headers, timeout=aiohttp.ClientTimeout(total=20)) as resp:
        text = await resp.text()
        if resp.status >= 400:
            raise RuntimeError(f"HTTP {resp.status}: {text[:200]}")
        try:
            return json.loads(text)
        except json.JSONDecodeError as exc:
            raise RuntimeError(f"Non-JSON response: {text[:200]}") from exc


async def _fetch_with_fallback(db, path: str) -> Any:
    keys = await _active_keys(db)
    if not keys:
        raise RuntimeError("No Augestel API key is configured. Add one in the admin panel or set AUGESTEL_API_KEY.")
    last_error: Exception | None = None
    async with aiohttp.ClientSession() as session:
        for key in keys:
            try:
                return await _fetch_json(session, path, key)
            except RuntimeError as exc:
                last_error = exc
                log.warning("Augestel request failed with a managed key (%s); trying the next key.", exc)
    raise last_error or RuntimeError("Augestel request failed.")


# ------------------------------------------------------------------ inventory sync
def _parse_numbers(payload: Any) -> list[dict[str, str]]:
    items: list[Any] = []
    if isinstance(payload, list):
        items = payload
    elif isinstance(payload, dict):
        for key in ("data", "numbers", "ranges", "items", "result", "results"):
            value = payload.get(key)
            if isinstance(value, list):
                items = value
                break
        if not items and any(k in payload for k in _NUMBER_KEYS):
            items = [payload]
    records: list[dict[str, str]] = []
    for item in items:
        if not isinstance(item, dict):
            item = {"number": str(item)}
        number = _pick(item, _NUMBER_KEYS)
        if not number:
            continue
        records.append(
            {
                "number": number,
                "country": _pick(item, _COUNTRY_KEYS) or "Unknown",
                "range_name": _pick(item, _RANGE_KEYS),
            }
        )
    return records


async def sync_augestel_numbers(db) -> dict[str, int]:
    """Fetch the provider inventory into the admin review queue.

    Raises RuntimeError('... wait at least ...') when called more often than
    once per minute, and RuntimeError for provider/API problems.
    """
    now = time.time()
    try:
        last = float(await db.get_setting("augestel_last_sync_ts", "0") or 0)
    except (TypeError, ValueError):
        last = 0.0
    remaining = int(MIN_SYNC_INTERVAL_SECONDS - (now - last))
    if remaining > 0:
        raise RuntimeError(f"Augestel rate limit: wait at least {remaining} more seconds before syncing again.")

    payload = await _fetch_with_fallback(db, _numbers_path())
    records = _parse_numbers(payload)
    added, duplicates = (0, 0)
    if records:
        added, duplicates = await db.add_pending_provider_numbers(records)
    await db.set_setting("augestel_last_sync_ts", str(now))
    log.info("Augestel inventory sync: %s new, %s duplicates of %s fetched.", added, duplicates, len(records))
    return {"added": added, "duplicates": duplicates, "total": len(records)}


# ------------------------------------------------------------------ OTP delivery
def parse_message_payload(payload: Any) -> list[dict[str, str]]:
    """Normalise any supported provider payload shape into message dicts."""
    items: list[Any] = []
    if isinstance(payload, list):
        items = payload
    elif isinstance(payload, dict):
        for key in ("data", "messages", "items", "result", "results", "sms"):
            value = payload.get(key)
            if isinstance(value, list):
                items = value
                break
        else:
            items = [payload]
    messages: list[dict[str, str]] = []
    for item in items:
        if not isinstance(item, dict):
            continue
        number = _pick(item, _NUMBER_KEYS)
        text = _pick(item, _MESSAGE_KEYS)
        if not number or not text:
            continue
        messages.append(
            {
                "number": number,
                "message": text,
                "received_at": _pick(item, _TIME_KEYS),
                "source": _pick(item, _RANGE_KEYS) or "SMS",
                "country": _pick(item, _COUNTRY_KEYS),
                "id": _pick(item, _ID_KEYS),
            }
        )
    return messages


def _extract_code(message: str) -> str:
    match = CODE_RE.search(message or "")
    return match.group(1) if match else "not detected"


async def deliver_otp(application, message: dict[str, str]) -> dict[str, Any]:
    """Store an OTP once and push it to every user the number is assigned to."""
    db = application.bot_data["db"]
    number = message["number"]
    received = message.get("received_at") or ""
    dedupe = message.get("id") or hashlib.sha256(
        f"{number}|{received}|{message.get('source', 'SMS')}|{message['message']}".encode("utf-8")
    ).hexdigest()
    if not await db.save_otp_once(dedupe, number, message["message"], received):
        return {"delivered": False, "duplicate": True}

    assigned = await db.assigned_users_for_number(number)
    if not assigned:
        rows = await db._all(
            "SELECT number, assigned_user_id FROM phone_numbers "
            "WHERE status='assigned' AND assigned_user_id IS NOT NULL"
        )
        assigned = [
            int(row["assigned_user_id"])
            for row in rows
            if _digits(row["number"]) == _digits(number) and row["assigned_user_id"]
        ]
    if not assigned:
        return {"delivered": False, "assigned": 0}

    template = await db.get_setting("otp_template", DEFAULT_TEMPLATE)
    values = {
        "{language}": "English / \u062f\u0631\u06cc",
        "{service}": html.escape(message.get("source") or "SMS"),
        "{country}": html.escape(message.get("country") or "N/A"),
        "{number}": html.escape(number),
        "{code}": html.escape(_extract_code(message["message"])),
        "{time}": html.escape(received or "N/A"),
        "{message}": html.escape(message["message"][:2500]),
    }
    text = template
    for token, value in values.items():
        text = text.replace(token, value)
    sent = 0
    for uid in set(assigned):
        try:
            await application.bot.send_message(chat_id=uid, text=text)
            sent += 1
        except Exception as exc:  # noqa: BLE001
            log.warning("Could not deliver webhook OTP to user %s (%s).", uid, type(exc).__name__)
    from .ops import METRICS

    METRICS.tick("otp_delivered", sent)
    return {"delivered": sent > 0, "users": sent}


# ------------------------------------------------------------------ webhook
def _secret_valid(request: web.Request, raw_body: bytes, secret: str) -> bool:
    signature = request.headers.get("X-Augestel-Signature", "").strip()
    if signature:
        expected = "sha256=" + hmac.new(secret.encode("utf-8"), raw_body, hashlib.sha256).hexdigest()
        return hmac.compare_digest(expected, signature)
    supplied = request.headers.get("X-Webhook-Secret", "").strip() or request.query.get("secret", "").strip()
    return bool(supplied) and hmac.compare_digest(supplied, secret)


async def augestel_webhook(request: web.Request) -> web.Response:
    """Instant OTP endpoint: POST /webhooks/augestel with a shared secret."""
    secret = os.getenv("AUGESTEL_WEBHOOK_SECRET", "").strip()
    if not secret:
        return web.json_response({"ok": False, "error": "AUGESTEL_WEBHOOK_SECRET is not configured."}, status=503)
    raw_body = await request.read()
    if not _secret_valid(request, raw_body, secret):
        return web.json_response({"ok": False, "error": "Invalid webhook signature."}, status=401)
    try:
        payload = json.loads(raw_body.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        return web.json_response({"ok": False, "error": "Invalid JSON body."}, status=400)

    messages = parse_message_payload(payload)
    if not messages:
        return web.json_response({"ok": True, "processed": 0, "note": "no recognised message fields"})
    application = request.app["telegram_app"]
    delivered = 0
    duplicates = 0
    for message in messages:
        try:
            result = await deliver_otp(application, message)
        except Exception:  # noqa: BLE001
            log.exception("Webhook OTP delivery failed")
            result = {"delivered": False}
        delivered += 1 if result.get("delivered") else 0
        duplicates += 1 if result.get("duplicate") else 0
    return web.json_response({"ok": True, "processed": len(messages), "delivered": delivered, "duplicates": duplicates})


def register(web_app: web.Application) -> None:
    web_app.router.add_post("/webhooks/augestel", augestel_webhook)


# ------------------------------------------------------------------ polling fallback
async def poll_once(application) -> int:
    db = application.bot_data["db"]
    try:
        payload = await _fetch_with_fallback(db, _messages_path())
    except RuntimeError as exc:
        log.warning("Augestel polling skipped: %s", exc)
        return 0
    messages = parse_message_payload(payload)
    delivered = 0
    for message in messages:
        try:
            result = await deliver_otp(application, message)
        except Exception:  # noqa: BLE001
            log.exception("Poll OTP delivery failed")
            continue
        delivered += 1 if result.get("delivered") else 0
    return delivered


async def poll_loop(application, interval_seconds: int = 30) -> None:
    interval = max(10, int(interval_seconds))
    log.info("Augestel polling started (every %ss). Set OTP_POLL_SECONDS=0 to disable.", interval)
    while True:
        try:
            await poll_once(application)
        except asyncio.CancelledError:
            raise
        except Exception:  # noqa: BLE001
            log.exception("Augestel polling cycle failed")
        await asyncio.sleep(interval)
