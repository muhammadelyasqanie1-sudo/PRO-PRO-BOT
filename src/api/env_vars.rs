use crate::api::auth::require_user;
use crate::crypto;
use crate::models::EnvVar;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use uuid::Uuid;

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[derive(Deserialize)]
pub struct CreateEnvReq {
    pub key: String,
    pub value: String,
    pub is_secret: Option<bool>,
}

#[derive(Deserialize)]
pub struct UpdateEnvReq {
    pub value: Option<String>,
    pub is_secret: Option<bool>,
}

fn owned_service(conn: &rusqlite::Connection, service_id: &str, user_id: &str) -> bool {
    conn.query_row(
        "SELECT COUNT(*) FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1 AND p.owner_id=?2",
        rusqlite::params![service_id, user_id],
        |r| r.get::<_, i64>(0),
    )
    .unwrap_or(0)
        > 0
}

pub async fn list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<Vec<EnvVar>>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    if !owned_service(&conn, &service_id, &claims.sub) {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    let mut stmt = conn
        .prepare("SELECT id,service_id,key,value_enc,is_secret,created_at FROM env_vars WHERE service_id=?1 ORDER BY key")
        .unwrap();
    let rows = stmt
        .query_map([&service_id], |r| {
            let is_secret: i64 = r.get(4)?;
            let enc: String = r.get(3)?;
            let value = if is_secret == 0 {
                crypto::decrypt(&st.config.encryption_key, &enc).ok()
            } else {
                None
            };
            Ok(EnvVar {
                id: r.get(0)?,
                service_id: r.get(1)?,
                key: r.get(2)?,
                value,
                is_secret: is_secret == 1,
                created_at: r.get(5)?,
            })
        })
        .unwrap();
    let mut out = Vec::new();
    for r in rows {
        out.push(r.unwrap());
    }
    Ok(Json(out))
}

pub async fn create(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
    Json(req): Json<CreateEnvReq>,
) -> Result<Json<EnvVar>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    if !owned_service(&conn, &service_id, &claims.sub) {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    let key = req.key.trim().to_string();
    if key.is_empty() {
        return Err((axum::http::StatusCode::BAD_REQUEST, "key required".into()));
    }
    let is_secret = req.is_secret.unwrap_or(true);
    let enc = crypto::encrypt(&st.config.encryption_key, &req.value)
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let id = Uuid::new_v4().to_string();
    let created = now();
    conn.execute(
        "INSERT INTO env_vars (id,service_id,key,value_enc,is_secret,created_at) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![id, service_id, key, enc, if is_secret { 1 } else { 0 }, created],
    )
    .map_err(|e| (axum::http::StatusCode::CONFLICT, e.to_string()))?;
    let value = if is_secret { None } else { Some(req.value) };
    Ok(Json(EnvVar {
        id,
        service_id,
        key,
        value,
        is_secret,
        created_at: created,
    }))
}

pub async fn update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((service_id, key)): Path<(String, String)>,
    Json(req): Json<UpdateEnvReq>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    if !owned_service(&conn, &service_id, &claims.sub) {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    if let Some(val) = req.value {
        let enc = crypto::encrypt(&st.config.encryption_key, &val)
            .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e))?;
        conn.execute(
            "UPDATE env_vars SET value_enc=?1 WHERE service_id=?2 AND key=?3",
            rusqlite::params![enc, service_id, key],
        )
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    if let Some(sec) = req.is_secret {
        conn.execute(
            "UPDATE env_vars SET is_secret=?1 WHERE service_id=?2 AND key=?3",
            rusqlite::params![if sec { 1 } else { 0 }, service_id, key],
        )
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    Ok(Json(serde_json::json!({"ok":true})))
}

pub async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((service_id, key)): Path<(String, String)>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    if !owned_service(&conn, &service_id, &claims.sub) {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    let n = conn
        .execute("DELETE FROM env_vars WHERE service_id=?1 AND key=?2", rusqlite::params![service_id, key])
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if n == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}
