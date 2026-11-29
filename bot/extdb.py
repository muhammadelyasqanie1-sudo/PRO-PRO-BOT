"""Extension storage layer: support tickets, operations events and Stars payments.

This layer runs next to the main ``bot.db.Database``: it uses the same database
file (or PostgreSQL database) with its own connection, so the core modules stay
untouched. SQLite is the default engine and needs nothing extra; PostgreSQL is
fully prepared and only needs:

    DB_ENGINE=postgres
    POSTGRES_DSN=postgresql://user:password@host:5432/dbname

``asyncpg`` is imported lazily, so a SQLite deployment never needs it installed.
All SQL is written in the portable subset both engines accept (ISO text dates,
``substr(day, 1, 10)``, ``INSERT ... ON CONFLICT``).
"""
from __future__ import annotations

import os
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Optional

SQLITE_SCHEMA = """
PRAGMA journal_mode=WAL;
PRAGMA foreign_keys=ON;

CREATE TABLE IF NOT EXISTS tickets (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL,
    subject     TEXT    NOT NULL DEFAULT '',
    status      TEXT    NOT NULL DEFAULT 'open',
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tickets_status ON tickets(status, id DESC);
CREATE INDEX IF NOT EXISTS idx_tickets_user ON tickets(user_id, id DESC);

CREATE TABLE IF NOT EXISTS ticket_messages (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    ticket_id  INTEGER NOT NULL,
    sender_id  INTEGER NOT NULL,
    is_admin   INTEGER NOT NULL DEFAULT 0,
    body       TEXT    NOT NULL,
    created_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ticket_messages_ticket ON ticket_messages(ticket_id, id);

CREATE TABLE IF NOT EXISTS ops_events (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    kind       TEXT    NOT NULL,
    value      INTEGER NOT NULL DEFAULT 1,
    day        TEXT    NOT NULL,
    created_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ops_events_kind_day ON ops_events(kind, day);

CREATE TABLE IF NOT EXISTS stars_payments (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL,
    pack_id    TEXT    NOT NULL,
    stars      INTEGER NOT NULL,
    coins      INTEGER NOT NULL,
    charge_id  TEXT    NOT NULL UNIQUE,
    created_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_stars_payments_user ON stars_payments(user_id, id DESC);
"""

POSTGRES_SCHEMA = """
CREATE TABLE IF NOT EXISTS tickets (
    id          SERIAL PRIMARY KEY,
    user_id     BIGINT  NOT NULL,
    subject     TEXT    NOT NULL DEFAULT '',
    status      TEXT    NOT NULL DEFAULT 'open',
    created_at  TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tickets_status ON tickets(status, id DESC);
CREATE INDEX IF NOT EXISTS idx_tickets_user ON tickets(user_id, id DESC);

CREATE TABLE IF NOT EXISTS ticket_messages (
    id         SERIAL PRIMARY KEY,
    ticket_id  BIGINT  NOT NULL,
    sender_id  BIGINT  NOT NULL,
    is_admin   INTEGER NOT NULL DEFAULT 0,
    body       TEXT    NOT NULL,
    created_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ticket_messages_ticket ON ticket_messages(ticket_id, id);

CREATE TABLE IF NOT EXISTS ops_events (
    id         SERIAL PRIMARY KEY,
    kind       TEXT    NOT NULL,
    value      INTEGER NOT NULL DEFAULT 1,
    day        TEXT    NOT NULL,
    created_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ops_events_kind_day ON ops_events(kind, day);

CREATE TABLE IF NOT EXISTS stars_payments (
    id         SERIAL PRIMARY KEY,
    user_id    BIGINT  NOT NULL,
    pack_id    TEXT    NOT NULL,
    stars      INTEGER NOT NULL,
    coins      INTEGER NOT NULL,
    charge_id  TEXT    NOT NULL UNIQUE,
    created_at TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_stars_payments_user ON stars_payments(user_id, id DESC);
"""


def _now() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


