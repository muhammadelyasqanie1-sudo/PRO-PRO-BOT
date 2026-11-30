"""Analytics event store + admin chart commands (/stats, /chart).

Every interesting moment is recorded as one ``analytics_events`` row
(kind, meta, created_at) — cheap to insert, easy to aggregate:

    otp_delivered   meta = service name       (written by bot/otp_webhook.py)
    stars_topup     meta = stars amount       (written by bot/stars.py)
    ticket_created  meta = ticket id          (written by bot/tickets.py)

``/stats`` gives the admin a compact text overview. ``/chart users|otp|services``
renders a PNG bar chart with matplotlib; when matplotlib is not installed the
bot falls back to a unicode text chart, so the command always answers.

The store works on both engines: dialect-aware DDL and ``?`` placeholders that
the PostgreSQL adapter converts to ``$n``.
"""
from __future__ import annotations

import html
import io
import logging
from datetime import datetime, timedelta, timezone

from telegram import Update
from telegram.ext import CommandHandler, ContextTypes, filters

from .i18n import t, t_all
from .utils import get_db, is_admin

log = logging.getLogger(__name__)

_DDL = {
    "sqlite": """
CREATE TABLE IF NOT EXISTS analytics_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER,
    kind TEXT NOT NULL,
    meta TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_analytics_kind_day ON analytics_events(kind, created_at);
CREATE INDEX IF NOT EXISTS idx_analytics_user ON analytics_events(user_id);
""",
    "postgres": """
CREATE TABLE IF NOT EXISTS analytics_events (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT,
    kind TEXT NOT NULL,
    meta TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_analytics_kind_day ON analytics_events(kind, created_at);
CREATE INDEX IF NOT EXISTS idx_analytics_user ON analytics_events(user_id);
""",
}


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def _day(days: int) -> str:
    return (datetime.now(timezone.utc) - timedelta(days=max(0, days - 1))).strftime("%Y-%m-%d")


class AnalyticsStore:
    def __init__(self, db):
        self.db = db

    async def init(self) -> None:
        engine = getattr(self.db, "dialect", "sqlite")
        for statement in _DDL["postgres" if engine == "postgres" else "sqlite"].split(";"):
            statement = statement.strip()
            if statement:
                await self.db._exec(statement)

    async def log(self, user_id: int | None, kind: str, meta: str = "") -> None:
        await self.db._exec(
            "INSERT INTO analytics_events(user_id,kind,meta,created_at) VALUES(?,?,?,?)",
            (user_id, kind[:40], str(meta)[:200], _now()),
        )

    async def daily_counts(self, kind: str, days: int = 14) -> list[tuple[str, int]]:
        rows = await self.db._all(
            "SELECT substr(created_at,1,10) AS day, COUNT(*) AS n FROM analytics_events "
            "WHERE kind=? AND substr(created_at,1,10) >= ? GROUP BY day ORDER BY day",
            (kind, _day(days)),
        )
        return [(r["day"], int(r["n"])) for r in rows]

    async def top_meta(self, kind: str, days: int = 7, limit: int = 8) -> list[tuple[str, int]]:
        rows = await self.db._all(
            "SELECT meta, COUNT(*) AS n FROM analytics_events "
            "WHERE kind=? AND substr(created_at,1,10) >= ? GROUP BY meta ORDER BY n DESC LIMIT ?",
            (kind, _day(days), max(1, min(limit, 20))),
        )
        return [(r["meta"] or "-", int(r["n"])) for r in rows]

    async def count_today(self, kind: str) -> int:
        row = await self.db._one(
            "SELECT COUNT(*) AS n FROM analytics_events WHERE kind=? AND substr(created_at,1,10) = ?",
            (kind, _day(1)),
        )
        return int(row["n"]) if row else 0

    async def new_users_per_day(self, days: int = 14) -> list[tuple[str, int]]:
        rows = await self.db._all(
            "SELECT substr(joined_at,1,10) AS day, COUNT(*) AS n FROM users "
            "WHERE substr(joined_at,1,10) >= ? GROUP BY day ORDER BY day",
            (_day(days),),
        )
        return [(r["day"], int(r["n"])) for r in rows]


# ---------- chart rendering (PNG via matplotlib, unicode fallback) ----------

_BAR_COLOR = "#5c87ff"


def render_bar_png(title: str, labels: list[str], values: list[int]) -> bytes | None:
    try:
        import matplotlib

        matplotlib.use("Agg")
        import matplotlib.pyplot as plt
    except Exception:
        return None
    try:
        fig, ax = plt.subplots(figsize=(7.2, 3.6), dpi=110)
        ax.bar(range(len(values)), values, color=_BAR_COLOR)
        ax.set_xticks(range(len(labels)))
        ax.set_xticklabels(labels, rotation=45, ha="right", fontsize=8)
        ax.set_title(title)
        ax.spines["top"].set_visible(False)
        ax.spines["right"].set_visible(False)
        ax.grid(axis="y", alpha=0.25)
        fig.tight_layout()
        buf = io.BytesIO()
        fig.savefig(buf, format="png")
        plt.close(fig)
        return buf.getvalue()
    except Exception:
        return None


