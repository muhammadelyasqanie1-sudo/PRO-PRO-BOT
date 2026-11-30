"""Pick the storage backend: PostgreSQL when DATABASE_URL is set, else SQLite.

Both classes expose the identical public interface (verified method-for-method),
so handlers, the Mini App API and feature modules never need to know which
engine is active. Migrating a deployment means: set DATABASE_URL, restart — the
schema is created on first connect and backups switch to pg_dump automatically.
"""
from __future__ import annotations

import os
from typing import Any


def using_postgres() -> bool:
    dsn = os.getenv("DATABASE_URL", "").strip()
    return dsn.startswith(("postgres://", "postgresql://"))


async def open_database(settings: Any):
    """Return a connected Database (SQLite or PostgreSQL) for this deployment."""
    if using_postgres():
        from .db_postgres import PostgresDatabase

        db = PostgresDatabase(os.getenv("DATABASE_URL", "").strip())
    else:
        from .db import Database

        db = Database(settings.db_path)
    await db.connect()
    return db
