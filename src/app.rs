use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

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

pub struct App {
    pub settings: Settings,
    pub db: SharedDb,
    pub tg: Tg,
    pub sessions: Mutex<HashMap<i64, Session>>,
    pub join_cache: Mutex<HashMap<i64, Instant>>,
    pub broadcasting: AtomicBool,
    pub request_times: Mutex<HashMap<i64, Instant>>,
    pub request_locks: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
    pub membership_cache: Mutex<HashMap<i64, (Instant, bool)>>,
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
            broadcasting: AtomicBool::new(false),
            request_times: Mutex::new(HashMap::new()),
            request_locks: Mutex::new(HashMap::new()),
            membership_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn session(&self, user_id: i64) -> Session {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&user_id)
            .cloned()
            .unwrap_or_default()
    }

    pub fn save_session(&self, user_id: i64, session: Session) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(user_id, session);
    }

    pub fn clear_session(&self, user_id: i64) {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&user_id);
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
