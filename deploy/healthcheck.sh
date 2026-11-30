#!/usr/bin/env bash
# PRO+PRO Bot — health check (exit 0 = healthy, 1 = problem).
# Works on the VPS (systemd) and anywhere else (process + HTTP checks).
# Cron example:  * * * * * /opt/propro-bot/deploy/healthcheck.sh >/var/log/propro-health.log 2>&1
set -uo pipefail

APP_DIR="${APP_DIR:-/opt/propro-bot}"
WEB_PORT="${WEB_PORT:-8080}"
FAIL=0
note() { printf '%s\n' "$*"; }
bad()  { printf 'FAIL: %s\n' "$*"; FAIL=1; }

# 1) systemd unit (skip silently outside systemd, e.g. Railway)
if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  if systemctl is-active --quiet propro-bot.service; then
    note "systemd: propro-bot active (pid $(systemctl show -p MainPID --value propro-bot.service))"
  else
    bad "systemd: propro-bot not active"
  fi
fi

# 2) python process running
if pgrep -f "python.*-m bot" >/dev/null 2>&1; then
  note "process: bot module running"
else
  bad "process: 'python -m bot' not found"
fi

# 3) Mini App / webhook HTTP endpoint
if code=$(curl -s -o /dev/null -m 5 -w '%{http_code}' "http://127.0.0.1:${WEB_PORT}/health"); then
  if [ "$code" = "200" ]; then
    note "http: /health -> 200 on :${WEB_PORT}"
  else
    bad "http: /health -> HTTP $code on :${WEB_PORT}"
  fi
else
  bad "http: no answer from 127.0.0.1:${WEB_PORT}/health"
fi

# 4) database reachable
DB_PATH_VAL=$(grep -E '^DB_PATH=' "$APP_DIR/.env" 2>/dev/null | cut -d= -f2- || true)
DATABASE_URL_VAL=$(grep -E '^DATABASE_URL=' "$APP_DIR/.env" 2>/dev/null | cut -d= -f2- || true)
if [ -n "${DATABASE_URL_VAL:-}" ]; then
  if command -v psql >/dev/null 2>&1; then
    if psql "$DATABASE_URL_VAL" -Atqc "SELECT 1" >/dev/null 2>&1; then
      note "db: PostgreSQL reachable"
    else
      bad "db: PostgreSQL unreachable"
    fi
  else
    note "db: psql not installed; skipped PostgreSQL check"
  fi
else
  db_file="${DB_PATH_VAL:-data/bot.db}"
  case "$db_file" in /*) ;; *) db_file="$APP_DIR/$db_file" ;; esac
  if [ -f "$db_file" ]; then
    note "db: SQLite present ($(du -h "$db_file" | cut -f1))"
  else
    bad "db: SQLite file missing: $db_file"
  fi
fi

# 5) backup freshness (warn only — never fails the check by itself)
BACKUP_DIR_VAL=$(grep -E '^BACKUP_DIR=' "$APP_DIR/.env" 2>/dev/null | cut -d= -f2- || true)
bdir="${BACKUP_DIR_VAL:-data/backups}"
case "$bdir" in /*) ;; *) bdir="$APP_DIR/$bdir" ;; esac
if [ -d "$bdir" ] && [ -n "$(ls -A "$bdir" 2>/dev/null)" ]; then
  newest=$(find "$bdir" -type f -mmin -720 | head -1)
  if [ -n "$newest" ]; then
    note "backups: fresh snapshot found ($(basename "$(ls -t "$bdir" | head -1)"))"
  else
    note "backups: WARN no snapshot newer than 12h in $bdir"
  fi
else
  note "backups: WARN no backups yet in $bdir"
fi

if [ "$FAIL" -eq 0 ]; then
  note "HEALTH: OK"
  exit 0
fi
note "HEALTH: PROBLEM"
exit 1