class ExtensionDB:
    """Dialect-aware async storage for the extension feature set."""

    def __init__(self, path: Path | str | None = None):
        engine = os.getenv("DB_ENGINE", "sqlite").strip().lower()
        if engine not in ("sqlite", "postgres"):
            raise RuntimeError("DB_ENGINE must be 'sqlite' or 'postgres'.")
        self.engine = engine
        self.path = str(path or os.getenv("DB_PATH", "data/bot.db"))
        self.dsn = os.getenv("POSTGRES_DSN", "").strip()
        self._conn: Any = None  # aiosqlite.Connection
        self._pool: Any = None  # asyncpg.Pool

    # ------------------------------------------------------------ lifecycle
    async def connect(self) -> None:
        if self.engine == "sqlite":
            import aiosqlite

            Path(self.path).parent.mkdir(parents=True, exist_ok=True)
            self._conn = await aiosqlite.connect(self.path)
            self._conn.row_factory = aiosqlite.Row
            await self._conn.executescript(SQLITE_SCHEMA)
            await self._conn.commit()
        else:
            if not self.dsn:
                raise RuntimeError("POSTGRES_DSN is required when DB_ENGINE=postgres.")
            try:
                import asyncpg  # noqa: F401  (optional dependency)
            except ImportError as exc:  # pragma: no cover
                raise RuntimeError(
                    "DB_ENGINE=postgres needs the 'asyncpg' package: pip install asyncpg"
                ) from exc
            import asyncpg

            self._pool = await asyncpg.create_pool(self.dsn, min_size=1, max_size=5)
            async with self._pool.acquire() as conn:
                await conn.execute(POSTGRES_SCHEMA)

    async def close(self) -> None:
        if self._conn is not None:
            await self._conn.close()
            self._conn = None
        if self._pool is not None:
            await self._pool.close()
            self._pool = None

    # ------------------------------------------------------------ helpers
    def _ph(self, index: int) -> str:
        return "?" if self.engine == "sqlite" else f"${index}"

    async def _all(self, sql: str, params: tuple = ()) -> list[dict[str, Any]]:
        if self.engine == "sqlite":
            assert self._conn is not None
            async with self._conn.execute(sql, params) as cur:
                rows = await cur.fetchall()
            return [dict(r) for r in rows]
        async with self._pool.acquire() as conn:
            rows = await conn.fetch(sql, *params)
        return [dict(r) for r in rows]

    async def _one(self, sql: str, params: tuple = ()) -> Optional[dict[str, Any]]:
        rows = await self._all(sql, params)
        return rows[0] if rows else None

    async def _exec(self, sql: str, params: tuple = ()) -> int:
        if self.engine == "sqlite":
            assert self._conn is not None
            cur = await self._conn.execute(sql, params)
            await self._conn.commit()
            n = cur.rowcount
            await cur.close()
            return n
        async with self._pool.acquire() as conn:
            result = await conn.execute(sql, *params)
        # asyncpg returns a status string such as 'INSERT 0 1'.
        try:
            return int(result.split()[-1])
        except (ValueError, IndexError):
            return 0

    async def _insert_returning_id(self, sql: str, params: tuple) -> int:
        if self.engine == "sqlite":
            assert self._conn is not None
            cur = await self._conn.execute(sql, params)
            await self._conn.commit()
            new_id = cur.lastrowid or 0
            await cur.close()
            return int(new_id)
        sql = sql.rstrip(";") + " RETURNING id;"
        async with self._pool.acquire() as conn:
            return int(await conn.fetchval(sql, *params))

    # ------------------------------------------------------------ tickets
    async def create_ticket(self, user_id: int, subject: str) -> int:
        now = _now()
        return await self._insert_returning_id(
            f"INSERT INTO tickets(user_id, subject, status, created_at, updated_at) "
            f"VALUES({self._ph(1)}, {self._ph(2)}, 'open', {self._ph(3)}, {self._ph(4)})",
            (user_id, subject[:120], now, now),
        )

    async def add_ticket_message(self, ticket_id: int, sender_id: int, is_admin: bool, body: str) -> int:
        now = _now()
        await self._exec(
            f"UPDATE tickets SET updated_at={self._ph(2)} WHERE id={self._ph(1)}",
            (ticket_id, now),
        )
        return await self._insert_returning_id(
            f"INSERT INTO ticket_messages(ticket_id, sender_id, is_admin, body, created_at) "
            f"VALUES({self._ph(1)}, {self._ph(2)}, {self._ph(3)}, {self._ph(4)}, {self._ph(5)})",
            (ticket_id, sender_id, 1 if is_admin else 0, body[:3500], now),
        )

    async def get_ticket(self, ticket_id: int) -> Optional[dict[str, Any]]:
        return await self._one(f"SELECT * FROM tickets WHERE id={self._ph(1)}", (ticket_id,))

    async def set_ticket_status(self, ticket_id: int, status: str) -> int:
        status = status if status in ("open", "closed") else "open"
        return await self._exec(
            f"UPDATE tickets SET status={self._ph(1)}, updated_at={self._ph(2)} WHERE id={self._ph(3)}",
            (status, _now(), ticket_id),
        )

    async def list_tickets(self, status: str = "open", limit: int = 10) -> list[dict[str, Any]]:
        limit = max(1, min(limit, 30))
        return await self._all(
            f"SELECT * FROM tickets WHERE status={self._ph(1)} ORDER BY id DESC LIMIT {limit}",
            (status,),
        )

    async def list_user_tickets(self, user_id: int, limit: int = 5) -> list[dict[str, Any]]:
        limit = max(1, min(limit, 10))
        return await self._all(
            f"SELECT * FROM tickets WHERE user_id={self._ph(1)} ORDER BY id DESC LIMIT {limit}",
            (user_id,),
        )

    async def list_ticket_messages(self, ticket_id: int, limit: int = 30) -> list[dict[str, Any]]:
        limit = max(1, min(limit, 60))
        return await self._all(
            f"SELECT * FROM ticket_messages WHERE ticket_id={self._ph(1)} ORDER BY id DESC LIMIT {limit}",
            (ticket_id,),
        )

    async def ticket_counts(self) -> dict[str, int]:
        rows = await self._all("SELECT status, COUNT(*) AS n FROM tickets GROUP BY status")
        out = {"open": 0, "closed": 0}
        for row in rows:
            out[str(row["status"])] = int(row["n"])
        return out

    # ------------------------------------------------------------ ops events
    async def log_event(self, kind: str, value: int = 1) -> None:
        now = _now()
        await self._exec(
            f"INSERT INTO ops_events(kind, value, day, created_at) "
            f"VALUES({self._ph(1)}, {self._ph(2)}, {self._ph(3)}, {self._ph(3)})",
            (kind[:40], int(value), now[:10], now),
        )

    async def event_daily(self, kind: str, days: int = 14) -> dict[str, int]:
        days = max(1, min(days, 60))
        cutoff = (datetime.now(timezone.utc).date() - timedelta(days=days - 1)).isoformat()
        rows = await self._all(
            f"SELECT substr(day, 1, 10) AS day, SUM(value) AS total FROM ops_events "
            f"WHERE kind={self._ph(1)} AND substr(day, 1, 10) >= {self._ph(2)} "
            f"GROUP BY substr(day, 1, 10)",
            (kind, cutoff),
        )
        return {str(r["day"]): int(r["total"]) for r in rows}

    async def event_total(self, kind: str, days: int = 7) -> int:
        cutoff = (datetime.now(timezone.utc).date() - timedelta(days=max(0, days - 1))).isoformat()
        row = await self._one(
            f"SELECT COALESCE(SUM(value), 0) AS total FROM ops_events "
            f"WHERE kind={self._ph(1)} AND substr(day, 1, 10) >= {self._ph(2)}",
            (kind, cutoff),
        )
        return int((row or {}).get("total") or 0)

    # ------------------------------------------------------------ Stars payments
    async def record_stars_payment(
        self, user_id: int, pack_id: str, stars: int, coins: int, charge_id: str
    ) -> bool:
        """Store a completed Stars payment. Returns False for a duplicate charge id."""
        try:
            await self._exec(
                f"INSERT INTO stars_payments(user_id, pack_id, stars, coins, charge_id, created_at) "
                f"VALUES({self._ph(1)}, {self._ph(2)}, {self._ph(3)}, {self._ph(4)}, {self._ph(5)}, {self._ph(6)})",
                (user_id, pack_id[:30], int(stars), int(coins), charge_id[:120], _now()),
            )
            return True
        except Exception:
            # SQLite raises IntegrityError on the UNIQUE charge_id; PostgreSQL a
            # unique_violation. Either way the payment was already recorded.
            return False

    async def stars_totals(self) -> dict[str, int]:
        row = await self._one(
            "SELECT COALESCE(SUM(stars), 0) AS stars, COALESCE(SUM(coins), 0) AS coins, "
            "COUNT(*) AS payments FROM stars_payments"
        )
        row = row or {}
        return {
            "stars": int(row.get("stars") or 0),
            "coins": int(row.get("coins") or 0),
            "payments": int(row.get("payments") or 0),
        }

    async def list_stars_payments(self, limit: int = 10) -> list[dict[str, Any]]:
        limit = max(1, min(limit, 30))
        return await self._all(
            f"SELECT user_id, pack_id, stars, coins, charge_id, created_at FROM stars_payments "
            f"ORDER BY id DESC LIMIT {limit}",
            (),
        )
