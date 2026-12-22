use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::api::Tg;
use crate::config::Settings;
use crate::db::{Db, SharedDb, User};

#[derive(Clone, Default)]
pub struct Session {
    pub state: Option<String>,
    pub services: Vec<String>,
    pub selected_service: String,
    pub countries: Vec<String>,
    pub country_counts: HashMap<String, i64>,
    pub selected_country: String,
    pub last_request: Option<Instant>,
    pub points_recipient: Option<i64>,
    pub num_add_service: Option<String>,
    pub num_add_country: Option<String>,
    pub bc_source: Option<(i64, i64)>,
    pub operators: Vec<String>,
}

/// The parts of a session worth keeping across a restart. `last_request` stays
/// in memory: a number cooldown should not outlive the process.
#[derive(Serialize, Deserialize, Default)]
struct PersistedSession {
    state: Option<String>,
    services: Vec<String>,
    selected_service: String,
    countries: Vec<String>,
    country_counts: HashMap<String, i64>,
    selected_country: String,
    points_recipient: Option<i64>,
    num_add_service: Option<String>,
    num_add_country: Option<String>,
    bc_source: Option<(i64, i64)>,
    operators: Vec<String>,
}

impl PersistedSession {
    fn from_session(session: &Session) -> Self {
        PersistedSession {
            state: session.state.clone(),
            services: session.services.clone(),
            selected_service: session.selected_service.clone(),
            countries: session.countries.clone(),
            country_counts: session.country_counts.clone(),
            selected_country: session.selected_country.clone(),
            points_recipient: session.points_recipient,
            num_add_service: session.num_add_service.clone(),
            num_add_country: session.num_add_country.clone(),
            bc_source: session.bc_source,
            operators: session.operators.clone(),
        }
    }

    fn into_session(self) -> Session {
        Session {
            state: self.state,
            services: self.services,
            selected_service: self.selected_service,
            countries: self.countries,
            country_counts: self.country_counts,
            selected_country: self.selected_country,
            last_request: None,
            points_recipient: self.points_recipient,
            num_add_service: self.num_add_service,
            num_add_country: self.num_add_country,
            bc_source: self.bc_source,
            operators: self.operators,
        }
    }
}

/// Holds the single broadcast slot and frees it on drop, so a panicking or
/// cancelled broadcast cannot block every later one until a restart.
pub struct BroadcastGuard {
    flag: Arc<AtomicBool>,
}

impl BroadcastGuard {
    fn acquire(flag: Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| BroadcastGuard { flag })
    }
}

impl Drop for BroadcastGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

pub struct App {
    pub settings: Settings,
    pub db: SharedDb,
    pub tg: Tg,
    pub sessions: Mutex<HashMap<i64, Session>>,
    pub join_cache: Mutex<HashMap<i64, Instant>>,
    pub broadcasting: Arc<AtomicBool>,
    /// Set by the admin to stop the running broadcast after the current user.
    pub broadcast_pause: Arc<AtomicBool>,
    pub request_times: Mutex<HashMap<i64, Instant>>,
    pub request_locks: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
    pub membership_cache: Mutex<HashMap<i64, (Instant, bool)>>,
    /// Bot IDs whose tenant polling tasks are already running in this process.
    pub tenant_bots_running: Mutex<HashSet<i64>>,
    /// Reusable authenticated Bot API clients for connected customer bots.
    pub tenant_bot_clients: Mutex<HashMap<i64, Tg>>,
}

pub type SharedApp = Arc<App>;

impl App {
    pub fn new(settings: Settings, db: SharedDb, tg: Tg) -> Self {
        App {
            settings,
            db,
            tg,
            sessions: Mutex::new(HashMap::new()),
            join_cache: Mutex::new(HashMap::new()),
            broadcasting: Arc::new(AtomicBool::new(false)),
            broadcast_pause: Arc::new(AtomicBool::new(false)),
            request_times: Mutex::new(HashMap::new()),
            request_locks: Mutex::new(HashMap::new()),
            membership_cache: Mutex::new(HashMap::new()),
            tenant_bots_running: Mutex::new(HashSet::new()),
            tenant_bot_clients: Mutex::new(HashMap::new()),
        }
    }

