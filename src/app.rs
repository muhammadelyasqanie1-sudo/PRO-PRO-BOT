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
    pub provider_pending_country: Option<String>,
    pub bc_source: Option<(i64, i64)>,
    pub operators: Vec<String>,
}

/// The parts of a session worth keeping across a restart. `last_request` stays
/// in memory: a number cooldown should not outlive the process.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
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
    provider_pending_country: Option<String>,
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
            provider_pending_country: session.provider_pending_country.clone(),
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
            provider_pending_country: self.provider_pending_country,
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
    /// Sliding-window counter for Mini App API calls per Telegram user.
    pub api_hits: Mutex<HashMap<i64, (Instant, u32)>>,
    /// Sliding-window counter for inline callback presses per Telegram user.
    pub callback_hits: Mutex<HashMap<i64, (Instant, u32)>>,
    /// Sliding-window counter for ordinary text messages and commands per user.
    pub message_hits: Mutex<HashMap<i64, (Instant, u32)>>,
    /// Isolated sliding-window counters for customer-bot traffic.
    pub tenant_rate_hits: Mutex<HashMap<String, (Instant, u32)>>,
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
            api_hits: Mutex::new(HashMap::new()),
            callback_hits: Mutex::new(HashMap::new()),
            message_hits: Mutex::new(HashMap::new()),
            tenant_rate_hits: Mutex::new(HashMap::new()),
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

    /// Coarse per-user limit for the Mini App API. Returns false when the user
    /// already spent `limit` requests inside `window`.
    pub fn api_rate_ok(&self, user_id: i64, window: std::time::Duration, limit: u32) -> bool {
        window_hit(&self.api_hits, user_id, window, limit).0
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
        window_hit(&self.callback_hits, user_id, window, limit)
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
        window_hit(&self.message_hits, user_id, window, limit)
    }

    /// Per-customer-bot rate limit. The full string key prevents traffic for
    /// separate customer bots/tenants from sharing a user's budget.
    pub fn tenant_rate_ok(
        &self,
        bot_record_id: i64,
        tenant_id: i64,
        kind: &str,
        user_id: i64,
        window: std::time::Duration,
        limit: u32,
    ) -> (bool, bool) {
        let key = format!("{bot_record_id}:{tenant_id}:{kind}:{user_id}");
        let mut hits = self
            .tenant_rate_hits
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if hits.len() > 20_000 {
            let now = Instant::now();
            hits.retain(|_, (started, _)| now.duration_since(*started) < window);
        }
        let entry = hits.entry(key).or_insert_with(|| (Instant::now(), 0));
        if entry.0.elapsed() >= window {
            *entry = (Instant::now(), 0);
        }
        entry.1 = entry.1.saturating_add(1);
        (entry.1 <= limit, entry.1 == limit.saturating_add(1))
    }

    pub fn clear_join_cache(&self) {
        self.join_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}

/// Count one hit for `user_id` in a sliding window and report whether it stays
/// inside `limit`. The map is reset wholesale if it grows unreasonably, since
/// this is only a spam guard and never authoritative state.
fn window_hit(
    hits: &Mutex<HashMap<i64, (Instant, u32)>>,
    user_id: i64,
    window: std::time::Duration,
    limit: u32,
) -> (bool, bool) {
    let mut hits = hits.lock().unwrap_or_else(|e| e.into_inner());
    if hits.len() > 10_000 {
        hits.clear();
    }
    let entry = hits.entry(user_id).or_insert_with(|| (Instant::now(), 0));
    if entry.0.elapsed() >= window {
        *entry = (Instant::now(), 0);
    }
    entry.1 += 1;
    (entry.1 <= limit, entry.1 == limit + 1)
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
        let hits = Mutex::new(HashMap::new());
        let window = std::time::Duration::from_secs(60);
        for _ in 0..3 {
            assert_eq!(window_hit(&hits, 7, window, 3), (true, false));
        }
        assert_eq!(window_hit(&hits, 7, window, 3), (false, true));
        assert_eq!(window_hit(&hits, 7, window, 3), (false, false));
        // Another user keeps their own budget.
        assert_eq!(window_hit(&hits, 8, window, 3), (true, false));
    }
}
