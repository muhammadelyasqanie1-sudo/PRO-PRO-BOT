"""Shared presentation helpers for user-facing chat cards.

Telegram messages are plain HTML, so the visual language here is built from
separators, spacing, emphasis, quotes and emoji. Keeping the pieces in one
module is what makes every screen feel like the same product instead of a pile
of one-off messages.
"""
from __future__ import annotations

WIDE = "━━━━━━━━━━━━━━━━━━"
THIN = "──────────────"

_KEYCAPS = {1: "1️⃣", 2: "2️⃣", 3: "3️⃣", 4: "4️⃣", 5: "5️⃣"}

_BAR_ON = "▰"
_BAR_OFF = "▱"


def header(icon: str, title: str, subtitle: str | None = None) -> str:
    """Top of a card: emoji, a bold uppercase title and an optional subtitle."""
    lines = [f"{icon}  <b>{title.upper()}</b>"]
    if subtitle:
        lines.append(f"<i>{subtitle}</i>")
    lines.append(WIDE)
    return "\n".join(lines)


def footer(note: str | None = None) -> str:
    """Bottom rule, optionally with a quiet hint under it."""
    return WIDE + (f"\n<i>{note}</i>" if note else "")


def keycap(index: int) -> str:
    return _KEYCAPS.get(index, f"{index}.")


def status_line(label: str, value: str) -> str:
    return f"{label}  <b>{value}</b>"


def bar(percent: int, width: int = 10) -> str:
    """A readable text progress bar, e.g. ▰▰▰▰▱▱▱▱▱▱."""
    percent = max(0, min(100, int(percent)))
    filled = round(percent * width / 100)
    return _BAR_ON * filled + _BAR_OFF * (width - filled)


def quote(*lines: str) -> str:
    """A Telegram blockquote — a card-within-a-card for the key value."""
    return "<blockquote>" + "\n".join(lines) + "</blockquote>"


def spoiler_block(text: str) -> str:
    """Long raw text folded behind Telegram's expandable quote."""
    return f"<blockquote expandable>{text}</blockquote>"
