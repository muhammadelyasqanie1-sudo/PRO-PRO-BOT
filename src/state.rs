use crate::config::Config;
use crate::db;
use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    pub db: Arc<Mutex<Connection>>,
    pub runtime: Arc<AsyncMutex<RuntimeManager>>,
    pub builds: Arc<AsyncMutex<BuildQueue>>,
}

pub struct RuntimeManager {
    pub processes: HashMap<String, RunningProcess>,
}

pub struct RunningProcess {
    pub pid: u32,
    pub port: u16,
    pub service_id: String,
    pub deployment_id: String,
    pub child: Option<tokio::process::Child>,
    pub started_at: chrono::DateTime<chrono::Utc>,
}

pub struct BuildQueue {
    pub active: HashMap<String, tokio::task::JoinHandle<()>>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let conn = db::open(&config.database_url).expect("db open");
        db::migrate(&conn).expect("db migrate");
        Self {
            config,
            db: Arc::new(Mutex::new(conn)),
            runtime: Arc::new(AsyncMutex::new(RuntimeManager {
                processes: HashMap::new(),
            })),
            builds: Arc::new(AsyncMutex::new(BuildQueue {
                active: HashMap::new(),
            })),
        }
    }
}