def render_bar_text(title: str, labels: list[str], values: list[int], width: int = 22) -> str:
    peak = max(values) if values else 0
    lines = [f"<b>{html.escape(title)}</b>"]
    for label, value in zip(labels, values):
        filled = int(round(width * value / peak)) if peak else 0
        label = html.escape(str(label))
        lines.append(f"<code>{label:<14}</code> {'█' * filled} {value}")
    return "\n".join(lines)


def fill_missing_days(series: list[tuple[str, int]], days: int) -> tuple[list[str], list[int]]:
    """Return (labels, values) covering every day of the window, zero-filled."""
    got = dict(series)
    labels: list[str] = []
    values: list[int] = []
    for offset in range(days - 1, -1, -1):
        day = (datetime.now(timezone.utc) - timedelta(days=offset)).strftime("%Y-%m-%d")
        labels.append(day[5:])  # MM-DD keeps the axis readable
        values.append(got.get(day, 0))
    return labels, values


async def stats_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    if not await is_admin(context, user.id):
        return
    db = get_db(context)
    stats = await db.stats()
    analytics: AnalyticsStore | None = context.bot_data.get("analytics")
    store = context.bot_data.get("tickets")
    otp_today = await analytics.count_today("otp_delivered") if analytics else 0
    stars_today = await analytics.count_today("stars_topup") if analytics else 0
    open_tickets = await store.count_open() if store else 0

    langs = stats.get("langs") or {}
    lang_line = ", ".join(f"{key}={value}" for key, value in list(langs.items())[:6]) or "-"
    text = (
        "📊 <b>PRO+PRO stats</b>\n"
        "━━━━━━━━━━━━━━━━━━\n"
        f"👥 Total users: <b>{stats.get('total', 0)}</b>\n"
        f"✅ Active: <b>{stats.get('active', 0)}</b> · 🚫 Banned: <b>{stats.get('banned', 0)}</b>\n"
        f"🆕 Joined today: <b>{stats.get('today', 0)}</b> · last 7d: <b>{stats.get('week', 0)}</b>\n"
        f"🎁 Referrals total: <b>{stats.get('referrals', 0)}</b>\n"
        f"🗣 Languages: {html.escape(lang_line)}\n"
        "━━━━━━━━━━━━━━━━━━\n"
        f"🔐 OTP delivered today: <b>{otp_today}</b>\n"
        f"⭐ Stars top-ups today: <b>{stars_today}</b>\n"
        f"🎫 Open tickets: <b>{open_tickets}</b>"
    )
    await update.effective_message.reply_text(text)


async def _send_chart(update: Update, context: ContextTypes.DEFAULT_TYPE, title: str, series: list[tuple[str, int]], days: int, lang: str | None) -> None:
    labels, values = fill_missing_days(series, days)
    if not any(values):
        await update.effective_message.reply_text(t(lang, "chart_no_data") if lang else t_all("chart_no_data"))
        return
    png = render_bar_png(title, labels, values)
    if png:
        await update.effective_message.reply_photo(photo=png, caption=f"<b>{html.escape(title)}</b>")
    else:
        await update.effective_message.reply_text(render_bar_text(title, labels, values))


async def chart_cmd(update: Update, context: ContextTypes.DEFAULT_TYPE) -> None:
    user = update.effective_user
    if not await is_admin(context, user.id):
        return
    db = get_db(context)
    analytics: AnalyticsStore | None = context.bot_data.get("analytics")
    lang_row = await db.get_user(user.id)
    lang = lang_row.get("lang") if lang_row else None

    kind = (context.args[0] if context.args else "users").lower().strip()
    if kind in ("users", "user", "growth"):
        series = await analytics.new_users_per_day(14) if analytics else []
        await _send_chart(update, context, "New users — last 14 days", series, 14, lang)
    elif kind in ("otp", "otps", "codes"):
        series = await analytics.daily_counts("otp_delivered", 14) if analytics else []
        await _send_chart(update, context, "OTP delivered — last 14 days", series, 14, lang)
    elif kind in ("services", "service"):
        series = await analytics.top_meta("otp_delivered", 7, 8) if analytics else []
        labels = [s[0] for s in series]
        values = [s[1] for s in series]
        if not any(values):
            await update.effective_message.reply_text(t(lang, "chart_no_data") if lang else t_all("chart_no_data"))
            return
        png = render_bar_png("OTP by service — last 7 days", labels, values)
        if png:
            await update.effective_message.reply_photo(photo=png, caption="<b>OTP by service — last 7 days</b>")
        else:
            await update.effective_message.reply_text(render_bar_text("OTP by service — last 7 days", labels, values))
    else:
        await update.effective_message.reply_text("Usage: /chart users|otp|services")


def register(app) -> None:
    private = filters.ChatType.PRIVATE
    app.add_handler(CommandHandler("stats", stats_cmd, filters=private))
    app.add_handler(CommandHandler("chart", chart_cmd, filters=private))
