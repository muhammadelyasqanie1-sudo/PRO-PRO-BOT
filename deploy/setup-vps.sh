#!/usr/bin/env bash
# PRO+PRO Bot — one-shot VPS setup (Ubuntu 22.04/24.04, Debian 12).
# Usage: sudo bash deploy/setup-vps.sh
#
# Installs system packages, creates a dedicated user, clones the repository,
# builds a virtualenv, installs the Mini App systemd unit and the nginx
# reverse proxy, then starts everything. Re-run safely at any time.
set -euo pipefail

APP_DIR="${APP_DIR:-/opt/propro-bot}"
APP_USER="${APP_USER:-propro}"
REPO_URL="${REPO_URL:-https://github.com/muhammadelyasqanie1-sudo/PRO-PRO-BOT.git}"
BRANCH="${BRANCH:-main}"
WEB_PORT="${WEB_PORT:-8080}"
SERVER_NAME="${SERVER_NAME:-_}"

if [ "$(id -u)" -ne 0 ]; then
  echo "Run with sudo: sudo bash deploy/setup-vps.sh" >&2
  exit 1
fi

echo "==> [1/8] system packages"
export DEBIAN_FRONTEND=noninteractive
apt-get update -y
apt-get install -y python3 python3-venv python3-pip git nginx curl ca-certificates \
  postgresql-client postgresql-client-common jq

echo "==> [2/8] dedicated service user: $APP_USER"
if ! id "$APP_USER" &>/dev/null; then
  useradd --system --create-home --shell /usr/sbin/nologin "$APP_USER"
fi

echo "==> [3/8] clone repository ($BRANCH) into $APP_DIR"
if [ -d "$APP_DIR/.git" ]; then
  git -C "$APP_DIR" fetch --all --prune
  git -C "$APP_DIR" checkout "$BRANCH"
  git -C "$APP_DIR" pull --ff-only origin "$BRANCH"
else
  git clone --branch "$BRANCH" "$REPO_URL" "$APP_DIR"
fi
chown -R "$APP_USER":"$APP_USER" "$APP_DIR"

echo "==> [4/8] python virtualenv + dependencies"
sudo -u "$APP_USER" python3 -m venv "$APP_DIR/.venv"
sudo -u "$APP_USER" "$APP_DIR/.venv/bin/pip" install --upgrade pip
sudo -u "$APP_USER" "$APP_DIR/.venv/bin/pip" install -r "$APP_DIR/requirements.txt"

echo "==> [5/8] data directory + .env template"
install -d -o "$APP_USER" -g "$APP_USER" -m 750 "$APP_DIR/data"
if [ ! -f "$APP_DIR/.env" ]; then
  cp "$APP_DIR/.env.example" "$APP_DIR/.env"
  chown "$APP_USER":"$APP_USER" "$APP_DIR/.env"
  chmod 600 "$APP_DIR/.env"
  echo "    Created $APP_DIR/.env from .env.example"
  echo "    !! EDIT IT NOW: BOT_TOKEN, OWNER_ID, MINI_APP_URL, OTP_WEBHOOK_SECRETS"
fi

echo "==> [6/8] systemd service"
sed -e "s|__APP_DIR__|$APP_DIR|g" -e "s|__APP_USER__|$APP_USER|g" \
  "$APP_DIR/deploy/propro-bot.service" > /etc/systemd/system/propro-bot.service
systemctl daemon-reload
systemctl enable propro-bot.service

echo "==> [7/8] nginx reverse proxy (port $WEB_PORT)"
sed -e "s|__WEB_PORT__|$WEB_PORT|g" -e "s|__SERVER_NAME__|$SERVER_NAME|g" \
  "$APP_DIR/deploy/nginx-propro.conf" > /etc/nginx/sites-available/propro
[ -e /etc/nginx/sites-enabled/default ] && rm /etc/nginx/sites-enabled/default
ln -sf /etc/nginx/sites-available/propro /etc/nginx/sites-enabled/propro
nginx -t
systemctl restart nginx

echo "==> [8/8] start bot"
systemctl restart propro-bot.service
sleep 3
systemctl --no-pager --lines 20 status propro-bot.service || true
"$APP_DIR/deploy/healthcheck.sh" || true

cat <<'DONE'

Setup finished. Next steps:
  1. nano /opt/propro-bot/.env        # set BOT_TOKEN, OWNER_ID, MINI_APP_URL, OTP_WEBHOOK_SECRETS
  2. systemctl restart propro-bot
  3. Point your DNS A/AAAA record at this server, then:
       sudo apt-get install -y certbot python3-certbot-nginx
       sudo certbot --nginx -d your-domain.example
     and set MINI_APP_URL=https://your-domain.example in .env (Telegram Mini Apps need HTTPS).
  4. Optional PostgreSQL: set DATABASE_URL=postgresql://user:pass@host:5432/propro
DONE
