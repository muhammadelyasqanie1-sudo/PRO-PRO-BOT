# Customer bot live end-to-end verification

This runbook is for a dedicated test tenant only. Do not use a personal number, a production OTP order, or a real customer's chat as test data.

## Required isolated test setup

- A dedicated Telegram test bot token (TENANT_BOT_TOKEN).
- A dedicated private test channel (TENANT_CHANNEL_ID) where the test bot is an administrator with permission to post.
- A controlled Telegram test user (TENANT_TEST_USER_ID) who can receive test messages.
- A provider sandbox/test number (TENANT_TEST_NUMBER) and a provider-generated test OTP event.
- The deployed app base URL and its existing webhook configuration. Never paste secrets into issues or logs.

## A. Telegram bot and channel

1. Connect the test bot through Mini App → My bots.
2. Create a private test channel and add that bot as an administrator with post permission.
3. Connect the channel in Mini App.
4. Send /start to the customer bot and confirm its welcome text and configured main menu.
5. In Mini App → My bots, add and edit menus/submenus; add, remove, reorder, enable/disable buttons; set English/Dari labels; and test the safe actions (get numbers, help, orders, submenu, custom text, HTTPS link).
6. Save, send /start again, and confirm the customer bot renders the saved menu tree and each action works. Confirm /orders only shows the requesting user's own tenant orders.
6. Confirm a second tenant cannot see or edit this tenant's bot or menu.

## B. Number reservation and concurrency

1. Import one dedicated provider sandbox number for a test service/country.
2. Have multiple controlled test accounts request that same number at nearly the same time.
3. Confirm exactly one account receives it, exactly one active tenant order is created, and no second account receives the same number.
4. Run the deterministic 64-worker database race test with cargo test --test tenant_concurrency.

## C. Real provider OTP delivery

1. Configure the provider's official sandbox webhook to call POST /webhooks/ksiiprn.
2. Configure KSI_WEBHOOK_SECRET on the app and the identical signing secret in the provider dashboard. The request must include X-KSIIPRNTECHNOLOGY-Signature: sha256=<hex HMAC-SHA256 of the exact raw request body>.
3. Place a provider-generated test SMS on the reserved test number. Do not fabricate an OTP payload for this live-provider check.
4. Confirm the test user receives the OTP privately from the customer bot.
5. Confirm the test channel receives only a masked number (middle digits hidden) and never receives the OTP code or raw message.
6. Ask the provider to retry the same event ID. Confirm it is acknowledged as a duplicate and is not delivered twice.
7. Temporarily disable the test bot, have the provider retry the same event, then re-enable the bot and retry again. Confirm the disabled route returns a retryable response and the event can be delivered after restoration.

## D. Lifecycle actions

- Disable: new customer-bot updates must not be processed and OTP routing must not use the disabled bot.
- Enable: the stored token must be decrypted only in memory, verified with Telegram getMe, and the polling runtime must return to running.
- Revoke: the encrypted token is cleared, the channel is marked revoked, active tenant orders are cancelled, assigned numbers return to shared stock, and the bot no longer appears in runtime restoration.

## Acceptance record

Record each check as PASS / FAIL / BLOCKED with timestamp, tenant test bot username, and a redacted event ID. Never record bot tokens, webhook secrets, OTP codes, or full phone numbers.

**Current status:** deterministic database tests are added to CI. Live Telegram and provider sandbox execution is BLOCKED until a dedicated test bot, channel, test user, and provider-generated sandbox event are available.
