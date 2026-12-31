//! SQLite storage. One shared connection used by the bot and the Mini App.
use std::path::Path;
use std::sync::{Arc, Mutex};

use chrono::{Duration, SecondsFormat, Utc};
use rusqlite::{params, params_from_iter, Connection, OptionalExtension, Row};
use serde_json::{json, Value};

const OWNER_POINTS_GRANT_KEY: &str = concat!("owner_initial_points_granted", "_v3");

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS users (
    id          INTEGER PRIMARY KEY,
    first_name  TEXT    NOT NULL DEFAULT '',
    username    TEXT    NOT NULL DEFAULT '',
    lang        TEXT,
    referrer_id INTEGER,
    referrals   INTEGER NOT NULL DEFAULT 0,
    points      INTEGER NOT NULL DEFAULT 0,
    is_banned   INTEGER NOT NULL DEFAULT 0,
    is_active   INTEGER NOT NULL DEFAULT 1,
    joined_at   TEXT    NOT NULL,
    last_seen   TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_users_joined ON users(joined_at);
CREATE INDEX IF NOT EXISTS idx_users_username ON users(username COLLATE NOCASE);

CREATE TABLE IF NOT EXISTS admins (
    user_id  INTEGER PRIMARY KEY,
    added_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS channels (
    chat_id INTEGER PRIMARY KEY,
    title   TEXT NOT NULL,
    link    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
-- Tracks which schema migrations already ran, so future upgrades can be
-- applied in order instead of guessing from column existence alone.
CREATE TABLE IF NOT EXISTS schema_version (
    version    INTEGER PRIMARY KEY,
    applied_at TEXT    NOT NULL
);
CREATE TABLE IF NOT EXISTS operation_idempotency (
    user_id INTEGER NOT NULL,
    operation TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    request_hash TEXT NOT NULL,
    response_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY(user_id, operation, idempotency_key)
);
CREATE TABLE IF NOT EXISTS telegram_update_cursors (
    bot_id         INTEGER PRIMARY KEY,
    last_update_id INTEGER NOT NULL,
    updated_at     TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS user_sessions (
    user_id    INTEGER PRIMARY KEY,
    data       TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS audit_log (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    actor_id   INTEGER NOT NULL,
    action     TEXT NOT NULL,
    detail     TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_log_actor ON audit_log(actor_id, id DESC);
-- The single in-flight broadcast, kept so a paused or interrupted send can be
-- resumed from the last delivered user id instead of starting over.
CREATE TABLE IF NOT EXISTS broadcast_job (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    status     TEXT    NOT NULL,
    src_chat   INTEGER NOT NULL,
    src_msg    INTEGER NOT NULL,
    admin_chat INTEGER NOT NULL,
    cursor     INTEGER NOT NULL DEFAULT 0,
    sent       INTEGER NOT NULL DEFAULT 0,
    blocked    INTEGER NOT NULL DEFAULT 0,
    failed     INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT    NOT NULL
);
-- Durable generic queue for long-running and retryable background work.
CREATE TABLE IF NOT EXISTS background_jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    idempotency_key TEXT NOT NULL,
    payload_json TEXT NOT NULL DEFAULT '{}',
    attempts INTEGER NOT NULL DEFAULT 0,
    max_attempts INTEGER NOT NULL DEFAULT 5,
    progress_current INTEGER NOT NULL DEFAULT 0,
    progress_total INTEGER NOT NULL DEFAULT 0,
    progress_message TEXT NOT NULL DEFAULT '',
    last_error TEXT NOT NULL DEFAULT '',
    available_at TEXT NOT NULL,
    locked_at TEXT,
    worker_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    finished_at TEXT,
    UNIQUE(kind, idempotency_key)
);
CREATE INDEX IF NOT EXISTS idx_background_jobs_ready
    ON background_jobs(status, available_at, id);
CREATE INDEX IF NOT EXISTS idx_background_jobs_lease
    ON background_jobs(status, locked_at);
CREATE TABLE IF NOT EXISTS phone_numbers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    service TEXT NOT NULL,
    country TEXT NOT NULL,
    number TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL DEFAULT 'available',
    assigned_user_id INTEGER,
    assigned_tenant_id INTEGER,
    assigned_at TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_phone_numbers_status ON phone_numbers(status, service, country);
CREATE TABLE IF NOT EXISTS pending_provider_numbers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    number TEXT NOT NULL UNIQUE,
    country TEXT NOT NULL DEFAULT 'Unknown',
    range_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    service TEXT,
    imported_at TEXT NOT NULL,
    reviewed_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_pending_provider_status ON pending_provider_numbers(status, id DESC);
-- Customer-owned bot identities are stored separately from shared inventory.
-- Bot tokens are encrypted by src/secrets.rs before they reach this table.
CREATE TABLE IF NOT EXISTS tenants (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    owner_user_id INTEGER NOT NULL UNIQUE,
    display_name TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tenants_status ON tenants(status, id);

CREATE TABLE IF NOT EXISTS tenant_bots (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id INTEGER NOT NULL UNIQUE REFERENCES tenants(id) ON DELETE CASCADE,
    telegram_bot_id INTEGER NOT NULL UNIQUE,
    username TEXT NOT NULL,
    encrypted_token TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'connected_pending_runtime',
    menu_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL,
    last_verified_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_tenant_bots_tenant ON tenant_bots(tenant_id, id);

CREATE TABLE IF NOT EXISTS tenant_channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_bot_id INTEGER NOT NULL UNIQUE REFERENCES tenant_bots(id) ON DELETE CASCADE,
    chat_id INTEGER NOT NULL UNIQUE,
    title TEXT NOT NULL,
    invite_link TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'verified',
    verified_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tenant_bot_runtime (
    tenant_bot_id INTEGER PRIMARY KEY REFERENCES tenant_bots(id) ON DELETE CASCADE,
    update_offset INTEGER NOT NULL DEFAULT 0,
    last_seen_at TEXT,
    last_error TEXT
);

-- Tenant user and order ownership is explicit even though phone inventory is shared.
CREATE TABLE IF NOT EXISTS tenant_users (
    tenant_id INTEGER NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    telegram_user_id INTEGER NOT NULL,
    first_name TEXT NOT NULL DEFAULT '',
    username TEXT NOT NULL DEFAULT '',
    is_banned INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    PRIMARY KEY(tenant_id, telegram_user_id)
);
CREATE INDEX IF NOT EXISTS idx_tenant_users_user ON tenant_users(telegram_user_id);

CREATE TABLE IF NOT EXISTS tenant_orders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tenant_id INTEGER NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    telegram_user_id INTEGER NOT NULL,
    phone_number_id INTEGER NOT NULL REFERENCES phone_numbers(id),
    status TEXT NOT NULL DEFAULT 'active',
    created_at TEXT NOT NULL,
    completed_at TEXT
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_tenant_orders_active_number ON tenant_orders(phone_number_id) WHERE status='active';
CREATE INDEX IF NOT EXISTS idx_tenant_orders_tenant ON tenant_orders(tenant_id, status, id DESC);

CREATE TABLE IF NOT EXISTS otp_messages (
    provider_key TEXT PRIMARY KEY,
    number TEXT NOT NULL,
    message TEXT NOT NULL,
    received_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_otp_messages_received_at ON otp_messages(received_at);
CREATE TABLE IF NOT EXISTS api_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    api_key TEXT NOT NULL UNIQUE,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS points_ledger (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL,
    delta INTEGER NOT NULL,
    reason TEXT NOT NULL,
    actor_id INTEGER,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_points_ledger_user ON points_ledger(user_id, id DESC);
-- Crypto deposit invoices. One row is one payable address, credited at most once.
CREATE TABLE IF NOT EXISTS crypto_invoices (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id             INTEGER NOT NULL,
    reference           TEXT    NOT NULL UNIQUE,
    provider_payment_id TEXT    NOT NULL DEFAULT '',
    price_cents         INTEGER NOT NULL,
    pay_currency        TEXT    NOT NULL,
    pay_address         TEXT    NOT NULL DEFAULT '',
    pay_amount          TEXT    NOT NULL DEFAULT '',
    status              TEXT    NOT NULL DEFAULT 'waiting'
        CHECK (status IN ('waiting','confirming','credited','expired','failed','underpaid','held')),
    credited_points     INTEGER NOT NULL DEFAULT 0,
    created_at          TEXT    NOT NULL,
    updated_at          TEXT    NOT NULL,
    expires_at          TEXT    NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_crypto_invoices_provider
    ON crypto_invoices(provider_payment_id) WHERE provider_payment_id <> '';
CREATE INDEX IF NOT EXISTS idx_crypto_invoices_user ON crypto_invoices(user_id, id DESC);
CREATE INDEX IF NOT EXISTS idx_crypto_invoices_status ON crypto_invoices(status, id);
"#;

pub fn now_iso() -> String {
    // Keep the same "+00:00" shape the previous implementation stored.
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, false)
}

pub fn normalize_phone_number(value: &str) -> String {
    let digits: String = value.chars().filter(|c| c.is_ascii_digit()).collect();
    if (7..=20).contains(&digits.len()) {
        format!("+{digits}")
    } else {
        String::new()
    }
}

pub fn digits(value: &str) -> String {
    value.chars().filter(|c| c.is_ascii_digit()).collect()
}

#[derive(Clone, Debug, Default)]
pub struct User {
    pub id: i64,
    pub first_name: String,
    pub username: String,
    pub lang: Option<String>,
    pub referrer_id: Option<i64>,
    pub referrals: i64,
    pub points: i64,
    pub is_banned: bool,
    pub is_active: bool,
    pub joined_at: String,
    pub last_seen: String,
}

fn user_from_row(r: &Row) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get("id")?,
        first_name: r
            .get::<_, Option<String>>("first_name")?
            .unwrap_or_default(),
        username: r.get::<_, Option<String>>("username")?.unwrap_or_default(),
        lang: r.get("lang").ok().flatten(),
        referrer_id: r.get("referrer_id").ok().flatten(),
        referrals: r.get::<_, Option<i64>>("referrals")?.unwrap_or(0),
        points: r.get::<_, Option<i64>>("points")?.unwrap_or(0),
        is_banned: r.get::<_, Option<i64>>("is_banned")?.unwrap_or(0) != 0,
        is_active: r.get::<_, Option<i64>>("is_active")?.unwrap_or(1) != 0,
        joined_at: r.get::<_, Option<String>>("joined_at")?.unwrap_or_default(),
        last_seen: r.get::<_, Option<String>>("last_seen")?.unwrap_or_default(),
    })
}

#[derive(Clone, Debug, Default)]
pub struct PhoneNumber {
    pub id: i64,
    pub service: String,
    pub country: String,
    pub number: String,
    pub status: String,
    pub assigned_user_id: Option<i64>,
    pub assigned_at: Option<String>,
    pub created_at: String,
}

fn phone_from_row(r: &Row) -> rusqlite::Result<PhoneNumber> {
    Ok(PhoneNumber {
        id: r.get("id")?,
        service: r.get("service")?,
        country: r.get("country")?,
        number: r.get("number")?,
        status: r.get("status")?,
        assigned_user_id: r.get("assigned_user_id").ok().flatten(),
        assigned_at: r.get("assigned_at").ok().flatten(),
        created_at: r
            .get::<_, Option<String>>("created_at")?
            .unwrap_or_default(),
    })
}

#[derive(Clone, Debug, Default)]
pub struct PendingNumber {
    pub id: i64,
    pub number: String,
    pub country: String,
    pub range_name: String,
    pub status: String,
    pub service: Option<String>,
    pub imported_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct Channel {
    pub chat_id: i64,
    pub title: String,
    pub link: String,
}

#[derive(Clone, Debug, Default)]
pub struct ApiKeyRow {
    pub id: i64,
    pub name: String,
    pub api_key: String,
    pub active: bool,
    pub created_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct LedgerEntry {
    pub delta: i64,
    pub reason: String,
    pub actor_id: Option<i64>,
    pub created_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct CryptoInvoice {
    pub id: i64,
    pub user_id: i64,
    pub reference: String,
    pub provider_payment_id: String,
    pub price_cents: i64,
    pub pay_currency: String,
    pub pay_address: String,
    pub pay_amount: String,
    pub status: String,
    pub credited_points: i64,
    pub created_at: String,
    pub expires_at: String,
}

fn crypto_invoice_from_row(r: &Row) -> rusqlite::Result<CryptoInvoice> {
    Ok(CryptoInvoice {
        id: r.get("id")?,
        user_id: r.get("user_id")?,
        reference: r.get("reference")?,
        provider_payment_id: r
            .get::<_, Option<String>>("provider_payment_id")?
            .unwrap_or_default(),
        price_cents: r.get("price_cents")?,
        pay_currency: r.get("pay_currency")?,
        pay_address: r
            .get::<_, Option<String>>("pay_address")?
            .unwrap_or_default(),
        pay_amount: r
            .get::<_, Option<String>>("pay_amount")?
            .unwrap_or_default(),
        status: r.get("status")?,
        credited_points: r.get::<_, Option<i64>>("credited_points")?.unwrap_or(0),
        created_at: r.get("created_at")?,
        expires_at: r.get("expires_at")?,
    })
}

#[derive(Clone, Debug, Default)]
pub struct AuditEntry {
    pub actor_id: i64,
    pub action: String,
    pub detail: String,
    pub created_at: String,
}

/// A broadcast that is running or paused. `cursor` is the last user id that was
/// handled, so resuming continues with the next one.
#[derive(Clone, Debug)]
pub struct BroadcastJob {
    pub status: String,
    pub src_chat: i64,
    pub src_msg: i64,
    pub admin_chat: i64,
    pub cursor: i64,
    pub sent: i64,
    pub blocked: i64,
    pub failed: i64,
}

impl BroadcastJob {
    pub fn new(src_chat: i64, src_msg: i64, admin_chat: i64) -> Self {
        BroadcastJob {
            status: Db::BROADCAST_RUNNING.to_string(),
            src_chat,
            src_msg,
            admin_chat,
            cursor: 0,
            sent: 0,
            blocked: 0,
            failed: 0,
        }
    }

    pub fn paused(&self) -> bool {
        self.status == Db::BROADCAST_PAUSED
    }
}

#[derive(Clone, Debug, Default)]
pub struct BackgroundJob {
    pub id: i64,
    pub kind: String,
    pub status: String,
    pub idempotency_key: String,
    pub payload_json: String,
    pub attempts: i64,
    pub max_attempts: i64,
    pub progress_current: i64,
    pub progress_total: i64,
    pub progress_message: String,
    pub last_error: String,
    pub available_at: String,
    pub locked_at: Option<String>,
    pub worker_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub finished_at: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct TenantBotRuntimeRecord {
    pub bot_record_id: i64,
    pub tenant_id: i64,
    pub telegram_bot_id: i64,
    pub encrypted_token: String,
}

#[derive(Clone, Debug, Default)]
pub struct TenantOtpRoute {
    pub telegram_user_id: i64,
    pub telegram_bot_id: i64,
    pub encrypted_token: String,
    pub channel_id: Option<i64>,
    pub service: String,
    pub country: String,
    pub number: String,
}

#[derive(Clone, Debug, Default)]
pub struct OtpMessage {
    pub number: String,
    pub message: String,
    pub received_at: String,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub total: i64,
    pub active: i64,
    pub banned: i64,
    pub today: i64,
    pub week: i64,
    pub referrals: i64,
    pub langs: Vec<(String, i64)>,
}

pub struct Db {
    conn: Mutex<Connection>,
}

pub type SharedDb = Arc<Db>;

/// True when `table` already has `column`. A failed probe assumes the column
/// exists so a migration never tries to add it twice.
fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut statement = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|error| format!("Cannot inspect {table}.{column}: {error}"))?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| format!("Cannot inspect {table}.{column}: {error}"))?;
    for result in columns {
        if result.map_err(|error| format!("Cannot inspect {table}.{column}: {error}"))? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")
            .map_err(|e| format!("Cannot configure SQLite: {e}"))?;

        // Keep schema creation, legacy migrations and version stamping atomic.
        let tx = conn
            .transaction()
            .map_err(|e| format!("Cannot begin database migration: {e}"))?;
        tx.execute_batch(SCHEMA)
            .map_err(|e| format!("Cannot create database schema: {e}"))?;

        if !column_exists(&tx, "users", "points")? {
            tx.execute(
                "ALTER TABLE users ADD COLUMN points INTEGER NOT NULL DEFAULT 0",
                [],
            )
            .map_err(|e| format!("Cannot migrate users.points: {e}"))?;
        }
        if !column_exists(&tx, "tenant_bots", "menu_json")? {
            tx.execute(
                "ALTER TABLE tenant_bots ADD COLUMN menu_json TEXT NOT NULL DEFAULT '{}'",
                [],
            )
            .map_err(|e| format!("Cannot migrate tenant_bots.menu_json: {e}"))?;
        }
        if !column_exists(&tx, "phone_numbers", "assigned_tenant_id")? {
            tx.execute(
                "ALTER TABLE phone_numbers ADD COLUMN assigned_tenant_id INTEGER",
                [],
            )
            .map_err(|e| format!("Cannot migrate phone_numbers.assigned_tenant_id: {e}"))?;
        }
        tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_phone_numbers_tenant_assignment ON phone_numbers(assigned_tenant_id, status)",
            [],
        )
        .map_err(|e| format!("Cannot create tenant assignment index: {e}"))?;

        if !column_exists(&tx, "phone_numbers", "assigned_at")? {
            tx.execute("ALTER TABLE phone_numbers ADD COLUMN assigned_at TEXT", [])
                .map_err(|e| format!("Cannot migrate phone_numbers.assigned_at: {e}"))?;
        }
        tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_phone_numbers_assigned \
             ON phone_numbers(status, assigned_at)",
            [],
        )
        .map_err(|e| format!("Cannot create assignment timestamp index: {e}"))?;
        tx.execute(
            "UPDATE phone_numbers SET service='Other Services' WHERE lower(service)='any service'",
            [],
        )
        .map_err(|e| format!("Cannot normalize legacy service names: {e}"))?;

        let version: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_version",
                [],
                |row| row.get::<_, i64>(0),
            )
            .map_err(|e| format!("Cannot read database schema version: {e}"))?;
        if version > Db::SCHEMA_VERSION {
            return Err(format!(
                "Database schema version {version} is newer than this binary supports ({}).",
                Db::SCHEMA_VERSION
            ));
        }
        if version < Db::SCHEMA_VERSION {
            tx.execute(
                "INSERT OR REPLACE INTO schema_version(version, applied_at) VALUES(?, ?)",
                params![Db::SCHEMA_VERSION, now_iso()],
            )
            .map_err(|e| format!("Cannot record database schema version: {e}"))?;
            log::info!(
                "Database schema upgraded {version} -> {}",
                Db::SCHEMA_VERSION
            );
        }

        tx.commit()
            .map_err(|e| format!("Cannot commit database migration: {e}"))?;
        Ok(Db {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn one<T, F>(&self, sql: &str, params: impl rusqlite::Params, map: F) -> Option<T>
    where
        F: FnOnce(&Row) -> rusqlite::Result<T>,
    {
        let conn = self.lock();
        conn.query_row(sql, params, map).optional().ok().flatten()
    }

    fn all<T, F>(&self, sql: &str, params: impl rusqlite::Params, map: F) -> Vec<T>
    where
        F: Fn(&Row) -> rusqlite::Result<T>,
    {
        let conn = self.lock();
        let mut out = Vec::new();
        if let Ok(mut st) = conn.prepare(sql) {
            if let Ok(rows) = st.query_map(params, |r| map(r)) {
                for row in rows.flatten() {
                    out.push(row);
                }
            }
        }
        out
    }

    fn exec(&self, sql: &str, params: impl rusqlite::Params) -> usize {
        let conn = self.lock();
        conn.execute(sql, params).unwrap_or(0)
    }

    // ---------- users ----------
    pub fn get_user(&self, user_id: i64) -> Option<User> {
        self.one("SELECT * FROM users WHERE id = ?", params![user_id], |r| {
            user_from_row(r)
        })
    }

    pub fn find_user(&self, query: &str) -> Option<User> {
        let q = query.trim();
        if q.trim_start_matches('-')
            .chars()
            .all(|c| c.is_ascii_digit())
            && !q.is_empty()
        {
            if let Ok(id) = q.parse::<i64>() {
                return self.get_user(id);
            }
        }
        self.one(
            "SELECT * FROM users WHERE username = ? COLLATE NOCASE",
            params![q.trim_start_matches('@')],
            user_from_row,
        )
    }

    /// Create the user if new, otherwise refresh name/last_seen.
    /// Returns (row, is_new, referral_counted).
    pub fn touch_user(
        &self,
        id: i64,
        first_name: &str,
        username: &str,
        referrer_id: Option<i64>,
    ) -> (Option<User>, bool, bool) {
        let now = now_iso();
        let name: String = first_name.chars().take(128).collect();
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return (None, false, false),
        };
        let existing = tx
            .query_row("SELECT 1 FROM users WHERE id=?", params![id], |r| {
                r.get::<_, i64>(0)
            })
            .optional()
            .ok()
            .flatten()
            .is_some();
        if existing {
            let _ = tx.execute(
                "UPDATE users SET first_name=?, username=?, last_seen=?, is_active=1 WHERE id=?",
                params![name, username, now, id],
            );
            if tx.commit().is_err() {
                return (None, false, false);
            }
            drop(conn);
            return (self.get_user(id), false, false);
        }

        let ref_id = referrer_id.filter(|r| *r != id).filter(|r| {
            tx.query_row("SELECT 1 FROM users WHERE id=?", params![r], |row| {
                row.get::<_, i64>(0)
            })
            .optional()
            .ok()
            .flatten()
            .is_some()
        });
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO users(id,first_name,username,referrer_id,joined_at,last_seen) VALUES(?,?,?,?,?,?)",
            params![id, name, username, ref_id, now, now],
        ).unwrap_or(0);
        if inserted == 1 {
            if let Some(referrer) = ref_id {
                let rewarded = tx
                    .execute(
                        "UPDATE users SET referrals=referrals+1, points=points+10 WHERE id=?",
                        params![referrer],
                    )
                    .unwrap_or(0);
                if rewarded == 1 {
                    let _ = tx.execute(
                        "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,10,'referral',?,?)",
                        params![referrer, id, now],
                    );
                }
            }
        }
        if tx.commit().is_err() {
            return (None, false, false);
        }
        drop(conn);
        (
            self.get_user(id),
            inserted == 1,
            inserted == 1 && ref_id.is_some(),
        )
    }

    pub fn set_lang(&self, user_id: i64, lang: &str) {
        self.exec(
            "UPDATE users SET lang = ? WHERE id = ?",
            params![lang, user_id],
        );
    }

    pub fn set_banned(&self, user_id: i64, banned: bool) -> usize {
        self.exec(
            "UPDATE users SET is_banned = ? WHERE id = ?",
            params![if banned { 1 } else { 0 }, user_id],
        )
    }

    pub fn set_active(&self, user_id: i64, active: bool) {
        self.exec(
            "UPDATE users SET is_active = ? WHERE id = ?",
            params![if active { 1 } else { 0 }, user_id],
        );
    }

    pub fn broadcast_targets(&self) -> Vec<i64> {
        self.all(
            "SELECT id FROM users WHERE is_active = 1 AND is_banned = 0 ORDER BY id",
            [],
            |r| r.get(0),
        )
    }

    /// Remaining recipients after `cursor`, so a resumed send skips the users
    /// that already received the message.
    pub fn broadcast_targets_after(&self, cursor: i64) -> Vec<i64> {
        self.all(
            "SELECT id FROM users WHERE is_active = 1 AND is_banned = 0 AND id > ? ORDER BY id",
            params![cursor],
            |r| r.get(0),
        )
    }

    // ---------- resumable broadcast ----------
    pub const BROADCAST_RUNNING: &str = "running";
    pub const BROADCAST_PAUSED: &str = "paused";

    pub fn broadcast_job(&self) -> Option<BroadcastJob> {
        self.one(
            "SELECT status, src_chat, src_msg, admin_chat, cursor, sent, blocked, failed \
             FROM broadcast_job WHERE id = 1",
            [],
            |r| {
                Ok(BroadcastJob {
                    status: r.get(0)?,
                    src_chat: r.get(1)?,
                    src_msg: r.get(2)?,
                    admin_chat: r.get(3)?,
                    cursor: r.get(4)?,
                    sent: r.get(5)?,
                    blocked: r.get(6)?,
                    failed: r.get(7)?,
                })
            },
        )
    }

    pub fn save_broadcast_job(&self, job: &BroadcastJob) {
        self.exec(
            "INSERT INTO broadcast_job(id,status,src_chat,src_msg,admin_chat,cursor,sent,blocked,failed,updated_at) \
             VALUES(1,?,?,?,?,?,?,?,?,?) \
             ON CONFLICT(id) DO UPDATE SET status=excluded.status, src_chat=excluded.src_chat, \
             src_msg=excluded.src_msg, admin_chat=excluded.admin_chat, cursor=excluded.cursor, \
             sent=excluded.sent, blocked=excluded.blocked, failed=excluded.failed, \
             updated_at=excluded.updated_at",
            params![
                job.status,
                job.src_chat,
                job.src_msg,
                job.admin_chat,
                job.cursor,
                job.sent,
                job.blocked,
                job.failed,
                now_iso()
            ],
        );
    }

    pub fn clear_broadcast_job(&self) -> usize {
        self.exec("DELETE FROM broadcast_job WHERE id = 1", [])
    }

    pub fn enqueue_background_job(
        &self,
        kind: &str,
        idempotency_key: &str,
        payload_json: &str,
        max_attempts: i64,
    ) -> Result<i64, String> {
        if kind.is_empty()
            || kind.len() > 50
            || idempotency_key.len() < 8
            || idempotency_key.len() > 180
            || payload_json.len() > 64 * 1024
            || !(1..=20).contains(&max_attempts)
        {
            return Err("Invalid background job parameters.".into());
        }
        let now = now_iso();
        let conn = self.lock();
        conn.execute(
            "INSERT OR IGNORE INTO background_jobs(
                kind,status,idempotency_key,payload_json,max_attempts,available_at,created_at,updated_at
             ) VALUES(?,'queued',?,?,?,?,?,?)",
            params![kind, idempotency_key, payload_json, max_attempts, now, now, now],
        )
        .map_err(|e| e.to_string())?;
        let (id, stored_payload): (i64, String) = conn
            .query_row(
                "SELECT id,payload_json FROM background_jobs WHERE kind=? AND idempotency_key=?",
                params![kind, idempotency_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        if stored_payload != payload_json {
            return Err("This background job key was already used for a different payload.".into());
        }
        Ok(id)
    }

    pub fn enqueue_broadcast_job(
        &self,
        job: &BroadcastJob,
        idempotency_key: &str,
        payload_json: &str,
    ) -> Result<i64, String> {
        if idempotency_key.len() < 8
            || idempotency_key.len() > 180
            || payload_json.len() > 64 * 1024
        {
            return Err("Invalid broadcast queue parameters.".into());
        }
        let now = now_iso();
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO broadcast_job(
                id,status,src_chat,src_msg,admin_chat,cursor,sent,blocked,failed,updated_at
             ) VALUES(1,?,?,?,?,?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET status=excluded.status,src_chat=excluded.src_chat,
                src_msg=excluded.src_msg,admin_chat=excluded.admin_chat,cursor=excluded.cursor,
                sent=excluded.sent,blocked=excluded.blocked,failed=excluded.failed,
                updated_at=excluded.updated_at",
            params![
                job.status,
                job.src_chat,
                job.src_msg,
                job.admin_chat,
                job.cursor,
                job.sent,
                job.blocked,
                job.failed,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR IGNORE INTO background_jobs(
                kind,status,idempotency_key,payload_json,max_attempts,available_at,created_at,updated_at
             ) VALUES('broadcast','queued',?,?,5,?,?,?)",
            params![idempotency_key, payload_json, now, now, now],
        )
        .map_err(|e| e.to_string())?;
        let (id, stored_payload): (i64, String) = tx
            .query_row(
                "SELECT id,payload_json FROM background_jobs WHERE kind='broadcast' AND idempotency_key=?",
                params![idempotency_key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        if stored_payload != payload_json {
            return Err("This broadcast key was already used for a different payload.".into());
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn claim_next_background_job(
        &self,
        worker_id: &str,
        lease_seconds: i64,
    ) -> Result<Option<BackgroundJob>, String> {
        if worker_id.is_empty() || worker_id.len() > 100 {
            return Err("Invalid background worker id.".into());
        }
        let now = now_iso();
        let stale_before = (Utc::now() - Duration::seconds(lease_seconds.clamp(5, 3600)))
            .to_rfc3339_opts(SecondsFormat::Secs, false);
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE background_jobs
             SET status='failed', last_error='Worker lease expired after maximum attempts',
                 locked_at=NULL, worker_id=NULL, finished_at=?, updated_at=?
             WHERE status='running' AND attempts>=max_attempts AND locked_at IS NOT NULL AND locked_at<=?",
            params![now, now, stale_before],
        )
        .map_err(|e| e.to_string())?;
        let id: Option<i64> = tx
            .query_row(
                "SELECT id FROM background_jobs
                 WHERE (status='queued' AND available_at<=?)
                    OR (status='running' AND attempts<max_attempts AND locked_at IS NOT NULL AND locked_at<=?)
                 ORDER BY CASE status WHEN 'queued' THEN 0 ELSE 1 END, id
                 LIMIT 1",
                params![now, stale_before],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(id) = id else {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(None);
        };
        let changed = tx
            .execute(
                "UPDATE background_jobs
                 SET status='running', attempts=attempts+1, locked_at=?, worker_id=?, updated_at=?
                 WHERE id=? AND (
                    (status='queued' AND available_at<=?)
                    OR (status='running' AND attempts<max_attempts AND locked_at IS NOT NULL AND locked_at<=?)
                 )",
                params![now, worker_id, now, id, now, stale_before],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(None);
        }
        let job = tx
            .query_row(
                "SELECT id,kind,status,idempotency_key,payload_json,attempts,max_attempts,
                        progress_current,progress_total,progress_message,last_error,available_at,
                        locked_at,worker_id,created_at,updated_at,finished_at
                 FROM background_jobs WHERE id=?",
                params![id],
                |r| {
                    Ok(BackgroundJob {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        status: r.get(2)?,
                        idempotency_key: r.get(3)?,
                        payload_json: r.get(4)?,
                        attempts: r.get(5)?,
                        max_attempts: r.get(6)?,
                        progress_current: r.get(7)?,
                        progress_total: r.get(8)?,
                        progress_message: r.get(9)?,
                        last_error: r.get(10)?,
                        available_at: r.get(11)?,
                        locked_at: r.get(12)?,
                        worker_id: r.get(13)?,
                        created_at: r.get(14)?,
                        updated_at: r.get(15)?,
                        finished_at: r.get(16)?,
                    })
                },
            )
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(job))
    }

    pub fn update_background_job_progress(
        &self,
        id: i64,
        current: i64,
        total: i64,
        message: &str,
    ) -> bool {
        self.exec(
            "UPDATE background_jobs
             SET progress_current=MAX(0,?), progress_total=MAX(0,?),
                 progress_message=?, locked_at=?, updated_at=?
             WHERE id=? AND status='running'",
            params![
                current,
                total,
                message.chars().take(240).collect::<String>(),
                now_iso(),
                now_iso(),
                id
            ],
        ) == 1
    }

    pub fn complete_background_job(&self, id: i64) -> bool {
        let now = now_iso();
        self.exec(
            "UPDATE background_jobs SET status='completed', locked_at=NULL, worker_id=NULL,
             finished_at=?, updated_at=? WHERE id=? AND status='running'",
            params![now, now, id],
        ) == 1
    }

    pub fn pause_background_job(&self, id: i64, message: &str) -> bool {
        self.exec(
            "UPDATE background_jobs SET status='paused', locked_at=NULL, worker_id=NULL,
             progress_message=?, updated_at=? WHERE id=? AND status='running'",
            params![message.chars().take(240).collect::<String>(), now_iso(), id],
        ) == 1
    }

    pub fn resume_background_job(&self, id: i64) -> bool {
        let now = now_iso();
        self.exec(
            "UPDATE background_jobs SET status='queued', available_at=?, locked_at=NULL,
             worker_id=NULL, last_error='', updated_at=?
             WHERE id=? AND status='paused' AND attempts<max_attempts",
            params![now, now, id],
        ) == 1
    }

    pub fn retry_background_job(&self, id: i64, error: &str) -> Result<String, String> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let (attempts, max_attempts): (i64, i64) = tx
            .query_row(
                "SELECT attempts,max_attempts FROM background_jobs WHERE id=? AND status='running'",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        let now = Utc::now();
        let status = if attempts >= max_attempts {
            "failed"
        } else {
            "queued"
        };
        let delay = 2_i64.pow(attempts.clamp(1, 8) as u32).min(300);
        let available =
            (now + Duration::seconds(delay)).to_rfc3339_opts(SecondsFormat::Secs, false);
        let now_text = now.to_rfc3339_opts(SecondsFormat::Secs, false);
        tx.execute(
            "UPDATE background_jobs SET status=?, available_at=?, locked_at=NULL, worker_id=NULL,
             last_error=?, finished_at=?, updated_at=? WHERE id=?",
            params![
                status,
                available,
                error.chars().take(1000).collect::<String>(),
                if status == "failed" {
                    Some(now_text.clone())
                } else {
                    None
                },
                now_text,
                id
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(status.into())
    }

    pub fn cancel_background_job(&self, id: i64) -> bool {
        let now = now_iso();
        self.exec(
            "UPDATE background_jobs SET status='cancelled', locked_at=NULL, worker_id=NULL,
             finished_at=?, updated_at=? WHERE id=? AND status IN ('queued','paused','failed')",
            params![now, now, id],
        ) == 1
    }

    pub fn background_job(&self, id: i64) -> Option<BackgroundJob> {
        self.one(
            "SELECT id,kind,status,idempotency_key,payload_json,attempts,max_attempts,
                    progress_current,progress_total,progress_message,last_error,available_at,
                    locked_at,worker_id,created_at,updated_at,finished_at
             FROM background_jobs WHERE id=?",
            params![id],
            |r| {
                Ok(BackgroundJob {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    status: r.get(2)?,
                    idempotency_key: r.get(3)?,
                    payload_json: r.get(4)?,
                    attempts: r.get(5)?,
                    max_attempts: r.get(6)?,
                    progress_current: r.get(7)?,
                    progress_total: r.get(8)?,
                    progress_message: r.get(9)?,
                    last_error: r.get(10)?,
                    available_at: r.get(11)?,
                    locked_at: r.get(12)?,
                    worker_id: r.get(13)?,
                    created_at: r.get(14)?,
                    updated_at: r.get(15)?,
                    finished_at: r.get(16)?,
                })
            },
        )
    }

    pub fn latest_background_job(&self, kind: &str, status: &str) -> Option<BackgroundJob> {
        self.one(
            "SELECT id,kind,status,idempotency_key,payload_json,attempts,max_attempts,
                    progress_current,progress_total,progress_message,last_error,available_at,
                    locked_at,worker_id,created_at,updated_at,finished_at
             FROM background_jobs WHERE kind=? AND status=? ORDER BY id DESC LIMIT 1",
            params![kind, status],
            |r| {
                Ok(BackgroundJob {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    status: r.get(2)?,
                    idempotency_key: r.get(3)?,
                    payload_json: r.get(4)?,
                    attempts: r.get(5)?,
                    max_attempts: r.get(6)?,
                    progress_current: r.get(7)?,
                    progress_total: r.get(8)?,
                    progress_message: r.get(9)?,
                    last_error: r.get(10)?,
                    available_at: r.get(11)?,
                    locked_at: r.get(12)?,
                    worker_id: r.get(13)?,
                    created_at: r.get(14)?,
                    updated_at: r.get(15)?,
                    finished_at: r.get(16)?,
                })
            },
        )
    }

    pub fn has_open_background_job(&self, kind: &str) -> bool {
        self.one(
            "SELECT 1 FROM background_jobs WHERE kind=? AND status IN ('queued','running','paused') LIMIT 1",
            params![kind],
            |_| Ok(()),
        )
        .is_some()
    }

    pub fn stats(&self) -> Stats {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let week = (Utc::now() - Duration::days(7)).to_rfc3339_opts(SecondsFormat::Secs, false);
        let mut s = Stats::default();
        if let Some(row) = self.one(
            "SELECT COUNT(*) AS total, \
             COALESCE(SUM(is_active = 1), 0) AS active, \
             COALESCE(SUM(is_banned = 1), 0) AS banned, \
             COALESCE(SUM(joined_at >= ?), 0) AS today, \
             COALESCE(SUM(joined_at >= ?), 0) AS week, \
             COALESCE(SUM(referrals), 0) AS referrals FROM users",
            params![today, week],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, i64>(5)?,
                ))
            },
        ) {
            s.total = row.0;
            s.active = row.1;
            s.banned = row.2;
            s.today = row.3;
            s.week = row.4;
            s.referrals = row.5;
        }
        s.langs = self.all(
            "SELECT COALESCE(lang, '-') AS lang, COUNT(*) AS n FROM users GROUP BY lang ORDER BY n DESC",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
        );
        s
    }

    // ---------- admins ----------
    pub fn is_admin(&self, user_id: i64) -> bool {
        self.one(
            "SELECT 1 FROM admins WHERE user_id = ?",
            params![user_id],
            |_| Ok(()),
        )
        .is_some()
    }

    pub fn list_admins(&self) -> Vec<i64> {
        self.all("SELECT user_id FROM admins ORDER BY added_at", [], |r| {
            r.get(0)
        })
    }

    pub fn add_admin(&self, user_id: i64) {
        self.exec(
            "INSERT OR IGNORE INTO admins (user_id, added_at) VALUES (?, ?)",
            params![user_id, now_iso()],
        );
    }

    pub fn remove_admin(&self, user_id: i64) -> usize {
        self.exec("DELETE FROM admins WHERE user_id = ?", params![user_id])
    }

    // ---------- force-join channels ----------
    pub fn list_channels(&self) -> Vec<Channel> {
        self.all(
            "SELECT chat_id, title, link FROM channels ORDER BY rowid",
            [],
            |r| {
                Ok(Channel {
                    chat_id: r.get(0)?,
                    title: r.get(1)?,
                    link: r.get(2)?,
                })
            },
        )
    }

    pub fn add_channel(&self, chat_id: i64, title: &str, link: &str) {
        self.exec(
            "INSERT OR REPLACE INTO channels (chat_id, title, link) VALUES (?, ?, ?)",
            params![chat_id, title, link],
        );
    }

    pub fn remove_channel(&self, chat_id: i64) -> usize {
        self.exec("DELETE FROM channels WHERE chat_id = ?", params![chat_id])
    }

    // ---------- phone inventory ----------
    pub fn add_phone_number(&self, service: &str, country: &str, number: &str) -> bool {
        let number = normalize_phone_number(number);
        if service.trim().is_empty() || country.trim().is_empty() || number.is_empty() {
            return false;
        }
        let conn = self.lock();
        conn.execute(
            "INSERT INTO phone_numbers(service,country,number,status,created_at) VALUES(?,?,?,'available',?)",
            params![
                service.trim().chars().take(40).collect::<String>(),
                country.trim().chars().take(60).collect::<String>(),
                number,
                now_iso()
            ],
        )
        .is_ok()
    }

    pub fn add_phone_numbers_bulk(
        &self,
        service: &str,
        country: &str,
        numbers: &[String],
    ) -> (usize, usize) {
        let mut added = 0;
        let mut duplicates = 0;
        let now = now_iso();
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(t) => t,
            Err(_) => return (0, numbers.len()),
        };
        for raw in numbers {
            let number = normalize_phone_number(raw);
            if number.is_empty() {
                duplicates += 1;
                continue;
            }
            let inserted = tx
                .execute(
                    "INSERT OR IGNORE INTO phone_numbers(service,country,number,status,created_at) \
                     VALUES(?,?,?,'available',?)",
                    params![service, country, number, now],
                )
                .unwrap_or(0);
            if inserted == 1 {
                added += 1;
            } else {
                duplicates += 1;
            }
        }
        let _ = tx.commit();
        (added, duplicates)
    }

    pub fn list_active_services(&self) -> Vec<String> {
        self.get_setting("active_services", "")
            .split('\n')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }

    pub fn toggle_service_active(&self, service: &str) -> bool {
        let service: String = service.trim().chars().take(40).collect();
        let mut values = self.list_active_services();
        let existing = values
            .iter()
            .find(|v| v.eq_ignore_ascii_case(&service))
            .cloned();
        let active = match existing {
            Some(_) => {
                values.retain(|v| !v.eq_ignore_ascii_case(&service));
                false
            }
            None => {
                values.push(service);
                true
            }
        };
        self.set_setting("active_services", &values.join("\n"));
        active
    }

    pub fn list_phone_number_services(&self) -> Vec<String> {
        self.all(
            "SELECT DISTINCT service FROM phone_numbers ORDER BY service COLLATE NOCASE",
            [],
            |r| r.get(0),
        )
    }

    pub fn list_available_numbers(
        &self,
        service: Option<&str>,
        country: Option<&str>,
        services: Option<&[String]>,
    ) -> Vec<PhoneNumber> {
        let mut sql = String::from("SELECT * FROM phone_numbers WHERE status='available'");
        let mut args: Vec<String> = Vec::new();
        if let Some(list) = services {
            if list.is_empty() {
                return Vec::new();
            }
            let placeholders = vec!["?"; list.len()].join(",");
            sql.push_str(&format!(" AND service IN ({placeholders})"));
            args.extend(list.iter().cloned());
        } else if let Some(s) = service {
            sql.push_str(" AND service=?");
            args.push(s.to_string());
        }
        if let Some(c) = country {
            sql.push_str(" AND country=?");
            args.push(c.to_string());
        }
        sql.push_str(" ORDER BY id DESC");
        self.all(&sql, params_from_iter(args.iter()), phone_from_row)
    }

    pub fn get_phone_number(&self, number_id: i64) -> Option<PhoneNumber> {
        self.one(
            "SELECT * FROM phone_numbers WHERE id=?",
            params![number_id],
            phone_from_row,
        )
    }

    pub fn assign_phone_number(&self, number_id: i64, user_id: i64) -> bool {
        self.exec(
            "UPDATE phone_numbers SET status='assigned', assigned_user_id=?, assigned_at=? \
             WHERE id=? AND status='available'",
            params![user_id, now_iso(), number_id],
        ) == 1
    }

    pub fn idempotent_number_result(
        &self,
        user_id: i64,
        operation: &str,
        key: &str,
        request_hash: &str,
    ) -> Result<Option<Vec<Value>>, String> {
        let conn = self.lock();
        let existing: Option<(String, String)> = conn
            .query_row(
                "SELECT request_hash,response_json FROM operation_idempotency WHERE user_id=? AND operation=? AND idempotency_key=?",
                params![user_id, operation, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        match existing {
            Some((stored_hash, response)) if stored_hash == request_hash => {
                serde_json::from_str(&response)
                    .map(Some)
                    .map_err(|e| e.to_string())
            }
            Some(_) => Err("This idempotency key was already used for a different request.".into()),
            None => Ok(None),
        }
    }

    pub fn assign_phone_numbers_idempotent(
        &self,
        user_id: i64,
        operation: &str,
        service: &str,
        country: &str,
        key: &str,
        request_hash: &str,
        limit: usize,
    ) -> Result<Vec<Value>, String> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT request_hash,response_json FROM operation_idempotency WHERE user_id=? AND operation=? AND idempotency_key=?",
                params![user_id, operation, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((stored_hash, response)) = existing {
            if stored_hash != request_hash {
                return Err(
                    "This idempotency key was already used for a different request.".into(),
                );
            }
            return serde_json::from_str(&response).map_err(|e| e.to_string());
        }

        let ids: Vec<i64> = {
            let mut statement = tx
                .prepare(
                    "SELECT id FROM phone_numbers WHERE status='available' AND service=? AND country=? ORDER BY id DESC LIMIT ?",
                )
                .map_err(|e| e.to_string())?;
            let rows = statement
                .query_map(params![service, country, limit as i64], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<Vec<i64>>>()
                .map_err(|e| e.to_string())?
        };

        let mut assigned = Vec::new();
        for id in ids {
            let changed = tx
                .execute(
                    "UPDATE phone_numbers SET status='assigned',assigned_user_id=?,assigned_tenant_id=NULL,assigned_at=? WHERE id=? AND status='available'",
                    params![user_id, now_iso(), id],
                )
                .map_err(|e| e.to_string())?;
            if changed != 1 {
                continue;
            }
            let raw: String = tx
                .query_row(
                    "SELECT json_object('id',id,'service',service,'country',country,'number',number,'created_at',created_at) FROM phone_numbers WHERE id=?",
                    params![id],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            assigned.push(serde_json::from_str::<Value>(&raw).map_err(|e| e.to_string())?);
        }
        if assigned.is_empty() {
            return Ok(assigned);
        }

        let response = serde_json::to_string(&assigned).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO operation_idempotency(user_id,operation,idempotency_key,request_hash,response_json,created_at) VALUES(?,?,?,?,?,?)",
            params![user_id, operation, key, request_hash, response, now_iso()],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(assigned)
    }

    pub fn assign_tenant_number_idempotent(
        &self,
        user_id: i64,
        tenant_id: i64,
        service: &str,
        country: &str,
        key: &str,
        request_hash: &str,
    ) -> Result<Option<Value>, String> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT request_hash,response_json FROM operation_idempotency WHERE user_id=? AND operation='tenant_number' AND idempotency_key=?",
                params![user_id, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((stored_hash, response)) = existing {
            if stored_hash != request_hash {
                return Err(
                    "This Telegram update key was already used for a different number request."
                        .into(),
                );
            }
            return serde_json::from_str(&response)
                .map(Some)
                .map_err(|e| e.to_string());
        }

        let active: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM tenant_orders WHERE tenant_id=? AND telegram_user_id=? AND status='active'",
                params![tenant_id, user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if active >= 2 {
            return Ok(None);
        }

        let ids: Vec<i64> = {
            let mut statement = tx
                .prepare(
                    "SELECT id FROM phone_numbers WHERE status='available' AND service=? AND country=? ORDER BY id DESC",
                )
                .map_err(|e| e.to_string())?;
            let rows = statement
                .query_map(params![service, country], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<Vec<i64>>>()
                .map_err(|e| e.to_string())?
        };
        let Some(id) = ids.first().copied() else {
            return Ok(None);
        };

        let now = now_iso();
        let changed = tx
            .execute(
                "UPDATE phone_numbers SET status='assigned',assigned_user_id=?,assigned_tenant_id=?,assigned_at=? WHERE id=? AND status='available'",
                params![user_id, tenant_id, now, id],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Ok(None);
        }
        tx.execute(
            "INSERT INTO tenant_orders(tenant_id,telegram_user_id,phone_number_id,status,created_at) VALUES(?,?,?,'active',?)",
            params![tenant_id, user_id, id, now],
        )
        .map_err(|e| e.to_string())?;

        let raw: String = tx
            .query_row(
                "SELECT json_object('id',id,'service',service,'country',country,'number',number,'created_at',created_at) FROM phone_numbers WHERE id=?",
                params![id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        let result: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let response = serde_json::to_string(&result).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO operation_idempotency(user_id,operation,idempotency_key,request_hash,response_json,created_at) VALUES(?,'tenant_number',?,?,?,?)",
            params![user_id, key, request_hash, response, now],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(result))
    }

    pub fn delete_phone_number(&self, number_id: i64) -> usize {
        self.exec(
            "DELETE FROM phone_numbers WHERE id=? AND status='available'",
            params![number_id],
        )
    }

    // ---------- number lifecycle ----------
    pub const DEFAULT_TTL_MINUTES: i64 = 20;
    pub const MAX_TTL_MINUTES: i64 = 1440;

    /// How long an assignment is kept before the number returns to stock.
    /// `0` disables automatic expiry.
    pub fn number_ttl_minutes(&self) -> i64 {
        self.get_setting("number_ttl_minutes", "")
            .trim()
            .parse::<i64>()
            .unwrap_or(Db::DEFAULT_TTL_MINUTES)
            .clamp(0, Db::MAX_TTL_MINUTES)
    }

    pub fn set_number_ttl_minutes(&self, minutes: i64) {
        let minutes = minutes.clamp(0, Db::MAX_TTL_MINUTES);
        self.set_setting("number_ttl_minutes", &minutes.to_string());
    }

    pub fn assigned_count(&self) -> i64 {
        self.one(
            "SELECT COUNT(*) FROM phone_numbers WHERE status='assigned'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    /// Release a legacy/main-bot assignment only. A tenant-owned order cannot be
    /// released through the main bot's user context.
    pub fn release_number(&self, number_id: i64, user_id: i64) -> bool {
        self.exec(
            "UPDATE phone_numbers SET status='available',assigned_user_id=NULL,assigned_at=NULL \
             WHERE id=? AND status='assigned' AND assigned_user_id=? AND assigned_tenant_id IS NULL",
            params![number_id, user_id],
        ) == 1
    }

    /// Release a tenant-owned order only when the tenant, user and number all match.
    pub fn release_tenant_number(&self, number_id: i64, user_id: i64, tenant_id: i64) -> bool {
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return false,
        };
        let changed = tx
            .execute(
                "UPDATE phone_numbers SET status='available',assigned_user_id=NULL,assigned_tenant_id=NULL,assigned_at=NULL \
                 WHERE id=? AND status='assigned' AND assigned_user_id=? AND assigned_tenant_id=?",
                params![number_id, user_id, tenant_id],
            )
            .unwrap_or(0);
        if changed != 1 {
            let _ = tx.rollback();
            return false;
        }
        let _ = tx.execute(
            "UPDATE tenant_orders SET status='released',completed_at=? \
             WHERE phone_number_id=? AND telegram_user_id=? AND tenant_id=? AND status='active'",
            params![now_iso(), number_id, user_id, tenant_id],
        );
        tx.commit().is_ok()
    }

    /// Release every number assigned before the supplied RFC 3339 cutoff.
    pub fn release_assigned_before(&self, cutoff: &str) -> usize {
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return 0,
        };
        let now = now_iso();
        let _ = tx.execute(
            "UPDATE tenant_orders SET status='expired',completed_at=? WHERE status='active' AND phone_number_id IN \
             (SELECT id FROM phone_numbers WHERE status='assigned' AND COALESCE(assigned_at,created_at) < ?)",
            params![now, cutoff],
        );
        let changed = tx
            .execute(
                "UPDATE phone_numbers SET status='available',assigned_user_id=NULL,assigned_tenant_id=NULL,assigned_at=NULL \
                 WHERE status='assigned' AND COALESCE(assigned_at,created_at) < ?",
                params![cutoff],
            )
            .unwrap_or(0);
        if tx.commit().is_ok() {
            changed
        } else {
            0
        }
    }
    /// Release assignments older than `ttl_minutes`. `0` disables expiry.
    pub fn release_expired_numbers(&self, ttl_minutes: i64) -> usize {
        if ttl_minutes <= 0 {
            return 0;
        }
        let cutoff = (Utc::now() - Duration::minutes(ttl_minutes))
            .to_rfc3339_opts(SecondsFormat::Secs, false);
        self.release_assigned_before(&cutoff)
    }

    pub fn catalog_counts(&self, services: &[String]) -> Vec<(String, String, i64)> {
        if services.is_empty() {
            return Vec::new();
        }
        let placeholders = vec!["?"; services.len()].join(",");
        let sql = format!(
            "SELECT service, country, COUNT(*) AS count FROM phone_numbers \
             WHERE status='available' AND service IN ({placeholders}) \
             GROUP BY service, country ORDER BY service COLLATE NOCASE, country COLLATE NOCASE"
        );
        self.all(&sql, params_from_iter(services.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
    }

    pub fn inventory_counts(&self) -> Vec<(String, String, i64)> {
        self.all(
            "SELECT service, country, COUNT(*) AS count FROM phone_numbers \
             WHERE status='available' GROUP BY service, country ORDER BY service, country",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }

    pub fn pending_count(&self) -> i64 {
        self.one(
            "SELECT COUNT(*) AS count FROM pending_provider_numbers WHERE status='pending'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    pub fn country_stock(&self, service: &str) -> Vec<String> {
        self.all(
            "SELECT DISTINCT country FROM phone_numbers WHERE service=? ORDER BY country COLLATE NOCASE",
            params![service],
            |r| r.get(0),
        )
    }

    pub fn add_pending_provider_numbers(&self, records: &[Value]) -> (usize, usize) {
        let mut added = 0;
        let mut duplicates = 0;
        let now = now_iso();
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(t) => t,
            Err(_) => return (0, 0),
        };
        for record in records {
            let number =
                normalize_phone_number(record.get("number").and_then(|v| v.as_str()).unwrap_or(""));
            if number.is_empty() {
                continue;
            }
            let country = record
                .get("country")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown")
                .trim()
                .chars()
                .take(60)
                .collect::<String>();
            let country = if country.is_empty() {
                "Unknown".to_string()
            } else {
                country
            };
            let range_name: String = record
                .get("range_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .chars()
                .take(120)
                .collect();
            let live: bool = tx
                .query_row(
                    "SELECT 1 FROM phone_numbers WHERE number=? LIMIT 1",
                    params![number],
                    |_| Ok(true),
                )
                .optional()
                .ok()
                .flatten()
                .unwrap_or(false);
            if live {
                duplicates += 1;
                continue;
            }
            let inserted = tx
                .execute(
                    "INSERT OR IGNORE INTO pending_provider_numbers(number,country,range_name,status,imported_at) \
                     VALUES(?,?,?,'pending',?)",
                    params![number, country, range_name, now],
                )
                .unwrap_or(0);
            if inserted == 1 {
                added += 1;
            } else {
                duplicates += 1;
            }
        }
        let _ = tx.commit();
        (added, duplicates)
    }

    pub fn list_pending_provider_numbers(&self, limit: i64) -> Vec<PendingNumber> {
        let limit = limit.clamp(1, 50);
        self.all(
            "SELECT * FROM pending_provider_numbers WHERE status='pending' ORDER BY id LIMIT ?",
            params![limit],
            |r| {
                Ok(PendingNumber {
                    id: r.get("id")?,
                    number: r.get("number")?,
                    country: r.get("country")?,
                    range_name: r.get("range_name")?,
                    status: r.get("status")?,
                    service: r.get("service").ok().flatten(),
                    imported_at: r.get("imported_at")?,
                })
            },
        )
    }

    /// Pending inventory grouped by country. The representative id is retained for stable display/debugging.
    pub fn list_pending_provider_country_groups(&self, limit: i64) -> Vec<(String, i64, i64)> {
        let limit = limit.clamp(1, 200);
        self.all(
            "SELECT country, COUNT(*) AS total, MIN(id) AS representative_id FROM pending_provider_numbers WHERE status='pending' GROUP BY country ORDER BY country LIMIT ?",
            params![limit],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }

    pub fn count_pending_provider_country(&self, country: &str) -> i64 {
        self.one(
            "SELECT COUNT(*) FROM pending_provider_numbers WHERE status='pending' AND country=? COLLATE NOCASE",
            params![country],
            |r| r.get(0),
        ).unwrap_or(0)
    }

    /// Approve every currently-pending number for a country in one SQLite transaction.
    /// Returns (inserted, duplicates); no pending row is made public before this call.
    pub fn approve_pending_provider_country(&self, country: &str, service: &str) -> (usize, usize) {
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return (0, 0),
        };
        let items: Vec<(i64, String)> = match tx.prepare(
            "SELECT id, number FROM pending_provider_numbers WHERE status='pending' AND country=? COLLATE NOCASE ORDER BY id"
        ) {
            Ok(mut stmt) => match stmt.query_map(params![country], |r| Ok((r.get(0)?, r.get(1)?))) {
                Ok(rows) => rows.filter_map(Result::ok).collect(),
                Err(_) => return (0, 0),
            },
            Err(_) => return (0, 0),
        };
        let now = now_iso();
        let mut approved = 0usize;
        let mut duplicates = 0usize;
        for (id, number) in items {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO phone_numbers(service,country,number,status,created_at) VALUES(?,?,?,'available',?)",
                params![service.chars().take(40).collect::<String>(), country.chars().take(60).collect::<String>(), number, now],
            ).unwrap_or(0) == 1;
            let status = if inserted {
                approved += 1;
                "approved"
            } else {
                duplicates += 1;
                "duplicate"
            };
            let _ = tx.execute(
                "UPDATE pending_provider_numbers SET status=?,service=?,reviewed_at=? WHERE id=? AND status='pending'",
                params![status, service.chars().take(40).collect::<String>(), now, id],
            );
        }
        if tx.commit().is_err() {
            return (0, 0);
        }
        (approved, duplicates)
    }

    /// Approve a source-country batch while using the administrator's manually entered
    /// display country and service labels for public inventory.
    pub fn approve_pending_provider_country_as(
        &self,
        source_country: &str,
        display_country: &str,
        service: &str,
    ) -> (usize, usize) {
        let source_country = source_country.trim();
        let display_country: String = display_country.trim().chars().take(60).collect();
        let service: String = service.trim().chars().take(40).collect();
        if source_country.is_empty() || display_country.is_empty() || service.is_empty() {
            return (0, 0);
        }
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return (0, 0),
        };
        let items: Vec<(i64, String)> = match tx.prepare(
            "SELECT id, number FROM pending_provider_numbers WHERE status='pending' AND country=? COLLATE NOCASE ORDER BY id"
        ) {
            Ok(mut stmt) => match stmt.query_map(params![source_country], |r| Ok((r.get(0)?, r.get(1)?))) {
                Ok(rows) => rows.filter_map(Result::ok).collect(),
                Err(_) => return (0, 0),
            },
            Err(_) => return (0, 0),
        };
        let now = now_iso();
        let mut approved = 0usize;
        let mut duplicates = 0usize;
        for (id, number) in items {
            let inserted = tx.execute(
                "INSERT OR IGNORE INTO phone_numbers(service,country,number,status,created_at) VALUES(?,?,?,'available',?)",
                params![service, display_country, number, now],
            ).unwrap_or(0) == 1;
            let status = if inserted {
                approved += 1;
                "approved"
            } else {
                duplicates += 1;
                "duplicate"
            };
            let _ = tx.execute(
                "UPDATE pending_provider_numbers SET status=?,service=?,reviewed_at=? WHERE id=? AND status='pending'",
                params![status, service, now, id],
            );
        }
        if tx.commit().is_err() {
            return (0, 0);
        }
        // The owner explicitly selected this service during approval. Public
        // inventory is filtered by active_services, so enable it here as well.
        drop(conn);
        let mut active_services = self.list_active_services();
        if !active_services
            .iter()
            .any(|value| value.eq_ignore_ascii_case(&service))
        {
            active_services.push(service);
            self.set_setting("active_services", &active_services.join("\n"));
        }
        (approved, duplicates)
    }

    pub fn reject_pending_provider_country(&self, country: &str) -> usize {
        self.exec(
            "UPDATE pending_provider_numbers SET status='rejected', reviewed_at=? WHERE status='pending' AND country=? COLLATE NOCASE",
            params![now_iso(), country],
        ) as usize
    }

    pub fn get_pending_provider_number(&self, pending_id: i64) -> Option<PendingNumber> {
        self.one(
            "SELECT * FROM pending_provider_numbers WHERE id=? AND status='pending'",
            params![pending_id],
            |r| {
                Ok(PendingNumber {
                    id: r.get("id")?,
                    number: r.get("number")?,
                    country: r.get("country")?,
                    range_name: r.get("range_name")?,
                    status: r.get("status")?,
                    service: r.get("service").ok().flatten(),
                    imported_at: r.get("imported_at")?,
                })
            },
        )
    }

    pub fn review_provider_number(&self, pending_id: i64, service: &str) -> String {
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(t) => t,
            Err(_) => return "missing".into(),
        };
        let item: Option<(String, String)> = tx
            .query_row(
                "SELECT country, number FROM pending_provider_numbers WHERE id=? AND status='pending'",
                params![pending_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        let Some((country, number)) = item else {
            return "missing".into();
        };
        let now = now_iso();
        let inserted = tx
            .execute(
                "INSERT OR IGNORE INTO phone_numbers(service,country,number,status,created_at) \
                 VALUES(?,?,?,'available',?)",
                params![
                    service.chars().take(40).collect::<String>(),
                    country.chars().take(60).collect::<String>(),
                    number,
                    now
                ],
            )
            .unwrap_or(0)
            == 1;
        let status = if inserted { "approved" } else { "duplicate" };
        let _ = tx.execute(
            "UPDATE pending_provider_numbers SET status=?,service=?,reviewed_at=? WHERE id=? AND status='pending'",
            params![status, service.chars().take(40).collect::<String>(), now, pending_id],
        );
        let _ = tx.commit();
        status.to_string()
    }

    pub fn reject_provider_number(&self, pending_id: i64) -> bool {
        self.exec(
            "UPDATE pending_provider_numbers SET status='rejected',reviewed_at=? WHERE id=? AND status='pending'",
            params![now_iso(), pending_id],
        ) == 1
    }

    pub fn save_otp_once(
        &self,
        provider_key: &str,
        number: &str,
        message: &str,
        received_at: &str,
    ) -> bool {
        self.exec(
            "INSERT INTO otp_messages(provider_key,number,message,received_at) VALUES(?,?,?,?)",
            params![provider_key, number, message, received_at],
        ) == 1
    }

    /// Remove a dedupe marker when delivery failed before reaching the intended user,
    /// allowing a provider retry to attempt the same event again.
    pub fn remove_otp_once(&self, provider_key: &str) {
        self.exec(
            "DELETE FROM otp_messages WHERE provider_key=?",
            params![provider_key],
        );
    }

    /// Prune old OTP payloads and deduplication keys to bound database growth.
    /// Keep at least one day so delayed provider retries do not create duplicates.
    pub fn prune_otp_messages(&self, retention_days: i64) -> usize {
        let days = retention_days.clamp(1, 90);
        let cutoff =
            (Utc::now() - Duration::days(days)).to_rfc3339_opts(SecondsFormat::Secs, false);
        self.exec(
            "DELETE FROM otp_messages WHERE received_at < ?",
            params![cutoff],
        )
    }

    pub fn assigned_users_for_number(&self, number: &str) -> Vec<i64> {
        self.all(
            "SELECT assigned_user_id FROM phone_numbers WHERE number=? AND status='assigned' AND assigned_user_id IS NOT NULL",
            params![number],
            |r| r.get(0),
        )
    }

    pub fn assigned_sessions(&self, user_id: i64, limit: i64) -> Vec<PhoneNumber> {
        self.all(
            "SELECT * FROM phone_numbers \
             WHERE assigned_user_id=? AND status='assigned' AND assigned_tenant_id IS NULL ORDER BY id DESC LIMIT ?",
            params![user_id, limit],
            phone_from_row,
        )
    }

    pub fn assigned_sessions_all(&self) -> Vec<(String, i64)> {
        self.all(
            "SELECT number, assigned_user_id FROM phone_numbers WHERE status='assigned' AND assigned_user_id IS NOT NULL",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    pub fn recent_otps(&self, limit: i64) -> Vec<OtpMessage> {
        self.all(
            "SELECT number, message, received_at FROM otp_messages ORDER BY received_at DESC LIMIT ?",
            params![limit],
            |r| {
                Ok(OtpMessage {
                    number: r.get(0)?,
                    message: r.get(1)?,
                    received_at: r.get(2)?,
                })
            },
        )
    }

    // ---------- multi-tenant bot platform ----------
    /// Create one tenant for a Telegram owner if it does not exist yet.
    pub fn ensure_tenant(&self, owner_user_id: i64, display_name: &str) -> Result<i64, String> {
        let now = now_iso();
        let name: String = display_name.trim().chars().take(100).collect();
        let conn = self.lock();
        conn.execute(
            "INSERT OR IGNORE INTO tenants(owner_user_id,display_name,status,created_at) VALUES(?,?,'active',?)",
            params![owner_user_id, name, now],
        )
        .map_err(|e| e.to_string())?;
        conn.query_row(
            "SELECT id FROM tenants WHERE owner_user_id=? AND status='active'",
            params![owner_user_id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    }

    /// Register a bot only after Telegram getMe has validated its token.
    /// A Telegram bot ID can belong to exactly one tenant.
    pub fn register_tenant_bot(
        &self,
        owner_user_id: i64,
        display_name: &str,
        telegram_bot_id: i64,
        username: &str,
        encrypted_token: &str,
    ) -> Result<i64, String> {
        let now = now_iso();
        let name: String = display_name.trim().chars().take(100).collect();
        let username: String = username
            .trim()
            .trim_start_matches('@')
            .chars()
            .take(64)
            .collect();
        if owner_user_id <= 0
            || telegram_bot_id <= 0
            || username.is_empty()
            || encrypted_token.is_empty()
        {
            return Err("Invalid bot registration data.".into());
        }

        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT OR IGNORE INTO tenants(owner_user_id,display_name,status,created_at) VALUES(?,?,'active',?)",
            params![owner_user_id, name, now],
        )
        .map_err(|e| e.to_string())?;
        let tenant_id: i64 = tx
            .query_row(
                "SELECT id FROM tenants WHERE owner_user_id=? AND status='active'",
                params![owner_user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;

        let tenant_existing_bot: Option<i64> = tx
            .query_row(
                "SELECT telegram_bot_id FROM tenant_bots WHERE tenant_id=?",
                params![tenant_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(existing_bot_id) = tenant_existing_bot {
            if existing_bot_id != telegram_bot_id {
                return Err("Each customer account can connect one Telegram bot.".into());
            }
        }

        let existing: Option<(i64, i64)> = tx
            .query_row(
                "SELECT id,tenant_id FROM tenant_bots WHERE telegram_bot_id=?",
                params![telegram_bot_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;

        let bot_id = match existing {
            Some((id, existing_tenant)) if existing_tenant == tenant_id => {
                tx.execute(
                    "UPDATE tenant_bots SET username=?,encrypted_token=?,status='connected_pending_runtime',last_verified_at=? WHERE id=?",
                    params![username, encrypted_token, now, id],
                )
                .map_err(|e| e.to_string())?;
                id
            }
            Some(_) => {
                return Err("This Telegram bot is already connected to another customer.".into())
            }
            None => {
                tx.execute(
                    "INSERT INTO tenant_bots(tenant_id,telegram_bot_id,username,encrypted_token,status,created_at,last_verified_at) VALUES(?,?,?,?,'connected_pending_runtime',?,?)",
                    params![tenant_id, telegram_bot_id, username, encrypted_token, now, now],
                )
                .map_err(|e| e.to_string())?;
                tx.last_insert_rowid()
            }
        };
        tx.execute(
            "INSERT OR IGNORE INTO tenant_bot_runtime(tenant_bot_id,update_offset) VALUES(?,0)",
            params![bot_id],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(bot_id)
    }

    /// List only public bot metadata for a tenant; credential material is excluded.
    /// Credentials required to restore customer bot polling after a process restart.
    /// This method is backend-only; callers must decrypt tokens in memory and never log them.
    pub fn tenant_bot_runtime_records(&self) -> Vec<TenantBotRuntimeRecord> {
        self.all(
            "SELECT id,tenant_id,telegram_bot_id,encrypted_token FROM tenant_bots WHERE status NOT IN ('disabled','revoked') ORDER BY id",
            [],
            |r| {
                Ok(TenantBotRuntimeRecord {
                    bot_record_id: r.get(0)?,
                    tenant_id: r.get(1)?,
                    telegram_bot_id: r.get(2)?,
                    encrypted_token: r.get(3)?,
                })
            },
        )
    }

    pub fn tenant_bot_update_offset(&self, bot_record_id: i64) -> i64 {
        self.one(
            "SELECT update_offset FROM tenant_bot_runtime WHERE tenant_bot_id=?",
            params![bot_record_id],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    pub fn save_tenant_bot_update_offset(&self, bot_record_id: i64, offset: i64) {
        self.exec(
            "INSERT INTO tenant_bot_runtime(tenant_bot_id,update_offset,last_seen_at) VALUES(?,?,?) \
             ON CONFLICT(tenant_bot_id) DO UPDATE SET update_offset=excluded.update_offset,last_seen_at=excluded.last_seen_at,last_error=NULL",
            params![bot_record_id, offset.max(0), now_iso()],
        );
    }

    pub fn touch_tenant_user(
        &self,
        tenant_id: i64,
        user_id: i64,
        first_name: &str,
        username: &str,
    ) -> bool {
        if tenant_id <= 0 || user_id <= 0 {
            return false;
        }
        let now = now_iso();
        let first_name: String = first_name.chars().take(128).collect();
        let username: String = username.trim_start_matches('@').chars().take(64).collect();
        self.exec(
            "INSERT INTO tenant_users(tenant_id,telegram_user_id,first_name,username,created_at,last_seen) VALUES(?,?,?,?,?,?) \
             ON CONFLICT(tenant_id,telegram_user_id) DO UPDATE SET first_name=excluded.first_name,username=excluded.username,last_seen=excluded.last_seen",
            params![tenant_id, user_id, first_name, username, now, now],
        ) == 1 || self.one(
            "SELECT 1 FROM tenant_users WHERE tenant_id=? AND telegram_user_id=?",
            params![tenant_id, user_id],
            |r| r.get::<_, i64>(0),
        )
        .is_some()
    }

    pub fn tenant_user_info(&self, tenant_id: i64, user_id: i64) -> Option<Value> {
        self.one(
            "SELECT first_name,username,is_banned FROM tenant_users WHERE tenant_id=? AND telegram_user_id=?",
            params![tenant_id, user_id],
            |r| {
                Ok(json!({
                    "first_name": r.get::<_, String>(0)?,
                    "username": r.get::<_, String>(1)?,
                    "is_banned": r.get::<_, i64>(2)? != 0
                }))
            },
        )
    }

    pub fn tenant_active_order_count(&self, tenant_id: i64, user_id: i64) -> i64 {
        self.one(
            "SELECT COUNT(*) FROM tenant_orders WHERE tenant_id=? AND telegram_user_id=? AND status='active'",
            params![tenant_id, user_id],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    pub fn has_tenant_number_assignment(&self, raw_number: &str) -> bool {
        let number = normalize_phone_number(raw_number);
        if number.is_empty() {
            return false;
        }
        self.one(
            "SELECT 1 FROM phone_numbers WHERE number=? AND status='assigned' AND assigned_tenant_id IS NOT NULL",
            params![number],
            |r| r.get::<_, i64>(0),
        )
        .is_some()
    }

    /// Resolve an active shared-number reservation to its one customer bot and channel.
    pub fn tenant_otp_route(&self, raw_number: &str) -> Option<TenantOtpRoute> {
        let number = normalize_phone_number(raw_number);
        if number.is_empty() {
            return None;
        }
        self.one(
            "SELECT o.telegram_user_id,b.telegram_bot_id,b.encrypted_token,c.chat_id,p.service,p.country,p.number \
             FROM phone_numbers p \
             JOIN tenant_orders o ON o.phone_number_id=p.id AND o.tenant_id=p.assigned_tenant_id \
             JOIN tenant_bots b ON b.tenant_id=o.tenant_id \
             LEFT JOIN tenant_channels c ON c.tenant_bot_id=b.id AND c.status='verified' \
             WHERE p.number=? AND p.status='assigned' AND o.status='active' AND b.status NOT IN ('disabled','revoked') \
             ORDER BY o.id DESC LIMIT 1",
            params![number],
            |r| {
                Ok(TenantOtpRoute {
                    telegram_user_id: r.get(0)?,
                    telegram_bot_id: r.get(1)?,
                    encrypted_token: r.get(2)?,
                    channel_id: r.get(3)?,
                    service: r.get(4)?,
                    country: r.get(5)?,
                    number: r.get(6)?,
                })
            },
        )
    }

    pub fn tenant_bots_for_owner(&self, owner_user_id: i64) -> Vec<Value> {
        self.all(
            "SELECT b.id,b.telegram_bot_id,b.username,b.status,b.created_at,c.chat_id,c.title,c.status \
             FROM tenant_bots b JOIN tenants t ON t.id=b.tenant_id \
             LEFT JOIN tenant_channels c ON c.tenant_bot_id=b.id \
             WHERE t.owner_user_id=? ORDER BY b.id DESC",
            params![owner_user_id],
            |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "telegram_bot_id": r.get::<_, i64>(1)?,
                    "username": r.get::<_, String>(2)?,
                    "status": r.get::<_, String>(3)?,
                    "created_at": r.get::<_, String>(4)?,
                    "channel_id": r.get::<_, Option<i64>>(5)?,
                    "channel_title": r.get::<_, Option<String>>(6)?,
                    "channel_status": r.get::<_, Option<String>>(7)?
                }))
            },
        )
    }

    /// Recent orders belonging to every bot owned by this Telegram account.
    /// OTP message contents are deliberately excluded from this owner-facing view.
    pub fn tenant_orders_for_owner(&self, owner_user_id: i64, limit: i64) -> Vec<Value> {
        self.all(
            "SELECT o.id,o.telegram_user_id,o.status,o.created_at,o.completed_at,p.service,p.country,p.number \
             FROM tenant_orders o \
             JOIN tenants t ON t.id=o.tenant_id \
             JOIN phone_numbers p ON p.id=o.phone_number_id \
             WHERE t.owner_user_id=? ORDER BY o.id DESC LIMIT ?",
            params![owner_user_id, limit.clamp(1, 200)],
            |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "telegram_user_id": r.get::<_, i64>(1)?,
                    "status": r.get::<_, String>(2)?,
                    "created_at": r.get::<_, String>(3)?,
                    "completed_at": r.get::<_, Option<String>>(4)?,
                    "service": r.get::<_, String>(5)?,
                    "country": r.get::<_, String>(6)?,
                    "number": r.get::<_, String>(7)?
                }))
            },
        )
    }

    /// Recent orders belonging to one user inside one customer tenant.
    pub fn tenant_orders_for_user(&self, tenant_id: i64, user_id: i64, limit: i64) -> Vec<Value> {
        self.all(
            "SELECT o.id,o.status,o.created_at,p.service,p.country,p.number FROM tenant_orders o JOIN phone_numbers p ON p.id=o.phone_number_id WHERE o.tenant_id=? AND o.telegram_user_id=? ORDER BY o.id DESC LIMIT ?",
            params![tenant_id, user_id, limit.clamp(1, 20)],
            |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "status": r.get::<_, String>(1)?,
                    "created_at": r.get::<_, String>(2)?,
                    "service": r.get::<_, String>(3)?,
                    "country": r.get::<_, String>(4)?,
                    "number": r.get::<_, String>(5)?
                }))
            },
        )
    }

    /// Platform-owner list; tokens and encrypted credentials are never selected.
    pub fn all_tenant_bots(&self) -> Vec<Value> {
        self.all(
            "SELECT b.id,b.telegram_bot_id,b.username,b.status,b.created_at,t.owner_user_id,c.chat_id,c.title,c.status \
             FROM tenant_bots b JOIN tenants t ON t.id=b.tenant_id \
             LEFT JOIN tenant_channels c ON c.tenant_bot_id=b.id ORDER BY b.id DESC",
            [],
            |r| {
                Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "telegram_bot_id": r.get::<_, i64>(1)?,
                    "username": r.get::<_, String>(2)?,
                    "status": r.get::<_, String>(3)?,
                    "created_at": r.get::<_, String>(4)?,
                    "owner_user_id": r.get::<_, i64>(5)?,
                    "channel_id": r.get::<_, Option<i64>>(6)?,
                    "channel_title": r.get::<_, Option<String>>(7)?,
                    "channel_status": r.get::<_, Option<String>>(8)?
                }))
            },
        )
    }

    /// Credential retrieval is restricted to backend code; never serialize this row.
    pub fn tenant_bot_secret_for_owner(
        &self,
        owner_user_id: i64,
        bot_record_id: i64,
    ) -> Option<(i64, String)> {
        self.one(
            "SELECT b.telegram_bot_id,b.encrypted_token FROM tenant_bots b \
             JOIN tenants t ON t.id=b.tenant_id WHERE t.owner_user_id=? AND b.id=? AND b.status NOT IN ('disabled','revoked')",
            params![owner_user_id, bot_record_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
    }

    pub fn save_tenant_channel(
        &self,
        owner_user_id: i64,
        bot_record_id: i64,
        chat_id: i64,
        title: &str,
        invite_link: &str,
    ) -> Result<(), String> {
        let now = now_iso();
        let title: String = title.trim().chars().take(160).collect();
        let invite_link: String = invite_link.trim().chars().take(300).collect();
        let conn = self.lock();
        let tenant_bot_id: Option<i64> = conn
            .query_row(
                "SELECT b.id FROM tenant_bots b JOIN tenants t ON t.id=b.tenant_id \
                 WHERE t.owner_user_id=? AND b.id=? AND b.status NOT IN ('disabled','revoked')",
                params![owner_user_id, bot_record_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if tenant_bot_id.is_none() {
            return Err("Bot not found for this customer.".into());
        }
        conn.execute(
            "INSERT INTO tenant_channels(tenant_bot_id,chat_id,title,invite_link,status,verified_at,created_at) \
             VALUES(?,?,?,?,'verified',?,?) \
             ON CONFLICT(tenant_bot_id) DO UPDATE SET chat_id=excluded.chat_id,title=excluded.title,invite_link=excluded.invite_link,status='verified',verified_at=excluded.verified_at",
            params![bot_record_id, chat_id, title, invite_link, now, now],
        )
        .map_err(|e| {
            if e.to_string().contains("UNIQUE") {
                "This channel is already connected to another bot.".to_string()
            } else {
                e.to_string()
            }
        })?;
        Ok(())
    }

    pub fn set_tenant_bot_status_checked(
        &self,
        bot_record_id: i64,
        status: &str,
    ) -> Result<(), String> {
        let status = if matches!(
            status,
            "connected_pending_runtime"
                | "runtime_starting"
                | "runtime_running"
                | "disabled"
                | "revoked"
                | "error"
        ) {
            status
        } else {
            "error"
        };
        let conn = self.lock();
        let changed = conn
            .execute(
                "UPDATE tenant_bots SET status=? WHERE id=?",
                params![status, bot_record_id],
            )
            .map_err(|error| format!("Cannot save customer bot status: {error}"))?;
        if changed == 1 {
            Ok(())
        } else {
            Err("Customer bot record was not found.".into())
        }
    }

    pub fn set_tenant_bot_status(&self, bot_record_id: i64, status: &str) {
        let status = if matches!(
            status,
            "connected_pending_runtime"
                | "runtime_starting"
                | "runtime_running"
                | "disabled"
                | "revoked"
                | "error"
        ) {
            status
        } else {
            "error"
        };
        self.exec(
            "UPDATE tenant_bots SET status=? WHERE id=?",
            params![status, bot_record_id],
        );
    }

    fn default_tenant_menu() -> Value {
        json!({
            "welcome_text": "Welcome! Choose an option below to continue.",
            "menus": [{
                "id": "main",
                "title_en": "Main menu",
                "title_dr": "منوی اصلی",
                "buttons": [
                    {"id":"get_number","label_en":"📲 Get a number","label_dr":"📲 دریافت شماره","action":"get_numbers","value":"","enabled":true},
                    {"id":"help","label_en":"❓ Help","label_dr":"❓ راهنما","action":"help","value":"","enabled":true}
                ]
            }]
        })
    }

    pub fn tenant_menu_for_owner(&self, owner_user_id: i64) -> Value {
        let raw = self.one(
            "SELECT b.menu_json FROM tenant_bots b JOIN tenants t ON t.id=b.tenant_id WHERE t.owner_user_id=? AND b.status NOT IN ('revoked')",
            params![owner_user_id],
            |r| r.get::<_, String>(0),
        );
        raw.and_then(|value| serde_json::from_str::<Value>(&value).ok())
            .filter(Value::is_object)
            .map(Self::upgrade_tenant_menu)
            .unwrap_or_else(Self::default_tenant_menu)
    }

    pub fn tenant_menu_for_bot(&self, bot_record_id: i64) -> Value {
        let raw = self.one(
            "SELECT menu_json FROM tenant_bots WHERE id=? AND status NOT IN ('disabled','revoked')",
            params![bot_record_id],
            |r| r.get::<_, String>(0),
        );
        raw.and_then(|value| serde_json::from_str::<Value>(&value).ok())
            .filter(Value::is_object)
            .map(Self::upgrade_tenant_menu)
            .unwrap_or_else(Self::default_tenant_menu)
    }

    fn upgrade_tenant_menu(mut menu: Value) -> Value {
        if menu.get("menus").and_then(Value::as_array).is_some() {
            return menu;
        }
        let get_number = menu
            .get("get_number_label")
            .and_then(Value::as_str)
            .unwrap_or("📲 Get a number")
            .to_string();
        let help = menu
            .get("help_label")
            .and_then(Value::as_str)
            .unwrap_or("❓ Help")
            .to_string();
        if let Some(object) = menu.as_object_mut() {
            object.remove("get_number_label");
            object.remove("help_label");
            object.insert("menus".into(), json!([{
                "id":"main",
                "title_en":"Main menu",
                "title_dr":"منوی اصلی",
                "buttons":[
                    {"id":"get_number","label_en":get_number,"label_dr":get_number,"action":"get_numbers","value":"","enabled":true},
                    {"id":"help","label_en":help,"label_dr":help,"action":"help","value":"","enabled":true}
                ]
            }]));
        }
        menu
    }

    /// Persist the full customer-owned menu tree. Only safe built-in actions are accepted;
    /// arbitrary Telegram callback payloads are never stored or executed.
    pub fn save_tenant_menu(&self, owner_user_id: i64, payload: &Value) -> Result<Value, String> {
        let clean = |value: &str, max: usize| -> String {
            value
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(max)
                .collect()
        };
        let welcome = payload
            .get("welcome_text")
            .and_then(Value::as_str)
            .unwrap_or("");
        let welcome = clean(welcome, 600);
        if welcome.is_empty() {
            return Err("Welcome message cannot be empty.".into());
        }
        let menus = payload
            .get("menus")
            .and_then(Value::as_array)
            .ok_or_else(|| "Menu list is required.".to_string())?;
        if menus.is_empty() || menus.len() > 12 {
            return Err("Create between 1 and 12 menus.".into());
        }
        let mut ids = std::collections::HashSet::new();
        for menu in menus {
            let id = menu.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty()
                || id.len() > 24
                || !id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                || !ids.insert(id.to_string())
            {
                return Err(
                    "Menu IDs must be unique, 1–24 characters, using letters, numbers, _ or -."
                        .into(),
                );
            }
        }
        let mut normalized = Vec::new();
        for menu in menus {
            let id = menu["id"].as_str().unwrap_or("");
            let title_en = clean(
                menu.get("title_en").and_then(Value::as_str).unwrap_or(""),
                48,
            );
            let title_dr = clean(
                menu.get("title_dr").and_then(Value::as_str).unwrap_or(""),
                48,
            );
            if title_en.is_empty() && title_dr.is_empty() {
                return Err(format!("Menu {id} needs an English or Dari title."));
            }
            let buttons = menu
                .get("buttons")
                .and_then(Value::as_array)
                .ok_or_else(|| format!("Menu {id} has an invalid button list."))?;
            if buttons.len() > 20 {
                return Err(format!("Menu {id} can contain at most 20 buttons."));
            }
            let mut clean_buttons = Vec::new();
            let mut button_ids = std::collections::HashSet::new();
            for button in buttons {
                let button_id = button.get("id").and_then(Value::as_str).unwrap_or("");
                let label_en = clean(
                    button.get("label_en").and_then(Value::as_str).unwrap_or(""),
                    48,
                );
                let label_dr = clean(
                    button.get("label_dr").and_then(Value::as_str).unwrap_or(""),
                    48,
                );
                let action = button.get("action").and_then(Value::as_str).unwrap_or("");
                let value = clean(
                    button.get("value").and_then(Value::as_str).unwrap_or(""),
                    400,
                );
                let enabled = button
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                if button_id.is_empty()
                    || button_id.len() > 24
                    || !button_id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    || !button_ids.insert(button_id.to_string())
                {
                    return Err(
                        "Button IDs must use letters, numbers, _ or - (max 24 characters).".into(),
                    );
                }
                if label_en.is_empty() && label_dr.is_empty() {
                    return Err(format!(
                        "Button {button_id} needs an English or Dari label."
                    ));
                }
                if !matches!(
                    action,
                    "get_numbers" | "help" | "orders" | "submenu" | "text" | "url"
                ) {
                    return Err(format!("Button {button_id} uses an unsupported action."));
                }
                match action {
                    "submenu" if !ids.contains(&value) => {
                        return Err(format!(
                            "Button {button_id} points to a menu that does not exist."
                        ))
                    }
                    "text" if value.is_empty() => {
                        return Err(format!("Button {button_id} needs reply text."))
                    }
                    "url" if !value.starts_with("https://") || value.len() > 400 => {
                        return Err(format!("Button {button_id} needs a secure https URL."))
                    }
                    _ => {}
                }
                clean_buttons.push(json!({
                    "id": button_id, "label_en": label_en, "label_dr": label_dr,
                    "action": action, "value": value, "enabled": enabled
                }));
            }
            normalized.push(json!({
                "id": id, "title_en": title_en, "title_dr": title_dr, "buttons": clean_buttons
            }));
        }
        let root_exists = normalized.iter().any(|menu| menu["id"] == "main");
        if !root_exists {
            return Err("Keep a menu with ID 'main' as the welcome menu.".into());
        }
        let value = json!({"welcome_text": welcome, "menus": normalized});
        let changed = self.exec(
            "UPDATE tenant_bots SET menu_json=? WHERE id=(SELECT b.id FROM tenant_bots b JOIN tenants t ON t.id=b.tenant_id WHERE t.owner_user_id=? AND b.status NOT IN ('revoked') LIMIT 1)",
            params![value.to_string(), owner_user_id],
        );
        if changed == 1 {
            Ok(value)
        } else {
            Err("Connect a customer bot before saving its menu.".into())
        }
    }

    /// Read the public identity/status of a tenant bot; never returns its token.
    pub fn tenant_bot_identity(&self, bot_record_id: i64) -> Option<(i64, i64, String)> {
        self.one(
            "SELECT tenant_id,telegram_bot_id,status FROM tenant_bots WHERE id=?",
            params![bot_record_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }

    /// Re-enable only a previously disabled bot. Revoked bots must be connected again.
    pub fn enable_tenant_bot(&self, bot_record_id: i64) -> Option<(i64, i64, String)> {
        let conn = self.lock();
        let changed = conn
            .execute(
                "UPDATE tenant_bots SET status='connected_pending_runtime' WHERE id=? AND status='disabled'",
                params![bot_record_id],
            )
            .ok()?;
        if changed != 1 {
            return None;
        }
        conn.query_row(
            "SELECT tenant_id,telegram_bot_id,encrypted_token FROM tenant_bots WHERE id=?",
            params![bot_record_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .ok()
        .flatten()
    }

    /// Permanently revoke a customer bot connection while preserving an audit row.
    /// Active orders are cancelled and their numbers returned to shared stock.
    pub fn revoke_tenant_bot(&self, bot_record_id: i64) -> Option<i64> {
        let mut conn = self.lock();
        let tx = conn.transaction().ok()?;
        let (tenant_id, telegram_bot_id): (i64, i64) = tx
            .query_row(
                "SELECT tenant_id,telegram_bot_id FROM tenant_bots WHERE id=? AND status!='revoked'",
                params![bot_record_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()??;
        let now = now_iso();
        tx.execute(
            "UPDATE tenant_orders SET status='cancelled',completed_at=? WHERE tenant_id=? AND status='active'",
            params![now, tenant_id],
        )
        .ok()?;
        tx.execute(
            "UPDATE phone_numbers SET status='available',assigned_user_id=NULL,assigned_tenant_id=NULL,assigned_at=NULL WHERE assigned_tenant_id=? AND status='assigned'",
            params![tenant_id],
        )
        .ok()?;
        tx.execute(
            "UPDATE tenant_channels SET status='revoked' WHERE tenant_bot_id=?",
            params![bot_record_id],
        )
        .ok()?;
        tx.execute(
            "UPDATE tenant_bots SET status='revoked',encrypted_token='' WHERE id=?",
            params![bot_record_id],
        )
        .ok()?;
        tx.commit().ok()?;
        Some(telegram_bot_id)
    }

    pub fn tenant_bot_status(&self, bot_record_id: i64) -> Option<String> {
        self.one(
            "SELECT status FROM tenant_bots WHERE id=?",
            params![bot_record_id],
            |r| r.get(0),
        )
    }

    /// Assign from the shared pool while tagging the customer tenant atomically.
    pub fn assign_phone_number_for_tenant(
        &self,
        number_id: i64,
        user_id: i64,
        tenant_id: i64,
    ) -> bool {
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return false,
        };
        let tenant_active = tx
            .query_row(
                "SELECT 1 FROM tenants t JOIN tenant_bots b ON b.tenant_id=t.id WHERE t.id=? AND t.status='active' AND b.status NOT IN ('disabled','revoked')",
                params![tenant_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
            .is_some();
        if !tenant_active {
            let _ = tx.rollback();
            return false;
        }
        let changed = tx
            .execute(
                "UPDATE phone_numbers SET status='assigned',assigned_user_id=?,assigned_tenant_id=?,assigned_at=? \
                 WHERE id=? AND status='available'",
                params![user_id, tenant_id, now_iso(), number_id],
            )
            .unwrap_or(0);
        if changed != 1 {
            let _ = tx.rollback();
            return false;
        }
        let inserted = tx
            .execute(
                "INSERT INTO tenant_orders(tenant_id,telegram_user_id,phone_number_id,status,created_at) VALUES(?,?,?,'active',?)",
                params![tenant_id, user_id, number_id, now_iso()],
            )
            .unwrap_or(0);
        if inserted != 1 {
            let _ = tx.rollback();
            return false;
        }
        tx.commit().is_ok()
    }

    pub fn tenant_id_for_owner(&self, owner_user_id: i64) -> Option<i64> {
        self.one(
            "SELECT id FROM tenants WHERE owner_user_id=? AND status='active'",
            params![owner_user_id],
            |r| r.get(0),
        )
    }

    // ---------- points / referrals ----------
    pub fn ensure_owner_points(&self, owner_id: i64, initial_points: i64) {
        if self.get_setting(OWNER_POINTS_GRANT_KEY, "") == "1" {
            return;
        }
        let now = now_iso();
        let conn = self.lock();
        let _ = conn.execute(
            "INSERT OR IGNORE INTO users(id,first_name,username,joined_at,last_seen,points) VALUES(?,?,?,?,?,0)",
            params![owner_id, "Bot owner", "", now, now],
        );
        let current: i64 = conn
            .query_row(
                "SELECT COALESCE(points,0) FROM users WHERE id=?",
                params![owner_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let bonus = (initial_points - current).max(0);
        if bonus > 0 {
            let _ = conn.execute(
                "UPDATE users SET points = points + ? WHERE id = ?",
                params![bonus, owner_id],
            );
            let _ = conn.execute(
                "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,'owner_100000_bonus',?,?)",
                params![owner_id, bonus, owner_id, now],
            );
        }
        let _ = conn.execute(
            "INSERT INTO settings(key,value) VALUES(?, '1') \
             ON CONFLICT(key) DO UPDATE SET value='1'",
            params![OWNER_POINTS_GRANT_KEY],
        );
        drop(conn);
    }

    pub fn claim_daily_points(&self, user_id: i64, amount: i64) -> (bool, i64) {
        if amount <= 0 || amount > 1_000_000_000 {
            return (false, self.get_user(user_id).map(|u| u.points).unwrap_or(0));
        }
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let key = format!("daily_points:{user_id}");
        let now = now_iso();
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(tx) => tx,
            Err(_) => return (false, 0),
        };
        let user: Option<(i64, i64)> = match tx
            .query_row(
                "SELECT points,is_banned FROM users WHERE id=?",
                params![user_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
        {
            Ok(user) => user,
            Err(_) => return (false, 0),
        };
        let Some((balance, is_banned)) = user else {
            return (false, 0);
        };
        if is_banned != 0 {
            return (false, balance);
        }
        let claimed: Option<String> = match tx
            .query_row(
                "SELECT value FROM settings WHERE key=?",
                params![key],
                |r| r.get(0),
            )
            .optional()
        {
            Ok(value) => value,
            Err(_) => return (false, balance),
        };
        if claimed.as_deref() == Some(today.as_str()) {
            return (false, balance);
        }
        if tx
            .execute(
                "UPDATE users SET points=points+? WHERE id=?",
                params![amount, user_id],
            )
            .unwrap_or(0)
            != 1
        {
            return (false, balance);
        }
        let new_balance: i64 = match tx.query_row(
            "SELECT points FROM users WHERE id=?",
            params![user_id],
            |r| r.get(0),
        ) {
            Ok(value) => value,
            Err(_) => return (false, balance),
        };
        if tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,'daily_bonus',?,?)",
            params![user_id, amount, user_id, now],
        ).is_err() {
            return (false, balance);
        }
        if tx.execute(
            "INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, today],
        ).is_err() {
            return (false, balance);
        }
        if tx.commit().is_err() {
            return (false, balance);
        }
        (true, new_balance)
    }

    pub fn adjust_points(
        &self,
        user_id: i64,
        delta: i64,
        reason: &str,
        actor_id: Option<i64>,
    ) -> bool {
        if delta == 0 || delta.abs() > 1_000_000_000 || self.get_user(user_id).is_none() {
            return false;
        }
        let now = now_iso();
        let conn = self.lock();
        let changed = if delta < 0 {
            conn.execute(
                "UPDATE users SET points = points + ? WHERE id = ? AND points >= ?",
                params![delta, user_id, -delta],
            )
            .unwrap_or(0)
                == 1
        } else {
            conn.execute(
                "UPDATE users SET points = points + ? WHERE id = ?",
                params![delta, user_id],
            )
            .unwrap_or(0)
                == 1
        };
        if changed {
            let _ = conn.execute(
                "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,?,?)",
                params![
                    user_id,
                    delta,
                    reason.chars().take(100).collect::<String>(),
                    actor_id,
                    now
                ],
            );
        }
        changed
    }

    pub fn adjust_points_idempotent(
        &self,
        actor_id: i64,
        user_id: i64,
        delta: i64,
        reason: &str,
        key: &str,
        request_hash: &str,
    ) -> Result<bool, String> {
        if delta == 0 || delta.abs() > 1_000_000_000 {
            return Ok(false);
        }
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT request_hash,response_json FROM operation_idempotency WHERE user_id=? AND operation='admin_points_adjustment' AND idempotency_key=?",
                params![actor_id, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((stored_hash, response)) = existing {
            if stored_hash != request_hash {
                return Err(
                    "This admin adjustment key was already used for a different change.".into(),
                );
            }
            return serde_json::from_str(&response).map_err(|e| e.to_string());
        }

        let changed = if delta < 0 {
            tx.execute(
                "UPDATE users SET points=points+? WHERE id=? AND points>=?",
                params![delta, user_id, -delta],
            )
        } else {
            tx.execute(
                "UPDATE users SET points=points+? WHERE id=?",
                params![delta, user_id],
            )
        }
        .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Ok(false);
        }
        let now = now_iso();
        tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,?,?)",
            params![
                user_id,
                delta,
                reason.chars().take(100).collect::<String>(),
                actor_id,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO operation_idempotency(user_id,operation,idempotency_key,request_hash,response_json,created_at) VALUES(?,'admin_points_adjustment',?,?,'true',?)",
            params![actor_id, key, request_hash, now],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn transfer_points(&self, sender_id: i64, recipient_id: i64, amount: i64) -> bool {
        if sender_id == recipient_id || amount <= 0 || amount > 1_000_000_000 {
            return false;
        }
        let (Some(sender), Some(recipient)) =
            (self.get_user(sender_id), self.get_user(recipient_id))
        else {
            return false;
        };
        if sender.is_banned || recipient.is_banned {
            return false;
        }
        let now = now_iso();
        let mut conn = self.lock();
        let tx = match conn.transaction() {
            Ok(t) => t,
            Err(_) => return false,
        };
        let taken = tx
            .execute(
                "UPDATE users SET points = points - ? WHERE id = ? AND points >= ?",
                params![amount, sender_id, amount],
            )
            .unwrap_or(0);
        if taken != 1 {
            let _ = tx.rollback();
            return false;
        }
        let _ = tx.execute(
            "UPDATE users SET points = points + ? WHERE id = ?",
            params![amount, recipient_id],
        );
        let _ = tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,?,?)",
            params![
                sender_id,
                -amount,
                format!("transfer_to:{recipient_id}"),
                recipient_id,
                now
            ],
        );
        let _ = tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,?,?)",
            params![
                recipient_id,
                amount,
                format!("transfer_from:{sender_id}"),
                sender_id,
                now
            ],
        );
        tx.commit().is_ok()
    }

    pub fn transfer_points_idempotent(
        &self,
        sender_id: i64,
        recipient_id: i64,
        amount: i64,
        key: &str,
        request_hash: &str,
    ) -> Result<bool, String> {
        if sender_id == recipient_id || amount <= 0 || amount > 1_000_000_000 {
            return Ok(false);
        }
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let existing: Option<(String, String)> = tx
            .query_row(
                "SELECT request_hash,response_json FROM operation_idempotency WHERE user_id=? AND operation='points_transfer' AND idempotency_key=?",
                params![sender_id, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((stored_hash, response)) = existing {
            if stored_hash != request_hash {
                return Err("This transfer key was already used for a different transfer.".into());
            }
            return serde_json::from_str(&response).map_err(|e| e.to_string());
        }

        let sender_banned: Option<i64> = tx
            .query_row(
                "SELECT is_banned FROM users WHERE id=?",
                params![sender_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let recipient_banned: Option<i64> = tx
            .query_row(
                "SELECT is_banned FROM users WHERE id=?",
                params![recipient_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if sender_banned.unwrap_or(1) != 0 || recipient_banned.unwrap_or(1) != 0 {
            return Ok(false);
        }

        let taken = tx
            .execute(
                "UPDATE users SET points=points-? WHERE id=? AND points>=?",
                params![amount, sender_id, amount],
            )
            .map_err(|e| e.to_string())?;
        if taken != 1 {
            return Ok(false);
        }
        let credited = tx
            .execute(
                "UPDATE users SET points=points+? WHERE id=?",
                params![amount, recipient_id],
            )
            .map_err(|e| e.to_string())?;
        if credited != 1 {
            return Ok(false);
        }
        let now = now_iso();
        tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,?,?)",
            params![
                sender_id,
                -amount,
                format!("transfer_to:{recipient_id}"),
                recipient_id,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,?,?)",
            params![
                recipient_id,
                amount,
                format!("transfer_from:{sender_id}"),
                sender_id,
                now
            ],
        )
        .map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO operation_idempotency(user_id,operation,idempotency_key,request_hash,response_json,created_at) VALUES(?,'points_transfer',?,?,'true',?)",
            params![sender_id, key, request_hash, now],
        )
        .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn points_history(&self, user_id: i64, limit: i64) -> Vec<LedgerEntry> {
        self.all(
            "SELECT delta,reason,actor_id,created_at FROM points_ledger WHERE user_id=? ORDER BY id DESC LIMIT ?",
            params![user_id, limit.clamp(1, 50)],
            |r| {
                Ok(LedgerEntry {
                    delta: r.get(0)?,
                    reason: r.get(1)?,
                    actor_id: r.get(2).ok().flatten(),
                    created_at: r.get(3)?,
                })
            },
        )
    }

    // ---------- API keys ----------
    pub fn list_api_keys(&self) -> Vec<ApiKeyRow> {
        self.all(
            "SELECT id,name,active,created_at FROM api_keys ORDER BY id",
            [],
            |r| {
                Ok(ApiKeyRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    api_key: String::new(),
                    active: r.get::<_, i64>(2)? != 0,
                    created_at: r.get(3)?,
                })
            },
        )
    }

    pub fn list_active_api_keys(&self) -> Vec<ApiKeyRow> {
        self.all(
            "SELECT id,name,api_key,active FROM api_keys WHERE active=1 ORDER BY id",
            [],
            |r| {
                Ok(ApiKeyRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    api_key: r.get(2)?,
                    active: r.get::<_, i64>(3)? != 0,
                    created_at: String::new(),
                })
            },
        )
    }

    pub fn add_api_key(&self, name: &str, api_key: &str) -> bool {
        self.exec(
            "INSERT INTO api_keys(name,api_key,active,created_at) VALUES(?,?,1,?)",
            params![
                name.chars().take(60).collect::<String>(),
                api_key.trim(),
                now_iso()
            ],
        ) == 1
    }

    pub fn toggle_api_key(&self, key_id: i64) -> usize {
        self.exec(
            "UPDATE api_keys SET active=CASE active WHEN 1 THEN 0 ELSE 1 END WHERE id=?",
            params![key_id],
        )
    }

    pub fn delete_api_key(&self, key_id: i64) -> usize {
        self.exec("DELETE FROM api_keys WHERE id=?", params![key_id])
    }

    // ---------- crypto deposits ----------
    const CRYPTO_COLUMNS: &'static str = "id,user_id,reference,provider_payment_id,price_cents,\
         pay_currency,pay_address,pay_amount,status,credited_points,created_at,expires_at";

    pub fn create_crypto_invoice(
        &self,
        user_id: i64,
        reference: &str,
        price_cents: i64,
        pay_currency: &str,
        expires_at: &str,
    ) -> Result<i64, String> {
        let now = now_iso();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO crypto_invoices(user_id,reference,price_cents,pay_currency,status,created_at,updated_at,expires_at) \
             VALUES(?,?,?,?,'waiting',?,?,?)",
            params![user_id, reference, price_cents, pay_currency, now, now, expires_at],
        )
        .map_err(|e| e.to_string())?;
        Ok(conn.last_insert_rowid())
    }

    /// Store the provider's payment id and deposit address. Only a waiting
    /// invoice without a provider payment can be attached, so a second call
    /// cannot move an invoice to a different address.
    pub fn attach_crypto_payment(
        &self,
        reference: &str,
        provider_payment_id: &str,
        pay_address: &str,
        pay_amount: &str,
    ) -> bool {
        self.exec(
            "UPDATE crypto_invoices SET provider_payment_id=?,pay_address=?,pay_amount=?,updated_at=? \
             WHERE reference=? AND status='waiting' AND provider_payment_id=''",
            params![provider_payment_id, pay_address, pay_amount, now_iso(), reference],
        ) == 1
    }

    pub fn crypto_invoice(&self, reference: &str) -> Option<CryptoInvoice> {
        self.one(
            &format!(
                "SELECT {} FROM crypto_invoices WHERE reference=?",
                Db::CRYPTO_COLUMNS
            ),
            params![reference],
            crypto_invoice_from_row,
        )
    }

    pub fn open_crypto_invoices(&self, limit: i64) -> Vec<CryptoInvoice> {
        self.all(
            &format!(
                "SELECT {} FROM crypto_invoices WHERE status IN ('waiting','confirming') ORDER BY id ASC LIMIT ?",
                Db::CRYPTO_COLUMNS
            ),
            params![limit.clamp(1, 200)],
            crypto_invoice_from_row,
        )
    }

    /// Invoices the poller must keep checking. An underpaid invoice stays
    /// here until it expires, so a customer who sends the rest of the amount
    /// is still credited.
    pub fn crypto_invoices_for_recheck(&self, limit: i64) -> Vec<CryptoInvoice> {
        self.all(
            &format!(
                "SELECT {} FROM crypto_invoices WHERE status IN ('waiting','confirming','underpaid') ORDER BY id ASC LIMIT ?",
                Db::CRYPTO_COLUMNS
            ),
            params![limit.clamp(1, 200)],
            crypto_invoice_from_row,
        )
    }

    pub fn open_crypto_invoices_for_user(&self, user_id: i64) -> i64 {
        self.one(
            "SELECT COUNT(*) FROM crypto_invoices WHERE user_id=? AND status IN ('waiting','confirming')",
            params![user_id],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
    }

    /// The caller's own unsettled invoices, newest first, so the Mini App can
    /// show a deposit address again after it was closed.
    pub fn client_crypto_invoices(&self, user_id: i64, limit: i64) -> Vec<CryptoInvoice> {
        self.all(
            &format!(
                "SELECT {} FROM crypto_invoices WHERE user_id=? AND status IN ('waiting','confirming','underpaid') ORDER BY id DESC LIMIT ?",
                Db::CRYPTO_COLUMNS
            ),
            params![user_id, limit.clamp(1, 20)],
            crypto_invoice_from_row,
        )
    }

    pub fn last_crypto_invoice_at(&self, user_id: i64) -> Option<String> {
        self.one(
            "SELECT created_at FROM crypto_invoices WHERE user_id=? ORDER BY id DESC LIMIT 1",
            params![user_id],
            |r| r.get::<_, String>(0),
        )
    }

    /// Invoices support must look at: a held deposit (banned owner) or a
    /// payment that did not cover the invoice.
    pub fn review_crypto_invoices(&self, limit: i64) -> Vec<CryptoInvoice> {
        self.all(
            &format!(
                "SELECT {} FROM crypto_invoices WHERE status IN ('held','underpaid') ORDER BY id DESC LIMIT ?",
                Db::CRYPTO_COLUMNS
            ),
            params![limit.clamp(1, 50)],
            crypto_invoice_from_row,
        )
    }

    /// Closed invoices for the owner's history: settled ones and rejected ones,
    /// newest first.
    pub fn crypto_invoice_history(&self, limit: i64, offset: i64) -> Vec<CryptoInvoice> {
        self.all(
            &format!(
                "SELECT {} FROM crypto_invoices WHERE status IN ('credited','failed') ORDER BY id DESC LIMIT ? OFFSET ?",
                Db::CRYPTO_COLUMNS
            ),
            params![limit.clamp(1, 50), offset.max(0)],
            crypto_invoice_from_row,
        )
    }

    pub fn crypto_history_count(&self) -> i64 {
        self.one(
            "SELECT COUNT(*) FROM crypto_invoices WHERE status IN ('credited','failed')",
            params![],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0)
    }

    /// Move an invoice to a non-final state. A credited invoice never moves.
    pub fn set_crypto_invoice_status(&self, reference: &str, status: &str) -> bool {
        if !matches!(
            status,
            "waiting" | "confirming" | "expired" | "failed" | "underpaid" | "held"
        ) {
            return false;
        }
        self.exec(
            "UPDATE crypto_invoices SET status=?,updated_at=? WHERE reference=? AND status<>'credited'",
            params![status, now_iso(), reference],
        ) == 1
    }

    /// Credit a paid invoice exactly once and report the user and new balance.
    /// A banned user's invoice is held for review instead of credited.
    pub fn credit_crypto_invoice(
        &self,
        reference: &str,
        points: i64,
    ) -> Result<Option<(i64, i64)>, String> {
        if !(1..=1_000_000_000).contains(&points) {
            return Ok(None);
        }
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let row: Option<(i64, i64, String)> = tx
            .query_row(
                "SELECT id,user_id,status FROM crypto_invoices WHERE reference=?",
                params![reference],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some((id, user_id, status)) = row else {
            return Ok(None);
        };
        // A credited invoice is settled and a failed (rejected) one was closed
        // by support or the provider; neither may be credited later.
        if status == "credited" || status == "failed" {
            return Ok(None);
        }
        let now = now_iso();
        let banned: Option<i64> = tx
            .query_row(
                "SELECT is_banned FROM users WHERE id=?",
                params![user_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if banned.unwrap_or(1) != 0 {
            tx.execute(
                "UPDATE crypto_invoices SET status='held',updated_at=? WHERE id=? AND status<>'credited'",
                params![now, id],
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(None);
        }
        let updated = tx
            .execute(
                "UPDATE crypto_invoices SET status='credited',credited_points=?,updated_at=? \
                 WHERE id=? AND status<>'credited'",
                params![points, now, id],
            )
            .map_err(|e| e.to_string())?;
        if updated != 1 {
            return Ok(None);
        }
        let changed = tx
            .execute(
                "UPDATE users SET points=points+? WHERE id=?",
                params![points, user_id],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("The deposit owner no longer exists.".into());
        }
        tx.execute(
            "INSERT INTO points_ledger(user_id,delta,reason,actor_id,created_at) VALUES(?,?,?,NULL,?)",
            params![user_id, points, format!("crypto_deposit:{reference}").chars().take(100).collect::<String>(), now],
        )
        .map_err(|e| e.to_string())?;
        let balance: i64 = tx
            .query_row(
                "SELECT points FROM users WHERE id=?",
                params![user_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some((user_id, balance)))
    }

    // ---------- key/value settings ----------
    pub fn get_setting(&self, key: &str, default: &str) -> String {
        self.one(
            "SELECT value FROM settings WHERE key = ?",
            params![key],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|| default.to_string())
    }

    /// Write a consistent snapshot of the live database to `path`. The target
    /// must not exist yet, which is what `VACUUM INTO` requires.
    pub fn backup_to(&self, path: &Path) -> Result<(), String> {
        let target = path.to_string_lossy().to_string();
        let conn = self.lock();
        conn.execute("VACUUM INTO ?1", params![target])
            .map(|_| ())
            .map_err(|e| format!("VACUUM INTO {}: {e}", path.display()))
    }

    // ---------- chat sessions ----------
    /// Wizard/flow state kept across restarts, stored as JSON.
    pub fn load_user_session(&self, user_id: i64) -> Option<String> {
        self.one(
            "SELECT data FROM user_sessions WHERE user_id=?",
            params![user_id],
            |r| r.get(0),
        )
    }

    pub fn save_user_session(&self, user_id: i64, data: &str) {
        self.exec(
            "INSERT INTO user_sessions(user_id,data,updated_at) VALUES(?,?,?) \
             ON CONFLICT(user_id) DO UPDATE SET data=excluded.data, updated_at=excluded.updated_at",
            params![user_id, data, now_iso()],
        );
    }

    // ---------- admin audit log ----------
    pub const AUDIT_KEEP: i64 = 2000;

    /// Record an admin action, keeping only the newest `AUDIT_KEEP` rows.
    pub fn log_action(&self, actor_id: i64, action: &str, detail: &str) {
        let action: String = action.trim().chars().take(80).collect();
        let detail: String = detail.trim().chars().take(200).collect();
        self.exec(
            "INSERT INTO audit_log(actor_id,action,detail,created_at) VALUES(?,?,?,?)",
            params![actor_id, action, detail, now_iso()],
        );
        self.prune_audit(Db::AUDIT_KEEP);
    }

    /// Drop everything but the newest `keep` entries and report how many went.
    pub fn prune_audit(&self, keep: i64) -> usize {
        let keep = keep.max(1);
        self.exec(
            "DELETE FROM audit_log WHERE id <= (SELECT MAX(id) FROM audit_log) - ?",
            params![keep],
        )
    }

    pub fn recent_audit(&self, limit: i64) -> Vec<AuditEntry> {
        self.all(
            "SELECT actor_id, action, detail, created_at FROM audit_log ORDER BY id DESC LIMIT ?",
            params![limit.clamp(1, 100)],
            |r| {
                Ok(AuditEntry {
                    actor_id: r.get(0)?,
                    action: r.get(1)?,
                    detail: r.get(2)?,
                    created_at: r.get(3)?,
                })
            },
        )
    }

    pub fn delete_user_session(&self, user_id: i64) {
        self.exec(
            "DELETE FROM user_sessions WHERE user_id=?",
            params![user_id],
        );
    }

    /// Whether this bot has already completed the supplied Telegram update.
    /// Telegram update IDs are ordered per bot, so one monotonic cursor is enough.
    pub fn telegram_update_processed(&self, bot_id: i64, update_id: i64) -> bool {
        self.one(
            "SELECT 1 FROM telegram_update_cursors WHERE bot_id=? AND last_update_id>=?",
            params![bot_id, update_id],
            |r| r.get::<_, i64>(0),
        )
        .is_some()
    }

    /// Persist a completed update. The bot ID keeps customer bots isolated.
    pub fn mark_telegram_update_processed(&self, bot_id: i64, update_id: i64) -> bool {
        self.exec(
            "INSERT INTO telegram_update_cursors(bot_id,last_update_id,updated_at) VALUES(?,?,?) \
             ON CONFLICT(bot_id) DO UPDATE SET last_update_id=MAX(last_update_id,excluded.last_update_id),updated_at=excluded.updated_at",
            params![bot_id, update_id, now_iso()],
        ) == 1
    }

    pub fn set_setting_checked(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?, ?) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )
        .map(|_| ())
        .map_err(|error| format!("Cannot persist setting {key}: {error}"))
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        self.exec(
            "INSERT INTO settings (key, value) VALUES (?, ?) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        );
    }

    /// Lightweight readiness probe: runs a trivial query to confirm the
    /// connection is still usable.
    /// Test/support hook for statements that are not part of the public API.
    pub fn raw_exec(&self, sql: &str) -> usize {
        self.exec(sql, [])
    }

    /// Schema level this build writes; bumped whenever `open` gains a
    /// migration that changes stored data.
    pub const SCHEMA_VERSION: i64 = 8;

    pub fn schema_version(&self) -> i64 {
        self.one(
            "SELECT COALESCE(MAX(version), 0) FROM schema_version",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0)
    }

    pub fn ping(&self) -> Result<(), String> {
        self.lock()
            .query_row("SELECT 1", [], |r| r.get::<_, i64>(0))
            .map(|_| ())
            .map_err(|_| "Database readiness check failed.".to_string())
    }

    /// SQLite's own consistency check, run once at startup after migrations so
    /// a broken database shows up in the logs instead of at the first request.
    pub fn integrity_check(&self) -> Result<String, String> {
        self.lock()
            .query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())
    }

    /// Row count of a known table, for startup logging and data checks.
    pub fn count(&self, table: &str) -> i64 {
        if !matches!(
            table,
            "users"
                | "phone_numbers"
                | "otp_messages"
                | "settings"
                | "admins"
                | "channels"
                | "api_keys"
                | "pending_provider_numbers"
                | "audit_log"
                | "points_ledger"
                | "user_sessions"
                | "tenants"
                | "tenant_bots"
                | "tenant_channels"
                | "tenant_users"
                | "tenant_orders"
                | "telegram_update_cursors"
                | "operation_idempotency"
                | "background_jobs"
        ) {
            return 0;
        }
        self.one(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap_or(0)
    }

    // ---------- helpers used by the Mini App ----------
    pub fn user_json(user: &User) -> Value {
        json!({
            "id": user.id,
            "first_name": user.first_name,
            "username": user.username,
            "lang": user.lang.clone().unwrap_or_else(|| "en".into()),
            "points": user.points,
            "referrals": user.referrals,
            "is_banned": user.is_banned,
            "is_active": user.is_active,
        })
    }
}

#[cfg(test)]
mod otp_retention_tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn prunes_old_otp_records_but_keeps_recent_deduplication_keys() {
        let dir = tempdir().unwrap();
        let db = Db::open(&dir.path().join("test.db")).unwrap();
        assert!(db.save_otp_once(
            "old-provider-event",
            "+15550000001",
            "old code",
            "2020-01-01T00:00:00+00:00",
        ));
        assert!(db.save_otp_once(
            "recent-provider-event",
            "+15550000002",
            "recent code",
            &now_iso(),
        ));

        assert_eq!(db.prune_otp_messages(7), 1);
        assert_eq!(db.count("otp_messages"), 1);
        assert!(!db.save_otp_once(
            "recent-provider-event",
            "+15550000002",
            "duplicate",
            &now_iso(),
        ));
    }
}