    pub fn tenant_bot_client(&self, telegram_bot_id: i64) -> Option<Tg> {
        self.tenant_bot_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&telegram_bot_id)
            .cloned()
    }

    /// Take the broadcast slot for the returned guard's lifetime.
    pub fn try_begin_broadcast(&self) -> Option<BroadcastGuard> {
        BroadcastGuard::acquire(self.broadcasting.clone())
    }

    /// Ask the running broadcast to stop after the current message; it keeps
    /// its progress in the database so it can be resumed later.
    pub fn request_broadcast_pause(&self) {
        self.broadcast_pause.store(true, Ordering::SeqCst);
    }

    pub fn broadcast_pause_requested(&self) -> bool {
        self.broadcast_pause.load(Ordering::SeqCst)
    }

    pub fn clear_broadcast_pause(&self) {
        self.broadcast_pause.store(false, Ordering::SeqCst);
    }

    pub fn session(&self, user_id: i64) -> Session {
        let cached = {
            let map = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
            map.get(&user_id).cloned()
        };
        if let Some(session) = cached {
            return session;
        }
        let session = self
            .db
            .load_user_session(user_id)
            .and_then(|data| serde_json::from_str::<PersistedSession>(&data).ok())
            .map(PersistedSession::into_session)
            .unwrap_or_default();
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(user_id, session.clone());
        session
    }

    pub fn save_session(&self, user_id: i64, session: Session) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(user_id, session.clone());
        match serde_json::to_string(&PersistedSession::from_session(&session)) {
            Ok(data) => self.db.save_user_session(user_id, &data),
            Err(err) => log::warn!("Cannot persist the session of {user_id}: {err}"),
        }
    }

    pub fn clear_session(&self, user_id: i64) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&user_id);
        self.db.delete_user_session(user_id);
    }

    pub fn user(&self, user_id: i64) -> Option<User> {
        self.db.get_user(user_id)
    }

    pub fn lang_of(&self, user_id: i64) -> Option<String> {
        self.user(user_id).and_then(|u| u.lang)
    }

    pub fn is_owner(&self, user_id: i64) -> bool {
        user_id == self.settings.owner_id
    }

    pub fn is_admin(&self, user_id: i64) -> bool {
        self.is_owner(user_id) || self.db.is_admin(user_id)
    }

    pub fn bot_link(&self) -> String {
        if self.tg.username.is_empty() {
            String::new()
        } else {
            format!("https://t.me/{}", self.tg.username)
        }
    }

    /// Count one hit for `key` in a fixed window. Backed by the database, so
    /// limits survive restarts and are shared by every process on the same DB.
    /// Returns whether the hit is allowed, and whether it is the first refusal
    /// in this window (so the caller can warn the user once instead of
    /// answering every dropped request).
    pub fn rate_ok(&self, key: &str, window: std::time::Duration, limit: u32) -> (bool, bool) {
        self.db.rate_hit(key, window.as_secs() as i64, limit)
    }

    /// Coarse per-user limit for the Mini App API. Returns false when the user
    /// already spent `limit` requests inside `window`.
    pub fn api_rate_ok(&self, user_id: i64, window: std::time::Duration, limit: u32) -> bool {
        self.rate_ok(&format!("api:{user_id}"), window, limit).0
    }

    /// Per-user limit for inline callback presses, so holding a button down
    /// cannot flood the bot with screens and Bot API calls. Returns whether the
    /// press is allowed, and whether it is the first refusal in this window (so
    /// the caller can warn the user once instead of answering every tap).
    pub fn callback_rate_ok(
        &self,
        user_id: i64,
        window: std::time::Duration,
        limit: u32,
    ) -> (bool, bool) {
        self.rate_ok(&format!("callback:{user_id}"), window, limit)
    }

    /// Per-user limit for ordinary messages and commands, so a user cannot
    /// flood the bot by sending text or commands one after another. Returns
    /// whether the message is allowed and whether it is the first refusal in
    /// this window (so the caller can warn once instead of replying to every
    /// dropped message).
    pub fn message_rate_ok(
        &self,
        user_id: i64,
        window: std::time::Duration,
        limit: u32,
    ) -> (bool, bool) {
        self.rate_ok(&format!("message:{user_id}"), window, limit)
    }

    pub fn clear_join_cache(&self) {
        self.join_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

pub fn valid_url(value: &str) -> bool {
    value.starts_with("https://t.me/")
        || value.starts_with("https://telegram.me/")
        || value.starts_with("https://")
}

pub type SharedDbRef = Arc<Db>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_broadcast_slot_is_released_when_the_guard_drops() {
        let flag = Arc::new(AtomicBool::new(false));
        let guard = BroadcastGuard::acquire(flag.clone()).expect("free slot");
        assert!(flag.load(Ordering::SeqCst));
        assert!(
            BroadcastGuard::acquire(flag.clone()).is_none(),
            "the slot was handed out twice"
        );
        drop(guard);
        assert!(!flag.load(Ordering::SeqCst), "dropping the guard kept it");
        assert!(BroadcastGuard::acquire(flag).is_some());
    }

    #[test]
    fn the_window_counter_refuses_only_after_the_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = crate::db::Db::open(&dir.path().join("rates.db")).expect("open db");
        for _ in 0..3 {
            assert_eq!(db.rate_hit("api:7", 60, 3), (true, false));
        }
        assert_eq!(db.rate_hit("api:7", 60, 3), (false, true));
        assert_eq!(db.rate_hit("api:7", 60, 3), (false, false));
        // Another user keeps their own budget.
        assert_eq!(db.rate_hit("api:8", 60, 3), (true, false));
    }
}
