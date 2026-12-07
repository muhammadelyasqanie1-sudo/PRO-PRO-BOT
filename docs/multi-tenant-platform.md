# Multi-tenant bot platform — implementation status

## Implemented on the feature branch

Branch: `feature/multitenant-platform-rebased` (rebased from the latest `main`)

- Tenant records are keyed by the owning Telegram user.
- Customer bot identities are unique across the platform.
- BotFather tokens are encrypted at rest with AES-256-GCM (via the already locked `ring` crate).
- Customer bots can be listed without returning credential material.
- Each customer account can connect exactly one customer-owned Telegram bot.
- A customer can attach one OTP channel to that bot.
- Channel connection validates that the selected chat is a Telegram channel and that the registered bot is an administrator with `can_post_messages`.
- A per-bot polling runtime handles private `/start`, `/help`, and `/number` interactions; update offsets persist across restarts.
- Customer users and orders are stored per tenant. Shared phone inventory is reserved atomically with tenant-specific order history, preventing cross-tenant double assignment.
- Provider OTPs are routed to the bot owning the active order. The code is delivered privately to the order owner; the channel receives only a masked-number alert.
- The existing Mini App now has a dedicated My Bots tab while retaining the current catalog, inventory and sessions views.
- The platform owner has a tenant-bot overview on the existing admin dashboard.
- The customer bot polling runtime restores after process restarts using encrypted credentials and per-bot update offsets.
- The legacy main-bot OTP channel, when configured, receives a masked-number alert only; actual OTP values are not posted to the channel.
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

The current per-bot runtime supports private `/start`, `/help`, and `/number` commands, shared-stock reservation, tenant-scoped user/order records, and matching-tenant OTP delivery. A registered bot is marked `runtime_running` for this limited feature set; that does **not** mean full feature parity or production certification.

The following stages still need implementation and independent tests:

1. Full feature parity with the main bot (all menus, account tools, wallet/points, referrals, support, and customer-specific settings).
2. A richer customer Mini App workspace for each customer's orders, history, and channel settings.
3. Super Admin controls for enabling/disabling customer bots, revoking credentials, and auditing access.
4. Runtime health monitoring, automatic recovery after unexpected task failure, and scale/load tests for many simultaneous bots.
5. End-to-end tests using a real customer bot, a real Telegram channel, a test number, and a controlled provider webhook.

The channel receives only a masked-number alert. Actual authentication codes must not be broadcast to channel subscribers. Existing main-bot behavior and existing data must remain intact during this migration.
