# Contributing to PRO-PRO-BOT

## Setup
```bash
cp .env.example .env   # set BOT_TOKEN, OWNER_ID
cargo build
cargo test
```

## Before submitting
- Run `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, `cargo build --release`.
- Never commit `.env`, tokens, API keys or `KSI_WEBHOOK_SECRET`.
- Keep PRs focused; one logical change per PR.

## Branch protection
`main` should require the `CI` workflow (fmt, clippy, test, build) to pass and
disallow force-pushes. Configure in GitHub → Settings → Branches.