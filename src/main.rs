use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::FutureExt;
use serde_json::Value;

use proprob::app::App;
use proprob::config::Settings;
use proprob::db::Db;
use proprob::{api, backup, buttons, emoji, i18n, keyboards, miniapp, premium, telegram};

fn storage_bytes(path: &Path) -> u64 {
    fn walk(path: &Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(path) else {
            return 0;
        };
        entries
            .flatten()
            .map(|entry| {
                let path = entry.path();
                match entry.file_type() {
                    Ok(kind) if kind.is_file() => {
                        entry.metadata().map(|metadata| metadata.len()).unwrap_or(0)
                    }
                    Ok(kind) if kind.is_dir() => walk(&path),
                    _ => 0,
                }
            })
            .sum()
    }

    let mut total = std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    if let Some(parent) = path.parent() {
        total = total.saturating_add(walk(&parent.join("backups")));
    }
    total
}

fn start_watchdog(app: Arc<App>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        let mut last_integrity = Instant::now() - Duration::from_secs(600);
        let mut last_telegram_check = Instant::now() - Duration::from_secs(600);
        let mut last_alerts: HashMap<String, Instant> = HashMap::new();

        loop {
            ticker.tick().await;
            let mut problems: Vec<(String, String)> = Vec::new();

            if let Err(error) = app.db.ping() {
                problems.push((
                    "database-ping".into(),
                    format!("PRO PRO BOT alert: database ping failed: {error}"),
                ));
            }

            if last_integrity.elapsed() >= Duration::from_secs(300) {
                last_integrity = Instant::now();
                match app.db.integrity_check() {
                    Ok(result) if result.eq_ignore_ascii_case("ok") => {}
                    Ok(result) => problems.push((
                        "database-integrity".into(),
                        format!("PRO PRO BOT alert: SQLite integrity check returned: {result}"),
                    )),
                    Err(error) => problems.push((
                        "database-integrity".into(),
                        format!("PRO PRO BOT alert: SQLite integrity check failed: {error}"),
                    )),
                }
            }

            if last_telegram_check.elapsed() >= Duration::from_secs(300) {
                last_telegram_check = Instant::now();
                if let Err(error) = app.tg.call("getMe", serde_json::json!({})).await {
                    problems.push((
                        "telegram-api".into(),
                        format!("PRO PRO BOT alert: Telegram API heartbeat failed: {error}"),
                    ));
                }
            }

            let used = storage_bytes(&app.settings.db_path);
            let limit_mb = std::env::var("DATA_VOLUME_LIMIT_MB")
                .ok()
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(450);
            let limit = limit_mb.saturating_mul(1024 * 1024);
            if used >= limit {
                problems.push((
                    "storage-capacity".into(),
                    format!(
                        "PRO PRO BOT alert: database and backup files use {:.1} MiB; configured warning threshold is {limit_mb} MiB. Review backup retention or expand the data volume.",
                        used as f64 / (1024.0 * 1024.0)
                    ),
                ));
            }

            for (key, message) in problems {
                log::error!("{message}");
                let should_send = last_alerts
                    .get(&key)
                    .map(|last| last.elapsed() >= Duration::from_secs(1800))
                    .unwrap_or(true);
                if should_send {
                    last_alerts.insert(key, Instant::now());
                    let _ = app
                        .tg
                        .send_message(&serde_json::json!(app.settings.owner_id), &message, None)
                        .await;
                }
            }
        }
    });
}

