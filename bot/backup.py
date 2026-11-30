"""Automatic database backups with retention and an optional upload hook.

SQLite: uses the sqlite3 backup API through ``asyncio.to_thread`` so the
snapshot is consistent even while the bot writes (WAL mode is respected).
PostgreSQL (DATABASE_URL set): shells out to ``pg_dump``.

Env vars:
    BACKUP_DIR              destination folder (default data/backups)
    BACKUP_INTERVAL_MINUTES schedule (0 = only on-demand /backup)
    BACKUP_KEEP             snapshots to keep per run (default 14)
    BACKUP_UPLOAD_CMD       optional shell command run after every backup;
                            ``{file}`` is replaced with the snapshot path,
                            e.g. ``rclone copy {file} remote:propro-backups``
"""
from __future__ import annotations

import asyncio
import logging
import os
import sqlite3
import subprocess
from datetime import datetime, timezone
from pathlib import Path

log = logging.getLogger(__name__)


class BackupService:
    def __init__(self, db) -> None:
        self.db = db
        try:
            self.interval_min = max(0, int(os.getenv("BACKUP_INTERVAL_MINUTES", "360") or 0))
        except ValueError:
            self.interval_min = 360
        try:
            self.keep = max(1, int(os.getenv("BACKUP_KEEP", "14") or 14))
        except ValueError:
            self.keep = 14
        self.dir = Path(os.getenv("BACKUP_DIR", "data/backups"))
        self.upload_cmd = os.getenv("BACKUP_UPLOAD_CMD", "").strip()
        self._task: asyncio.Task | None = None

    async def start(self) -> None:
        self.dir.mkdir(parents=True, exist_ok=True)
        if self.interval_min > 0:
            self._task = asyncio.create_task(self._loop(), name="propro-backup-loop")
            log.info("automatic backups every %s min into %s", self.interval_min, self.dir)
        else:
            log.info("backups are on-demand only (BACKUP_INTERVAL_MINUTES=0)")

    async def stop(self) -> None:
        if self._task is not None:
            self._task.cancel()
            try:
                await self._task
            except asyncio.CancelledError:
                pass
            self._task = None

    async def run_once(self) -> Path:
        """Create one snapshot and prune old ones; returns the snapshot path."""
        self.dir.mkdir(parents=True, exist_ok=True)
        stamp = datetime.now(timezone.utc).strftime("%Y%m%d-%H%M%S")
        dsn = os.getenv("DATABASE_URL", "").strip()
        if dsn.startswith(("postgres://", "postgresql://")):
            target = self.dir / f"pg-{stamp}.sql"
            tmp = self.dir / f".pg-{stamp}.sql.tmp"
            dsn = "postgresql://" + dsn.split("://", 1)[1] if dsn.startswith("postgres://") else dsn
            proc = await asyncio.create_subprocess_exec(
                "pg_dump", "--no-owner", "--no-privileges", "--file", str(tmp), dsn,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
            )
            _, err = await proc.communicate()
            if proc.returncode != 0:
                tmp.unlink(missing_ok=True)
                raise RuntimeError("pg_dump failed: " + err.decode(errors="replace")[:300])
            tmp.replace(target)
        else:
            target = self.dir / f"sqlite-{stamp}.db"
            src_path = str(getattr(self.db, "path", "data/bot.db"))

            def _copy() -> None:
                src = sqlite3.connect(src_path)
                dst = sqlite3.connect(str(target))
                try:
                    with dst:
                        src.backup(dst)
                finally:
                    src.close()
                    dst.close()

            await asyncio.to_thread(_copy)
        self._prune()
        if self.upload_cmd:
            asyncio.create_task(self._upload(target), name="propro-backup-upload")
        return target

    def _prune(self) -> None:
        files = [p for p in self.dir.iterdir() if p.suffix in (".db", ".sql") and not p.name.startswith(".")]
        files.sort(key=lambda p: p.stat().st_mtime, reverse=True)
        for old in files[self.keep:]:
            try:
                old.unlink()
            except OSError:
                pass

    async def _upload(self, target: Path) -> None:
        cmd = self.upload_cmd.replace("{file}", str(target))
        try:
            proc = await asyncio.create_subprocess_shell(
                cmd, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.PIPE
            )
            _, err = await asyncio.wait_for(proc.communicate(), timeout=300)
            if proc.returncode != 0:
                log.warning("backup upload failed (%s): %s", proc.returncode, err.decode(errors="replace")[:200])
            else:
                log.info("backup uploaded: %s", target.name, extra={"path": target.name})
        except (asyncio.TimeoutError, OSError) as exc:
            log.warning("backup upload error: %s", type(exc).__name__)

    async def _loop(self) -> None:
        await asyncio.sleep(45)  # do not slow down startup
        while True:
            try:
                path = await self.run_once()
                log.info("backup created: %s (%s bytes)", path.name, path.stat().st_size)
            except asyncio.CancelledError:
                raise
            except Exception:
                log.exception("automatic backup failed")
            await asyncio.sleep(self.interval_min * 60)
