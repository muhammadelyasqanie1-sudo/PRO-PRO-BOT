"""Provider-agnostic instant OTP webhook: ``POST /webhooks/otp``.

Registered on the same web server as the Mini App (see bot/miniapp.py), so one
deployment exposes ``/webhooks/ksiiprn`` (KSI) and ``/webhooks/otp`` (any other
provider) on the same port.

Authentication: HMAC-SHA256 over the raw request body, sent as
``X-OTP-Signature: sha256=<hex>`` and matched against ANY secret listed in
``OTP_WEBHOOK_SECRETS`` (comma separated). Listing several active secrets
supports zero-downtime key rotation: add the new secret, flip the provider,
remove the old one.

Payload shape (tolerant, first match wins):
    number  <- number | phone_number | phone | msisdn | receiver | destination
    message <- message | text | body | sms | content | otp_message
    optional: received_at|timestamp, id|message_id, source|type|service,
              country|country_name, status, event, and an Augestel-style
              ``{"data": {...}}`` wrapper.

Flow: signature check -> field extraction -> delivery-status filter ->
dedupe (otp_messages.provider_key) -> instant relay to every user assigned
to that number (digit-normalized fallback included) -> optional OTP_CHANNEL_ID
mirror -> analytics event.
"""
from __future__ import annotations

import hashlib
import hmac
import html
import json
import logging
import os
import re

from aiohttp import web

from .flags import flag_for, service_icon

log = logging.getLogger(__name__)

DEFAULT_OTP_TEMPLATE = (
    "🔐 <b>PRO+PRO</b>\n"
    "📱 {service}\n"
    "🌍 {country}\n"
    "📞 <code>{number}</code>\n"
    "🔢 Code: <code>{code}</code>\n"
    "🕒 {time}\n"
    "🗣 {language}\n"
    "<pre>{message}</pre>"
)

NUMBER_KEYS = ("number", "phone_number", "phone", "msisdn", "receiver", "destination")
MESSAGE_KEYS = ("message", "text", "body", "sms", "content", "otp_message")
COUNTRY_KEYS = ("country", "country_name", "range_name")
SOURCE_KEYS = ("source", "type", "service", "provider")
RECEIVED_KEYS = ("received_at", "timestamp", "received")
ID_KEYS = ("id", "message_id", "event_id")
OK_STATUS = {"delivered", "received", "success", "successful", "ok", ""}

# Matches real OTP codes like "123-456" or "483219" without swallowing
# dash-separated dates like 2026-11-30 (a digit run followed by '-' is
# treated as part of a larger sequence, not a code).
CODE_RE = re.compile(r"(?<!\d)(\d{3}-\d{3}|\d{4,8})(?![\d-])")


def _json(data: dict, status: int = 200) -> web.Response:
    return web.json_response(data, status=status)


def _digits(value: object) -> str:
    return "".join(ch for ch in str(value or "") if ch.isdigit())


def secrets() -> list[str]:
    raw = os.getenv("OTP_WEBHOOK_SECRETS", "").strip()
    return [s.strip() for s in raw.split(",") if s.strip()]


def signature_ok(raw_body: bytes, header_value: str) -> bool:
    """HMAC-SHA256 over the raw body against ANY configured secret (rotation)."""
    configured = secrets()
    if not configured:
        return False
    received = (header_value or "").strip()
    if received.lower().startswith("sha256="):
        received = received[7:]
    received = received.strip().lower()
    if not received:
        return False
    for secret in configured:
        expected = hmac.new(secret.encode("utf-8"), raw_body, hashlib.sha256).hexdigest()
        if hmac.compare_digest(expected, received):
            return True
    return False


def extract_code(message: str) -> str:
    m = CODE_RE.search(message or "")
    return m.group(1) if m else ""


def _first(data: dict, keys) -> str:
    for key in keys:
        value = data.get(key)
        if value is not None and str(value).strip():
            return str(value).strip()
    return ""


