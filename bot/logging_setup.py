"""Logging configuration with optional single-line JSON output.

Set LOG_FORMAT=json for log aggregators (Railway logs, Loki, journald ...).
Every record becomes one JSON object: ts, level, logger, msg and any structured
fields passed via ``extra={"user_id": ..., "event": ...}``. Tracebacks are
embedded under "exc" instead of being printed raw.
"""
from __future__ import annotations

import datetime as _dt
import json
import logging
import os
import sys

_STRUCTURED_FIELDS = (
    "user_id",
    "chat_id",
    "scope",
    "event",
    "duration_ms",
    "status",
    "path",
)


class JsonFormatter(logging.Formatter):
    def format(self, record: logging.LogRecord) -> str:
        payload: dict[str, object] = {
            "ts": _dt.datetime.now(_dt.timezone.utc).isoformat(timespec="milliseconds"),
            "level": record.levelname,
            "logger": record.name,
            "msg": record.getMessage(),
        }
        for field in _STRUCTURED_FIELDS:
            if hasattr(record, field):
                payload[field] = getattr(record, field)
        if record.exc_info:
            payload["exc"] = self.formatException(record.exc_info)
        try:
            return json.dumps(payload, ensure_ascii=False)
        except (TypeError, ValueError):
            return json.dumps({"msg": repr(payload.get("msg")), "level": record.levelname})


def setup_logging(level: str = "INFO", fmt: str | None = None) -> None:
    """Replace root handlers with either a text or a JSON formatter."""
    fmt = (fmt or os.getenv("LOG_FORMAT", "text")).strip().lower()
    root = logging.getLogger()
    root.setLevel(getattr(logging, str(level).upper(), logging.INFO))

    handler = logging.StreamHandler(sys.stdout)
    if fmt == "json":
        handler.setFormatter(JsonFormatter())
    else:
        handler.setFormatter(
            logging.Formatter("%(asctime)s | %(levelname)s | %(name)s | %(message)s")
        )
    root.handlers[:] = [handler]

    # keep the bot token and SQL noise out of the logs
    for noisy in ("httpx", "telegram.Bot", "telegram.request", "aiosqlite", "asyncpg"):
        logging.getLogger(noisy).setLevel(logging.WARNING)
