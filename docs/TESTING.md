# Testing PRO-PRO-BOT

## Local
```bash
cargo fmt --check
cargo clippy --all-targets
cargo test
cargo build --release
```

## Smoke (requires a real bot token)
```bash
export BOT_TOKEN=... OWNER_ID=...
./scripts/e2e.sh
```

## Coverage (optional)
```bash
cargo install cargo-tarpaulin
cargo tarpaulin --out Html
```