"""PostgreSQL storage (async, asyncpg pool). Drop-in twin of bot/db.py.

Activated automatically when DATABASE_URL (postgres:// or postgresql://) is
present (see bot/db_factory.py). Every public method of the SQLite Database
is implemented with identical semantics, so handlers and the Mini App API
never need to know which engine is running:

* SQLite ``?`` placeholders are converted to PostgreSQL ``$n`` inside the
  ``_one``/``_all``/``_exec`` helpers (and cached), so feature modules can
  keep writing db-style ``?`` SQL against either engine.
* ``INSERT OR IGNORE``  -> ``ON CONFLICT (col) DO NOTHING``
* ``INSERT OR REPLACE`` -> ``ON CONFLICT (col) DO UPDATE SET ...``
* ``INTEGER PRIMARY KEY AUTOINCREMENT`` -> ``BIGSERIAL PRIMARY KEY``
* ``COLLATE NOCASE``    -> ``lower(x) = lower($1)`` comparisons
* ``SUM(is_active = 1)``-> ``SUM(CASE WHEN is_active = 1 THEN 1 ELSE 0 END)``
* ``BEGIN IMMEDIATE``   -> ``async with conn.transaction()``
* aiosqlite.IntegrityError -> asyncpg.UniqueViolationError
"""
from __future__ import annotations

import re
from datetime import datetime, timedelta, timezone
from functools import lru_cache
from typing import Any, Optional

import asyncpg

dialect = "postgres"

SCHEMA = """
CREATE TABLE IF NOT EXISTS users (
    id          BIGINT PRIMARY KEY,
    first_name  TEXT    NOT NULL DEFAULT '',
    username    TEXT    NOT NULL DEFAULT '',
    lang        TEXT,
    referrer_id BIGINT,
    referrals   INTEGER NOT NULL DEFAULT 0,
    points      BIGINT  NOT NULL DEFAULT 0,
    is_banned   INTEGER NOT NULL DEFAULT 0,
    is_active   INTEGER NOT NULL DEFAULT 1,
    joined_at   TEXT    NOT NULL,
    last_seen   TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_users_joined ON users(joined_at);
CREATE INDEX IF NOT EXISTS idx_users_username ON users(lower(username));

CREATE TABLE IF NOT EXISTS admins (
    user_id  BIGINT PRIMARY KEY,
    added_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS channels (
    chat_id BIGINT PRIMARY KEY,
    title   TEXT NOT NULL,
    link    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS phone_numbers (
    id BIGSERIAL PRIMARY KEY,
    service TEXT NOT NULL,
    country TEXT NOT NULL,
    number TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'available',
    assigned_user_id BIGINT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_phone_numbers_status ON phone_numbers(status, service, country);
CREATE TABLE IF NOT EXISTS pending_provider_numbers (
    id BIGSERIAL PRIMARY KEY,
    number TEXT NOT NULL UNIQUE,
    country TEXT NOT NULL DEFAULT 'Unknown',
    range_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    service TEXT,
    imported_at TEXT NOT NULL,
    reviewed_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_pending_provider_status ON pending_provider_numbers(status, id DESC);
CREATE TABLE IF NOT EXISTS otp_messages (
    provider_key TEXT PRIMARY KEY,
    number TEXT NOT NULL,
    message TEXT NOT NULL,
    received_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS api_keys (
    id BIGSERIAL PRIMARY KEY,
    name TEXT NOT NULL,
    api_key TEXT NOT NULL UNIQUE,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS points_ledger (
    id BIGSERIAL PRIMARY KEY,
    user_id BIGINT NOT NULL,
    delta BIGINT NOT NULL,
    reason TEXT NOT NULL,
    actor_id BIGINT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_points_ledger_user ON points_ledger(user_id, id DESC);
"""


def _iso(dt: datetime) -> str:
    return dt.astimezone(timezone.utc).isoformat(timespec="seconds")


def _now() -> str:
    return _iso(datetime.now(timezone.utc))


def _normalize_phone_number(value: str) -> str:
    """Store international phone numbers consistently with one leading plus."""
    digits = re.sub(r"[^0-9]", "", str(value or ""))
    return "+" + digits if 7 <= len(digits) <= 20 else ""