async def relay_otp(
    telegram_app,
    number: str,
    message: str,
    received_at: str = "",
    source: str = "SMS",
    raw_id: str = "",
    country: str = "",
) -> int:
    """Dedupe, persist and instantly deliver one OTP. Returns delivered count.

    -1 means the message was a duplicate (already stored).
    """
    db = telegram_app.bot_data["db"]
    dedupe = raw_id or hashlib.sha256(
        f"{number}|{received_at}|{source}|{message}".encode("utf-8")
    ).hexdigest()
    if not await db.save_otp_once(dedupe, number, message, received_at):
        return -1

    assigned = await db.assigned_users_for_number(number)
    if not assigned:
        # Fallback: compare digits only, so "+93700..." and "93700..." match.
        rows = await db._all(
            "SELECT number, assigned_user_id FROM phone_numbers "
            "WHERE status='assigned' AND assigned_user_id IS NOT NULL"
        )
        assigned = [
            int(r["assigned_user_id"]) for r in rows if _digits(r["number"]) == _digits(number)
        ]
    if not assigned:
        return 0

    row = await db._one("SELECT service, country FROM phone_numbers WHERE number=? LIMIT 1", (number,))
    service = source or "SMS"
    if not country:
        country = (row.get("country") if row else "") or "N/A"

    values = {
        "{language}": "English / دری / پښتو / Русский",
        "{service}": f"{service_icon(service)} {service}",
        "{country}": f"{flag_for(country)} {country}",
        "{number}": number,
        "{code}": extract_code(message) or "not detected",
        "{time}": received_at or "N/A",
        "{message}": message[:2500],
    }
    text = await db.get_setting("otp_template", DEFAULT_OTP_TEMPLATE)
    for token, value in values.items():
        text = text.replace(token, html.escape(str(value)))

    delivered = 0
    for uid in set(assigned):
        try:
            await telegram_app.bot.send_message(chat_id=uid, text=text)
            delivered += 1
        except Exception as exc:
            log.warning("instant OTP delivery to %s failed: %s", uid, type(exc).__name__)

    channel_id = os.getenv("OTP_CHANNEL_ID", "").strip()
    if channel_id and channel_id.lstrip("-").isdigit():
        try:
            await telegram_app.bot.send_message(int(channel_id), text)
        except Exception as exc:
            log.warning("OTP channel mirror failed: %s", type(exc).__name__)

    analytics = telegram_app.bot_data.get("analytics")
    if analytics is not None:
        try:
            await analytics.log(assigned[0] if assigned else None, "otp_delivered", service)
        except Exception:
            pass
    return delivered


async def otp_webhook(request: web.Request) -> web.Response:
    if not secrets():
        return _json({"ok": False, "error": "OTP webhook secrets are not configured."}, 503)
    raw_body = await request.read()
    if not signature_ok(raw_body, request.headers.get("X-OTP-Signature", "")):
        return _json({"ok": False, "error": "Invalid signature."}, 401)
    try:
        payload = json.loads(raw_body.decode("utf-8"))
    except (UnicodeDecodeError, json.JSONDecodeError):
        return _json({"ok": False, "error": "Invalid JSON body."}, 400)
    if not isinstance(payload, dict):
        return _json({"ok": False, "error": "Payload must be a JSON object."}, 400)

    # Augestel-style wrapper: {"event": ..., "data": {...}} — otherwise the payload itself.
    data = payload.get("data") if isinstance(payload.get("data"), dict) else payload

    number = _first(data, NUMBER_KEYS)
    message = _first(data, MESSAGE_KEYS)
    if not number or not message:
        return _json({"ok": False, "error": "Message event is missing number or message."}, 400)

    event = str(data.get("event") or payload.get("event") or "").strip().lower()
    if event and event not in ("message.received", "sms.received", "message", "sms"):
        log.info("Acknowledged OTP webhook event: %s", event[:60])
        return _json({"ok": True, "ignored": event})
    status = str(data.get("status") or payload.get("status") or "").strip().lower()
    if status not in OK_STATUS:
        return _json({"ok": True, "ignored": status})

    delivered = await relay_otp(
        request.app["telegram_app"],
        number=number,
        message=message,
        received_at=_first(data, RECEIVED_KEYS),
        source=_first(data, SOURCE_KEYS) or "SMS",
        raw_id=_first(data, ID_KEYS),
        country=_first(data, COUNTRY_KEYS),
    )
    return _json({"ok": True, "duplicate": delivered == -1, "delivered": max(delivered, 0)})


def register_otp_webhook_routes(server: web.Application) -> None:
    """Attach the generic OTP webhook next to the KSI one on the shared server."""
    server.router.add_post("/webhooks/otp", otp_webhook)
