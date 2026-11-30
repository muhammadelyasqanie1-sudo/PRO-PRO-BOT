#!/usr/bin/env bash
# PRO+PRO Bot — zero-drama update: pull, install, restart, verify.
# Usage: sudo bash deploy/update.sh [--branch feat/production-hardening]
set -euo pipefail

APP_DIR="${APP_DIR:-/opt/propro-bot}"
BRANCH="${BRANCH:-$(git -C "$APP_DIR" rev-parse --abbrev-ref HEAD)}"
SERVICE=propro-bot.service
if [ "${1:-}" = "--branch" ] && [ -n "${2:-}" ]; then BRANCH="$2"; fi

if [ "$(id -u)" -ne 0 ]; then
  echo "Run with sudo: sudo bash deploy/update.sh" >&2
  exit 1
fi

echo "==> git pull ($BRANCH)"
git -C "$APP_DIR" fetch --all --prune
git -C "$APP_DIR" checkout "$BRANCH"
git -C "$APP_DIR" pull --ff-only origin "$BRANCH"

echo "==> pip install"
sudo -u "${APP_USER:-propro}" "$APP_DIR/.venv/bin/pip" install -q -r "$APP_DIR/requirements.txt"

echo "==> syntax sanity check"
"$APP_DIR/.venv/bin/python" -m compileall -q "$APP_DIR/bot"

echo "==> restart $SERVICE"
systemctl restart "$SERVICE"
sleep 3

echo "==> health check"
if "$APP_DIR/deploy/healthcheck.sh"; then
  echo "Update complete: $(git -C "$APP_DIR" log -1 --oneline)"
else
  echo "Health check FAILED — showing last journal lines:"
  journalctl -u "$SERVICE" -n 40 --no-pager || true
  echo "Roll back with:  git -C $APP_DIR reset --hard ORIG_HEAD && systemctl restart $SERVICE"
  exit 1
fi
