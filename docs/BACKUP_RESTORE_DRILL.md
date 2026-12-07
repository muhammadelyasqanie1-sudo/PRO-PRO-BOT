# Backup Restore Drill

## Scope and safety

This drill validates that a SQLite snapshot created by `VACUUM INTO` can be copied to a separate database path, opened by the application, checked for integrity, and queried for representative records.

It is deliberately isolated:
- The source database is a disposable test database under the OS temporary directory.
- The snapshot is copied to a different `staging/restored.db` path.
- The restored copy is independently mutated to prove it is not the source database.
- No production database, Railway volume, Telegram token, provider credential, or live user data is used.

## Automated drill

Run:

```bash
cargo test --test backup restore_drill_recovers_snapshot_into_an_isolated_staging_database -- --exact
```

The test must verify:
1. A snapshot is created successfully.
2. The snapshot is copied to a separate staging database path.
3. The restored database opens through the same `Db::open` path used by the application.
4. SQLite `quick_check` returns `ok`.
5. A sentinel setting and seeded phone-number record survive the restore.
6. A write made only to the restored copy does not appear in the source database.
7. The source database still passes its own integrity check after the drill.

CI runs the full Rust test suite, including this test, on pull requests and pushes to `main`.

## Railway staging drill — not yet performed

The Railway account currently exposes only one environment for this project: `production`. The production service mounts the persistent volume at `/data`. Therefore, this repository change does **not** claim that a Railway staging restore has been performed.

Before a real Railway drill can be marked complete:
1. Create or provision a separate staging environment/service with its own isolated volume.
2. Obtain a backup artifact for the drill without changing the production database.
3. Transfer the artifact into the staging environment using a secure, non-public path.
4. Restore it only to the staging database path; never point staging commands at `/data/bot.db` in production.
5. Verify SQLite integrity, schema version, and representative row counts.
6. Start the staging application against the restored copy with Telegram polling and external side effects disabled, or use a dedicated test bot/token.
7. Record the backup timestamp, artifact checksum, restore duration, validation results, and operator.
8. Keep the production volume and service untouched throughout.

Do not restore a backup over the live database as part of this drill. A Railway volume restore or service rollback is a separate, potentially disruptive operation and is not covered by the automated test.