@lru_cache(maxsize=512)
def _q(sql: str) -> str:
    """Convert SQLite-style '?' placeholders to PostgreSQL '$n'."""
    if "?" not in sql:
        return sql
    out: list[str] = []
    index = 0
    for ch in sql:
        if ch == "?":
            index += 1
            out.append(f"${index}")
        else:
            out.append(ch)
    return "".join(out)


def _rows(status: str) -> int:
    """asyncpg execute() returns e.g. 'UPDATE 3' / 'INSERT 0 1'; parse the count."""
    try:
        return int(status.rsplit(" ", 1)[-1])
    except (ValueError, AttributeError):
        return 0


class PostgresDatabase:
    """Same public surface as bot/db.py:Database, backed by asyncpg."""

    dialect = "postgres"

    def __init__(self, dsn: str):
        self.dsn = dsn.strip()
        self.pool: Optional[asyncpg.Pool] = None

    # ---------- lifecycle ----------
    async def connect(self) -> None:
        dsn = self.dsn.replace("postgres://", "postgresql://", 1)
        self.pool = await asyncpg.create_pool(dsn, min_size=1, max_size=5)
        async with self.pool.acquire() as conn:
            for statement in SCHEMA.split(";"):
                statement = statement.strip()
                if statement:
                    await conn.execute(statement)
            # Migrate databases created before points were introduced.
            columns = {
                r["column_name"]
                for r in await conn.fetch(
                    "SELECT column_name FROM information_schema.columns WHERE table_name = 'users'"
                )
            }
            if "points" not in columns:
                await conn.execute("ALTER TABLE users ADD COLUMN points BIGINT NOT NULL DEFAULT 0")
            # Migrate legacy shared provider stock into one explicit service bucket.
            await conn.execute(
                "UPDATE phone_numbers SET service='Other Services' WHERE lower(service)='any service'"
            )

    async def close(self) -> None:
        if self.pool is not None:
            await self.pool.close()
            self.pool = None

    # ---------- helpers (accept '?' placeholders for cross-engine reuse) ----------
    async def _one(self, sql: str, params: tuple = ()) -> Optional[dict[str, Any]]:
        assert self.pool is not None
        row = await self.pool.fetchrow(_q(sql), *params)
        return dict(row) if row else None

    async def _all(self, sql: str, params: tuple = ()) -> list[dict[str, Any]]:
        assert self.pool is not None
        rows = await self.pool.fetch(_q(sql), *params)
        return [dict(r) for r in rows]

    async def _exec(self, sql: str, params: tuple = ()) -> int:
        assert self.pool is not None
        status = await self.pool.execute(_q(sql), *params)
        return _rows(status)

    # ---------- users ----------
    async def get_user(self, user_id: int) -> Optional[dict[str, Any]]:
        return await self._one("SELECT * FROM users WHERE id = ?", (user_id,))

    async def find_user(self, query: str) -> Optional[dict[str, Any]]:
        query = query.strip()
        if query.lstrip("-").isdigit():
            return await self.get_user(int(query))
        return await self._one(
            "SELECT * FROM users WHERE lower(username) = lower(?)", (query.lstrip("@"),)
        )

    async def touch_user(
        self, user, referrer_id: Optional[int] = None
    ) -> tuple[dict[str, Any], bool, bool]:
        """Create the user if new, otherwise refresh name/last_seen.

        Returns (row, is_new, referral_counted).
        """
        assert self.pool is not None
        now = _now()
        name = (user.first_name or "")[:128]
        username = user.username or ""
        existing = await self.get_user(user.id)
        if existing is None:
            ref = None
            if referrer_id and referrer_id != user.id and await self.get_user(referrer_id):
                ref = referrer_id
            async with self.pool.acquire() as conn:
                async with conn.transaction():
                    await conn.execute(
                        "INSERT INTO users (id, first_name, username, referrer_id, joined_at, last_seen) "
                        "VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (id) DO NOTHING",
                        user.id, name, username, ref, now, now,
                    )
                    if ref:
                        await conn.execute(
                            "UPDATE users SET referrals = referrals + 1, points = points + 10 WHERE id = $1",
                            ref,
                        )
                        await conn.execute(
                            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) "
                            "VALUES($1,10,'referral',$2,$3)",
                            ref, user.id, now,
                        )
            return await self.get_user(user.id), True, bool(ref)  # type: ignore[return-value]

        await self._exec(
            "UPDATE users SET first_name = ?, username = ?, last_seen = ?, is_active = 1 WHERE id = ?",
            (name, username, now, user.id),
        )
        return await self.get_user(user.id), False, False  # type: ignore[return-value]

    async def set_lang(self, user_id: int, lang: str) -> None:
        await self._exec("UPDATE users SET lang = ? WHERE id = ?", (lang, user_id))

    async def set_banned(self, user_id: int, banned: bool) -> int:
        return await self._exec(
            "UPDATE users SET is_banned = ? WHERE id = ?", (1 if banned else 0, user_id)
        )

    async def set_active(self, user_id: int, active: bool) -> None:
        await self._exec("UPDATE users SET is_active = ? WHERE id = ?", (1 if active else 0, user_id))

    async def broadcast_targets(self) -> list[int]:
        rows = await self._all("SELECT id FROM users WHERE is_active = 1 AND is_banned = 0 ORDER BY id")
        return [r["id"] for r in rows]

    async def stats(self) -> dict[str, Any]:
        now = datetime.now(timezone.utc)
        today = now.strftime("%Y-%m-%d")
        week = _iso(now - timedelta(days=7))
        row = await self._one(
            "SELECT COUNT(*) AS total, "
            "COALESCE(SUM(CASE WHEN is_active = 1 THEN 1 ELSE 0 END), 0) AS active, "
            "COALESCE(SUM(CASE WHEN is_banned = 1 THEN 1 ELSE 0 END), 0) AS banned, "
            "COALESCE(SUM(CASE WHEN joined_at >= ? THEN 1 ELSE 0 END), 0) AS today, "
            "COALESCE(SUM(CASE WHEN joined_at >= ? THEN 1 ELSE 0 END), 0) AS week, "
            "COALESCE(SUM(referrals), 0) AS referrals "
            "FROM users",
            (today, week),
        )
        langs = await self._all(
            "SELECT COALESCE(lang, '-') AS lang, COUNT(*) AS n FROM users GROUP BY lang ORDER BY n DESC"
        )
        row = row or {}
        row["langs"] = {r["lang"]: r["n"] for r in langs}
        return row

    # ---------- admins ----------
    async def is_admin(self, user_id: int) -> bool:
        return await self._one("SELECT 1 FROM admins WHERE user_id = ?", (user_id,)) is not None

    async def list_admins(self) -> list[int]:
        return [r["user_id"] for r in await self._all("SELECT user_id FROM admins ORDER BY added_at")]

    async def add_admin(self, user_id: int) -> None:
        await self._exec(
            "INSERT INTO admins (user_id, added_at) VALUES (?, ?) ON CONFLICT (user_id) DO NOTHING",
            (user_id, _now()),
        )

    async def remove_admin(self, user_id: int) -> int:
        return await self._exec("DELETE FROM admins WHERE user_id = ?", (user_id,))

    # ---------- force-join channels ----------
    async def list_channels(self) -> list[dict[str, Any]]:
        return await self._all("SELECT chat_id, title, link FROM channels ORDER BY chat_id")

    async def add_channel(self, chat_id: int, title: str, link: str) -> None:
        await self._exec(
            "INSERT INTO channels (chat_id, title, link) VALUES (?, ?, ?) "
            "ON CONFLICT (chat_id) DO UPDATE SET title = EXCLUDED.title, link = EXCLUDED.link",
            (chat_id, title, link),
        )

    async def remove_channel(self, chat_id: int) -> int:
        return await self._exec("DELETE FROM channels WHERE chat_id = ?", (chat_id,))

    # ---------- manually managed phone-number inventory ----------
    async def add_phone_number(self, service: str, country: str, number: str) -> bool:
        number = _normalize_phone_number(number)
        if not service.strip() or not country.strip() or not number:
            return False
        try:
            await self._exec(
                "INSERT INTO phone_numbers(service,country,number,status,created_at) VALUES(?,?,?,'available',?)",
                (service.strip()[:40], country.strip()[:60], number, _now()),
            )
            return True
        except asyncpg.UniqueViolationError:
            return False

    async def add_phone_numbers_bulk(self, service: str, country: str, numbers: list[str]) -> tuple[int, int]:
        """Insert a batch of numbers, ignoring any number already stored.

        Returns (added, already_in_database). The UNIQUE constraint on number
        is the final protection against duplicates, including concurrent imports.
        """
        assert self.pool is not None
        added = 0
        duplicates = 0
        now = _now()
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                for raw_number in numbers:
                    number = _normalize_phone_number(raw_number)
                    if not number:
                        duplicates += 1
                        continue
                    status = await conn.execute(
                        "INSERT INTO phone_numbers(service,country,number,status,created_at) "
                        "VALUES($1,$2,$3,'available',$4) ON CONFLICT (number) DO NOTHING",
                        service, country, number, now,
                    )
                    if status.endswith(" 1"):
                        added += 1
                    else:
                        duplicates += 1
        return added, duplicates

    async def list_active_services(self) -> list[str]:
        return [v.strip() for v in (await self.get_setting("active_services")).split("\n") if v.strip()]

    async def toggle_service_active(self, service: str) -> bool:
        """Toggle a service's visibility to users; return its new active state."""
        service = service.strip()[:40]
        values = await self.list_active_services()
        match = next((v for v in values if v.casefold() == service.casefold()), None)
        if match:
            values = [v for v in values if v.casefold() != service.casefold()]
            active = False
        else:
            values.append(service)
            active = True
        await self.set_setting("active_services", "\n".join(values))
        return active

    async def list_phone_number_services(self) -> list[str]:
        rows = await self._all("SELECT DISTINCT service FROM phone_numbers ORDER BY lower(service)")
        return [str(r["service"]) for r in rows]

    async def list_available_numbers(
        self,
        service: str | None = None,
        country: str | None = None,
        services: list[str] | None = None,
    ) -> list[dict[str, Any]]:
        sql = "SELECT * FROM phone_numbers WHERE status='available'"
        params: list[Any] = []
        if services is not None:
            if not services:
                return []
            sql += " AND service = ANY($1::text[])"
            params.append(list(services))
        elif service:
            # Inventory belongs to exactly one admin-approved service. Never let a
            # shared "Any Service" bucket inflate stock for every app.
            sql += " AND service=$1"
            params.append(service)
        if country:
            sql += f" AND country=${len(params) + 1}"
            params.append(country)
        # Return all inventory pages to callers; Telegram menus paginate separately.
        sql += " ORDER BY id DESC"
        return await self._all(sql, tuple(params))

    async def add_pending_provider_numbers(self, records: list[dict[str, str]]) -> tuple[int, int]:
        """Store newly discovered provider numbers for explicit admin review."""
        assert self.pool is not None
        added = duplicates = 0
        now = _now()
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                for record in records:
                    number = _normalize_phone_number(record.get("number") or "")
                    if not number:
                        continue
                    country = (record.get("country") or "Unknown").strip()[:60] or "Unknown"
                    range_name = (record.get("range_name") or "").strip()[:120]
                    already_live = await conn.fetchval(
                        "SELECT 1 FROM phone_numbers WHERE number=$1 LIMIT 1", number[:30]
                    )
                    if already_live:
                        duplicates += 1
                        continue
                    status = await conn.execute(
                        "INSERT INTO pending_provider_numbers(number,country,range_name,status,imported_at) "
                        "VALUES($1,$2,$3,'pending',$4) ON CONFLICT (number) DO NOTHING",
                        number[:30], country, range_name, now,
                    )
                    if status.endswith(" 1"):
                        added += 1
                    else:
                        duplicates += 1
        return added, duplicates

    async def list_pending_provider_numbers(self, limit: int = 20) -> list[dict[str, Any]]:
        return await self._all(
            "SELECT * FROM pending_provider_numbers WHERE status='pending' ORDER BY id LIMIT ?",
            (max(1, min(limit, 50)),),
        )

    async def get_pending_provider_number(self, pending_id: int) -> Optional[dict[str, Any]]:
        return await self._one(
            "SELECT * FROM pending_provider_numbers WHERE id=? AND status='pending'", (pending_id,)
        )

    async def review_provider_number(self, pending_id: int, service: str) -> str:
        """Approve into the live stock or mark duplicate; never overwrites existing stock."""
        assert self.pool is not None
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                item = await conn.fetchrow(
                    "SELECT * FROM pending_provider_numbers WHERE id=$1 AND status='pending'", pending_id
                )
                if not item:
                    return "missing"
                now = _now()
                status_str = await conn.execute(
                    "INSERT INTO phone_numbers(service,country,number,status,created_at) "
                    "VALUES($1,$2,$3,'available',$4) ON CONFLICT (number) DO NOTHING",
                    service[:40], item["country"][:60], item["number"], now,
                )
                inserted = status_str.endswith(" 1")
                final = "approved" if inserted else "duplicate"
                await conn.execute(
                    "UPDATE pending_provider_numbers SET status=$1,service=$2,reviewed_at=$3 "
                    "WHERE id=$4 AND status='pending'",
                    final, service[:40], now, pending_id,
                )
                return final

    async def reject_provider_number(self, pending_id: int) -> bool:
        return await self._exec(
            "UPDATE pending_provider_numbers SET status='rejected',reviewed_at=? WHERE id=? AND status='pending'",
            (_now(), pending_id),
        ) == 1

    async def get_phone_number(self, number_id: int) -> Optional[dict[str, Any]]:
        return await self._one("SELECT * FROM phone_numbers WHERE id=?", (number_id,))

    async def assign_phone_number(self, number_id: int, user_id: int) -> bool:
        return await self._exec(
            "UPDATE phone_numbers SET status='assigned', assigned_user_id=? WHERE id=? AND status='available'",
            (user_id, number_id),
        ) == 1

    async def delete_phone_number(self, number_id: int) -> int:
        return await self._exec("DELETE FROM phone_numbers WHERE id=? AND status='available'", (number_id,))

    async def save_otp_once(self, provider_key: str, number: str, message: str, received_at: str) -> bool:
        try:
            await self._exec(
                "INSERT INTO otp_messages(provider_key,number,message,received_at) VALUES(?,?,?,?)",
                (provider_key, number, message, received_at),
            )
            return True
        except asyncpg.UniqueViolationError:
            return False

    async def assigned_users_for_number(self, number: str) -> list[int]:
        rows = await self._all(
            "SELECT assigned_user_id FROM phone_numbers WHERE number=? AND status='assigned' "
            "AND assigned_user_id IS NOT NULL",
            (number,),
        )
        return [int(r["assigned_user_id"]) for r in rows]

    # ---------- points / referrals ----------
    async def ensure_owner_points(self, owner_id: int, initial_points: int = 100000) -> None:
        """Grant the owner a one-time top-up to the configured minimum balance."""
        assert self.pool is not None
        marker = await self.get_setting("owner_initial_points_granted_v3")
        if marker == "1":
            return
        now = _now()
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                await conn.execute(
                    "INSERT INTO users(id,first_name,username,joined_at,last_seen,points) "
                    "VALUES($1,'Bot owner','',$2,$2,0) ON CONFLICT (id) DO NOTHING",
                    owner_id, now,
                )
                current_owner = await conn.fetchrow("SELECT points FROM users WHERE id = $1", owner_id)
                bonus = max(0, initial_points - int(current_owner["points"] if current_owner else 0))
                if bonus:
                    await conn.execute(
                        "UPDATE users SET points = points + $1 WHERE id = $2", bonus, owner_id
                    )
                    await conn.execute(
                        "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) "
                        "VALUES($1,$2,'owner_100000_bonus',$3,$4)",
                        owner_id, bonus, owner_id, now,
                    )
                await conn.execute(
                    "INSERT INTO settings(key,value) VALUES('owner_initial_points_granted_v3','1') "
                    "ON CONFLICT(key) DO UPDATE SET value='1'"
                )

    async def claim_daily_points(self, user_id: int, amount: int = 15) -> tuple[bool, int]:
        """Grant the daily reward once per UTC day."""
        assert self.pool is not None
        user = await self.get_user(user_id)
        if not user or user["is_banned"]:
            return False, int(user.get("points", 0)) if user else 0
        today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
        key = f"daily_points:{user_id}"
        if await self.get_setting(key) == today:
            return False, int(user.get("points", 0))
        now = _now()
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                await conn.execute(
                    "UPDATE users SET points = points + $1 WHERE id = $2", amount, user_id
                )
                await conn.execute(
                    "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) "
                    "VALUES($1,$2,'daily_bonus',$3,$4)",
                    user_id, amount, user_id, now,
                )
                await conn.execute(
                    "INSERT INTO settings(key,value) VALUES($1,$2) "
                    "ON CONFLICT(key) DO UPDATE SET value=EXCLUDED.value",
                    key, today,
                )
        updated = await self.get_user(user_id)
        return True, int(updated.get("points", 0)) if updated else amount

    async def adjust_points(self, user_id: int, delta: int, reason: str, actor_id: int | None = None) -> bool:
        """Apply a point change; negative changes cannot create a negative balance."""
        assert self.pool is not None
        if delta == 0 or abs(delta) > 1_000_000_000 or not await self.get_user(user_id):
            return False
        now = _now()
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                if delta < 0:
                    status = await conn.execute(
                        "UPDATE users SET points = points + $1 WHERE id = $2 AND points >= $3",
                        delta, user_id, -delta,
                    )
                else:
                    status = await conn.execute(
                        "UPDATE users SET points = points + $1 WHERE id = $2", delta, user_id
                    )
                changed = status.endswith(" 1")
                if changed:
                    await conn.execute(
                        "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) "
                        "VALUES($1,$2,$3,$4,$5)",
                        user_id, delta, reason[:100], actor_id, now,
                    )
        return changed

    async def transfer_points(self, sender_id: int, recipient_id: int, amount: int) -> bool:
        """Atomic user-to-user transfer; both ledger rows commit together."""
        if sender_id == recipient_id or amount <= 0 or amount > 1_000_000_000:
            return False
        assert self.pool is not None
        sender = await self.get_user(sender_id)
        recipient = await self.get_user(recipient_id)
        if not sender or not recipient or sender["is_banned"] or recipient["is_banned"]:
            return False
        now = _now()
        async with self.pool.acquire() as conn:
            async with conn.transaction():
                status = await conn.execute(
                    "UPDATE users SET points = points - $1 WHERE id = $2 AND points >= $1",
                    amount, sender_id,
                )
                if not status.endswith(" 1"):
                    # Insufficient balance: the empty transaction commits no changes.
                    return False
                await conn.execute(
                    "UPDATE users SET points = points + $1 WHERE id = $2", amount, recipient_id
                )
                await conn.execute(
                    "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) "
                    "VALUES($1,$2,$3,$4,$5)",
                    sender_id, -amount, f"transfer_to:{recipient_id}", recipient_id, now,
                )
                await conn.execute(
                    "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) "
                    "VALUES($1,$2,$3,$4,$5)",
                    recipient_id, amount, f"transfer_from:{sender_id}", sender_id, now,
                )
            return True

    async def points_history(self, user_id: int, limit: int = 10) -> list[dict[str, Any]]:
        return await self._all(
            "SELECT delta,reason,actor_id,created_at FROM points_ledger WHERE user_id=? ORDER BY id DESC LIMIT ?",
            (user_id, max(1, min(limit, 50))),
        )

    # ---------- API key management ----------
    async def list_api_keys(self) -> list[dict[str, Any]]:
        return await self._all("SELECT id,name,active,created_at FROM api_keys ORDER BY id")

    async def list_active_api_keys(self) -> list[dict[str, Any]]:
        return await self._all("SELECT id,name,api_key,active FROM api_keys WHERE active=1 ORDER BY id")

    async def add_api_key(self, name: str, api_key: str) -> bool:
        try:
            await self._exec(
                "INSERT INTO api_keys(name,api_key,active,created_at) VALUES(?,?,1,?)",
                (name[:60], api_key.strip(), _now()),
            )
            return True
        except asyncpg.UniqueViolationError:
            return False

    async def toggle_api_key(self, key_id: int) -> int:
        return await self._exec(
            "UPDATE api_keys SET active=CASE active WHEN 1 THEN 0 ELSE 1 END WHERE id=?", (key_id,)
        )

    async def delete_api_key(self, key_id: int) -> int:
        return await self._exec("DELETE FROM api_keys WHERE id=?", (key_id,))

    # ---------- key/value settings ----------
    async def get_setting(self, key: str, default: str = "") -> str:
        row = await self._one("SELECT value FROM settings WHERE key = ?", (key,))
        return row["value"] if row else default

    async def set_setting(self, key: str, value: str) -> None:
        await self._exec(
            "INSERT INTO settings (key, value) VALUES (?, ?) "
            "ON CONFLICT(key) DO UPDATE SET value = EXCLUDED.value",
            (key, value),
        )
