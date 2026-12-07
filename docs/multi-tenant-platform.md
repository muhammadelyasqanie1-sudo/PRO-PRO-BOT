# Multi-tenant bot platform — implementation status

## Implemented on the feature branch

Branch: `feature/multitenant-bot-platform`

- Tenant records are keyed by the owning Telegram user.
- Customer bot identities are unique across the platform.
- BotFather tokens are encrypted at rest with AES-256-GCM (via the already locked `ring` crate).
- Customer bots can be listed without returning credential material.
- A customer can attach one OTP channel to a bot.
- Channel connection validates that the selected chat is a Telegram channel and that the registered bot is an administrator with `can_post_messages`.
- Shared phone inventory remains one global pool. A tenant assignment column and a tenant-order ledger are added for future tenant-scoped reservations.
- The existing Mini App now has a customer workspace for adding a bot and verifying its OTP channel.
- Existing administrator APIs remain protected by the platform administrator check.
- A migration keeps old inventory records and leaves their tenant assignment unset.

## Required Railway variable

Set `BOT_TOKEN_ENCRYPTION_KEY` to exactly 64 hexadecimal characters (32 random bytes). Generate it in a trusted local environment, for example:

```sh
openssl rand -hex 32
```

Keep it stable and secret. Do not commit it, paste it into chat, or put it in the Mini App. If the key is lost or changed, saved customer bot tokens cannot be decrypted. A production key rotation procedure is required before changing it.

## API endpoints

All endpoints require a valid, fresh Telegram Mini App `initData` in `X-Telegram-Init-Data`.

- `GET /api/bots` — list the authenticated customer's bots and channel status.
- `POST /api/bots/connect` — body: `{"token":"<BotFather token>"}`; calls Telegram `getMe`, encrypts the token, and registers the bot.
- `POST /api/bots/channel` — body: `{"bot_id":123,"channel":"@channel_username"}`; validates channel membership and post permission, then saves the channel.
- `GET /api/admin/tenants` — platform-owner-only inventory of all registered bots and their channel status.

The API never returns a plaintext or encrypted bot token.

## Important not-yet-complete runtime work

A bot being registered and a channel being verified is **not** the same as the customer bot being online. The database currently marks these registrations `connected_pending_runtime`. The following stages still need implementation and independent tests:

1. Multi-bot update ingress (webhook routing per bot).
2. Tenant-aware update context and user/session isolation in every bot handler.
3. Tenant-scoped order creation and atomic reservations against the shared number pool.
4. OTP correlation to the tenant order; only the matching bot's channel may receive a masked-number notification, while the actual authentication code stays with the authorized order user and is not broadcast to channel members.
5. Super Admin controls for enabling/disabling customer bots and auditing access.
6. Runtime health monitoring, webhook lifecycle, retry/idempotency, and load tests.

Do not change bot status to `online` until those runtime paths are actually working and verified. Existing main-bot behavior and existing data must remain intact during this migration.
