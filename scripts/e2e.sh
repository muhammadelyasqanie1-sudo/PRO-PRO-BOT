#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

missing=""
for tool in cargo curl python3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    missing="$missing $tool"
  fi
done
if [ -n "$missing" ]; then
  echo "==> cannot run scripts/e2e.sh: missing$missing" >&2
  case "$missing" in
    *python3* | *curl*)
      echo "    The local health check needs curl and python3, because python3 serves the fake Telegram API." >&2
      ;;
  esac
  echo "    The admin panel smoke test needs only cargo; run it on its own with:" >&2
  echo "      cargo test --test admin_smoke" >&2
  exit 1
fi

echo "==> building release binary"
cargo build --release

echo "==> replaying admin panel callbacks against a fake Telegram API"
cargo test --test admin_smoke

BIN=./target/release/proprob
PORT="${PORT:-18099}"
API_PORT="${API_PORT:-18098}"

if [ -z "${BOT_TOKEN:-}" ] || [ "$BOT_TOKEN" = "123456:TEST" ] || [ "$BOT_TOKEN" = "123456:replace-with-token-from-BotFather" ]; then
  echo "==> BOT_TOKEN not set to a real token; the local health check talks to a fake Telegram API"
else
  echo "==> BOT_TOKEN is set; the live Telegram test is not implemented, only the local checks run"
fi

WORK=$(mktemp -d)
trap 'kill ${BOT_PID:-} ${API_PID:-} 2>/dev/null || true' EXIT

cat > "$WORK/fake_telegram_api.py" <<'PY'
import json
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

RESULTS = {
    "getMe": {"id": 1, "is_bot": True, "username": "smoke_bot"},
    "getUpdates": [],
    "getWebhookInfo": {"url": "", "has_custom_certificate": False, "pending_update_count": 0},
    "getStickerSet": {"name": "NewsEmoji", "title": "NewsEmoji", "sticker_type": "regular", "stickers": []},
}


class Handler(BaseHTTPRequestHandler):
    def do_POST(self):
        method = self.path.rstrip("/").rsplit("/", 1)[-1]
        length = int(self.headers.get("Content-Length") or 0)
        if length:
            self.rfile.read(length)
        payload = {"ok": True, "result": RESULTS.get(method, True)}
        body = json.dumps(payload).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
PY

echo "==> starting fake Telegram API on :$API_PORT"
python3 "$WORK/fake_telegram_api.py" "$API_PORT" &
API_PID=$!

for i in $(seq 1 50); do
  if curl -fsS -X POST "http://127.0.0.1:${API_PORT}/bot123456:TEST/getMe" >/dev/null 2>&1; then
    break
  fi
  sleep 0.1
done

DB="$WORK/bot.db"
export DB_PATH="$DB"
export WEB_HOST="127.0.0.1"
export WEB_PORT="$PORT"
export PORT="$PORT"
export BOT_TOKEN="123456:TEST"
export OWNER_ID="1"
export TELEGRAM_API_BASE="http://127.0.0.1:${API_PORT}"

echo "==> starting bot on :$PORT"
"$BIN" &
BOT_PID=$!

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
