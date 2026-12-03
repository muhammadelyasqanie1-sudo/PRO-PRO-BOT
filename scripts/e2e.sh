#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

echo "==> building release binary"
cargo build --release

BIN=./target/release/proprob
PORT="${PORT:-18099}"

if [ -z "${BOT_TOKEN:-}" ] || [ "$BOT_TOKEN" = "123456:TEST" ] || [ "$BOT_TOKEN" = "123456:replace-with-token-from-BotFather" ]; then
  echo "==> BOT_TOKEN not set to a real token; skipping live smoke test"
  exit 0
fi
DB=$(mktemp -d)/bot.db
export DB_PATH="$DB"
export WEB_PORT="$PORT"
export PORT="$PORT"
export BOT_TOKEN="123456:TEST"
export OWNER_ID="1"

echo "==> starting bot on :$PORT"
"$BIN" &
PID=$!
trap 'kill $PID 2>/dev/null || true' EXIT

for i in $(seq 1 50); do
  if curl -fsS "http://127.0.0.1:${PORT}/health" >/dev/null 2>&1; then
    echo "==> health OK"
    curl -fsS "http://127.0.0.1:${PORT}/health"
    echo
    exit 0
  fi
  sleep 0.5
done
echo "==> health check failed" >&2
exit 1