#[tokio::main]
async fn main() {
    let settings = match Settings::load() {
        Ok(settings) => settings,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    };
    let level = match settings.log_level.as_str() {
        "DEBUG" => log::LevelFilter::Debug,
        "WARN" => log::LevelFilter::Warn,
        "ERROR" => log::LevelFilter::Error,
        _ => log::LevelFilter::Info,
    };
    env_logger::Builder::from_default_env()
        .filter_level(level)
        .format_timestamp_secs()
        .init();

    let db = match Db::open(&settings.db_path) {
        Ok(db) => Arc::new(db),
        Err(message) => {
            log::error!(
                "Cannot open database {}: {message}",
                settings.db_path.display()
            );
            std::process::exit(1);
        }
    };
    match db.integrity_check() {
        Ok(verdict) if verdict.eq_ignore_ascii_case("ok") => log::info!(
            "Database integrity check: {verdict} (schema v{})",
            db.schema_version()
        ),
        Ok(verdict) => {
            log::error!("Database integrity check returned a failure: {verdict}");
            std::process::exit(1);
        }
        Err(error) => {
            log::error!("Database integrity check failed: {error}");
            std::process::exit(1);
        }
    }
    log::info!(
        "Database rows: users={} numbers={} otp={} settings={} admins={} audit={} sessions={}",
        db.count("users"),
        db.count("phone_numbers"),
        db.count("otp_messages"),
        db.count("settings"),
        db.count("admins"),
        db.count("audit_log"),
        db.count("user_sessions")
    );
    db.ensure_owner_points(settings.owner_id, 100_000);

    if let Ok(value) = serde_json::from_str::<Value>(&db.get_setting("button_customizations", "{}"))
    {
        keyboards::set_button_customizations(&value);
        i18n::apply_button_customizations(&value);
    }
    emoji::reload(&db);
    buttons::init(&db);

    let tg = match api::Tg::new_with_base(
        settings.bot_token.clone(),
        settings.telegram_api_base.clone(),
    )
    .await
    {
        Ok(tg) => tg,
        Err(message) => {
            log::error!("Cannot reach Telegram: {message}");
            std::process::exit(1);
        }
    };
    if let Err(error) = tg.set_my_commands().await {
        log::warn!("setMyCommands failed: {error}");
    }
    log::info!(
        "Started as @{} (db: {})",
        tg.username,
        settings.db_path.display()
    );

    let web_settings = settings.clone();
    let app = Arc::new(App::new(settings, db, tg.clone()));
    start_watchdog(app.clone());

    // Poll IVASMS conservatively (once per minute). Only newly staged inventory
    // generates an owner alert; publication still requires explicit approval.
    let inventory_app = app.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            match proprob::otp_api::sync_ivasms_numbers(&inventory_app).await {
                Ok(result) => {
                    let added = result.get("added").and_then(Value::as_u64).unwrap_or(0);
                    if added > 0 {
                        let groups = inventory_app.db.list_pending_provider_country_groups(200);
                        for (country, count, pending_id) in groups {
                            let message = format!(
                                "🌍 <b>{}</b>\n📥 Pending numbers: <b>{}</b>\n\nChoose whether to add this batch. If you add it, you will type the country name + emoji and service name + emoji yourself.",
                                proprob::ui::html_escape(&country), count
                            );
                            let markup = serde_json::json!({"inline_keyboard": [
                                [{"text":"➕ Add","callback_data":format!("adm:provider_country_add:{pending_id}")}],
                                [{"text":"❌ Reject","callback_data":format!("adm:provider_country_reject:{pending_id}")}]
                            ]});
                            if let Err(error) = inventory_app
                                .tg
                                .send_message(
                                    &serde_json::json!(inventory_app.settings.owner_id),
                                    &message,
                                    Some(&markup),
                                )
                                .await
                            {
                                log::warn!("Could not notify owner about pending IVASMS country batch: {error}");
                            }
                        }
                    }
                }
                Err(error) => log::warn!("IVASMS inventory sync failed: {error}"),
            }
        }
    });

    // Restore each customer-owned bot after a deployment or process restart.
    // Tokens remain encrypted at rest and are never written to logs.
    for record in app.db.tenant_bot_runtime_records() {
        let token = match proprob::secrets::decrypt_bot_token(
            &app.settings.bot_token_encryption_key,
            &record.encrypted_token,
        ) {
            Ok(token) => token,
            Err(error) => {
                log::error!(
                    "Cannot restore customer bot runtime {}: {}",
                    record.bot_record_id,
                    error
                );
                app.db.set_tenant_bot_status(record.bot_record_id, "error");
                continue;
            }
        };
        match api::Tg::new_with_base(token, app.settings.telegram_api_base.clone()).await {
            Ok(bot) if bot.id == record.telegram_bot_id => {
                proprob::tenant_runtime::start(
                    app.clone(),
                    record.bot_record_id,
                    record.tenant_id,
                    bot,
                );
            }
            Ok(_) => {
                log::error!(
                    "Customer bot identity changed for bot record {}",
                    record.bot_record_id
                );
                app.db.set_tenant_bot_status(record.bot_record_id, "error");
            }
            Err(error) => {
                log::warn!(
                    "Could not restore customer bot runtime {}: {}",
                    record.bot_record_id,
                    error
                );
                app.db.set_tenant_bot_status(record.bot_record_id, "error");
            }
        }
    }

    // Recover a legacy in-flight broadcast into the durable queue if it has
    // no queue record yet. Paused jobs remain paused until an admin resumes them.
    if let Some(job) = app.db.broadcast_job() {
        if job.paused() {
            log::info!(
                "Paused broadcast waiting at user {} ({} sent); resume it from Admin → Broadcast",
                job.cursor,
                job.sent
            );
        } else if !app.db.has_open_background_job("broadcast")
            && app
                .db
                .latest_background_job("broadcast", "failed")
                .is_none()
        {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let key = format!("broadcast-recovery:{nonce}");
            if let Err(error) = app.db.enqueue_background_job("broadcast", &key, "{}", 5) {
                log::error!("Could not recover interrupted broadcast into queue: {error}");
            } else {
                log::info!(
                    "Recovered interrupted broadcast after user {} ({} sent)",
                    job.cursor,
                    job.sent
                );
            }
        }
    }

    // One durable worker claims queued jobs, renews their lease as progress is
    // recorded, and retries panics/transient worker failures with backoff.
    let queue_app = app.clone();
    tokio::spawn(async move {
        loop {
            match queue_app.db.claim_next_background_job("primary-worker", 60) {
                Ok(Some(queued)) => {
                    if queued.kind != "broadcast" {
                        let message = format!("Unsupported background job kind: {}", queued.kind);
                        if let Err(error) = queue_app.db.retry_background_job(queued.id, &message) {
                            log::error!("Could not retry background job {}: {error}", queued.id);
                        }
                        continue;
                    }
                    let Some(broadcast) = queue_app.db.broadcast_job() else {
                        queue_app.db.complete_background_job(queued.id);
                        continue;
                    };
                    let Some(guard) = queue_app.try_begin_broadcast() else {
                        if let Err(error) = queue_app
                            .db
                            .retry_background_job(queued.id, "Broadcast worker is already busy")
                        {
                            log::error!("Could not defer broadcast job {}: {error}", queued.id);
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    };
                    let result =
                        std::panic::AssertUnwindSafe(proprob::handlers::admin::run_broadcast(
                            queue_app.clone(),
                            broadcast,
                            queued.id,
                        ))
                        .catch_unwind()
                        .await;
                    drop(guard);
                    if result.is_err() {
                        log::error!("Background broadcast job {} panicked", queued.id);
                        match queue_app
                            .db
                            .retry_background_job(queued.id, "Broadcast worker panicked")
                        {
                            Ok(status) if status == "failed" => {
                                if let Some(mut failed) = queue_app.db.broadcast_job() {
                                    failed.status = "failed".into();
                                    queue_app.db.save_broadcast_job(&failed);
                                }
                                log::error!(
                                    "Broadcast job {} exhausted its retry budget",
                                    queued.id
                                );
                            }
                            Ok(_) => {}
                            Err(error) => {
                                log::error!("Could not retry broadcast job {}: {error}", queued.id);
                            }
                        }
                    }
                }
                Ok(None) => tokio::time::sleep(Duration::from_secs(1)).await,
                Err(error) => {
                    log::error!("Background job queue claim failed: {error}");
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
    });

    let web_app = app.clone();
    tokio::spawn(async move {
        if let Err(message) = miniapp::run(web_app).await {
            log::error!("Mini App server stopped: {message}");
        }
    });
    log::info!(
        "Mini App will listen on {}:{}",
        web_settings.web_host,
        web_settings.port
    );

    let premium_app = app.clone();
    tokio::spawn(async move {
        if premium_app.db.get_setting("premium_emoji_auto", "1") == "1" {
            let added = premium::autoseed(&premium_app).await;
            log::info!(
                "Premium emoji: {added} auto-added, {} total",
                emoji::REGISTRY
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .map
                    .len()
            );
        }
    });

    // Return expired assignments to stock so the shared pool keeps flowing.
    let janitor_app = app.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(60));
        loop {
            ticker.tick().await;
            let ttl = janitor_app.db.number_ttl_minutes();
            let released = janitor_app.db.release_expired_numbers(ttl);
            if released > 0 {
                log::info!("Released {released} expired number(s) back to stock (TTL {ttl}m)");
            }
            let retention_days = janitor_app
                .db
                .get_setting("otp_retention_days", "7")
                .parse::<i64>()
                .unwrap_or(7)
                .clamp(1, 90);
            let pruned = janitor_app.db.prune_otp_messages(retention_days);
            if pruned > 0 {
                log::info!("Pruned {pruned} expired OTP record(s) (retention {retention_days}d)");
            }
        }
    });

    // Crypto deposits: settle invoices the provider reports as paid, and close
    // the ones that ran out of time. The loop is idle when no key is set.
    let crypto_app = app.clone();
    tokio::spawn(async move {
        if crypto_app.settings.crypto_api_key.trim().is_empty() {
            log::info!("Crypto top-up is disabled (CRYPTO_PAY_API_KEY is empty)");
            return;
        }
        let mut ticker = tokio::time::interval(Duration::from_secs(45));
        loop {
            ticker.tick().await;
            proprob::handlers::crypto_pay::poll_deposits(crypto_app.clone()).await;
        }
    });

    // Consistent snapshots of the database, pruned to the newest few.
    let backup_app = app.clone();
    tokio::spawn(async move {
        let dir = backup::backup_dir(&backup_app.settings.db_path);
        tokio::time::sleep(Duration::from_secs(60)).await;
        loop {
            let interval =
                Duration::from_secs(backup::interval_hours(&backup_app.db) as u64 * 3600);
            if backup::is_due(&dir, interval) {
                match backup::create(
                    &dir,
                    &backup_app.db,
                    &backup_app.settings.bot_token_encryption_key,
                ) {
                    Ok(path) => {
                        let removed = backup::rotate(&dir, backup::keep_count(&backup_app.db));
                        log::info!(
                            "Encrypted database backup written to {} ({removed} old backup(s) removed)",
                            path.display()
                        );
                    }
                    Err(err) => log::error!("Database backup failed: {err}"),
                }
            }
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });

    // Resume from the last acknowledged update so a restart does not replay
    // old messages and commands.
    let mut offset: i64 = app
        .db
        .get_setting("tg_offset", "0")
        .trim()
        .parse()
        .unwrap_or(0);
    if offset > 0 {
        log::info!("Resuming Telegram updates from offset {offset}");
    }
    loop {
        match tg.get_updates(offset).await {
            Ok(updates) => {
                for update in updates {
                    let update_id = update.get("update_id").and_then(|v| v.as_i64());
                    if let Some(id) = update_id {
                        if app.db.telegram_update_processed(tg.id, id) {
                            offset = offset.max(id.saturating_add(1));
                            app.db.set_setting("tg_offset", &offset.to_string());
                            continue;
                        }
                    }

                    // Do not acknowledge an update until its handler has completed.
                    // If it panics, keep the current offset so Telegram can redeliver it.
                    let handled =
                        std::panic::AssertUnwindSafe(telegram::handle_update(app.clone(), update))
                            .catch_unwind()
                            .await;
                    if handled.is_err() {
                        log::error!("Update handler panicked; leaving offset unchanged for retry");
                        break;
                    }

                    if let Some(id) = update_id {
                        app.db.mark_telegram_update_processed(tg.id, id);
                        offset = id.saturating_add(1);
                        app.db.set_setting("tg_offset", &offset.to_string());
                    }
                }
            }
            Err(error) => {
                log::warn!("getUpdates failed: {error}");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
    }
}
