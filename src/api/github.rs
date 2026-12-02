use crate::api::auth::require_user;
use crate::crypto;
use crate::state::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct ConnectReq {
    pub token: String,
    pub username: Option<String>,
}

pub async fn connect(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ConnectReq>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let enc = crypto::encrypt(&st.config.encryption_key, &req.token)
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e))?;
    let id = uuid::Uuid::new_v4().to_string();
    let conn = st.db.lock().unwrap();
    // upsert: delete existing then insert
    conn.execute("DELETE FROM github_connections WHERE user_id=?1", [&claims.sub]).ok();
    conn.execute(
        "INSERT INTO github_connections (id,user_id,username,token_enc,created_at) VALUES (?1,?2,?3,?4,?5)",
        rusqlite::params![id, claims.sub, req.username.clone().unwrap_or_default(), enc, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({"ok":true})))
}

pub async fn repos(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let enc: Option<String> = {
        let conn = st.db.lock().unwrap();
        conn.query_row(
            "SELECT token_enc FROM github_connections WHERE user_id=?1 ORDER BY created_at DESC LIMIT 1",
            [&claims.sub],
            |r| r.get(0),
        )
        .ok()
    };
    let token = match enc {
        Some(e) => crypto::decrypt(&st.config.encryption_key, &e)
            .map_err(|_| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, "decrypt failed".into()))?,
        None => return Err((axum::http::StatusCode::BAD_REQUEST, "github not connected".into())),
    };
    // list repos
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.github.com/user/repos?per_page=100&sort=updated")
        .header("Authorization", format!("Bearer {}", token))
        .header("User-Agent", "afg-cloud")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| (axum::http::StatusCode::BAD_GATEWAY, e.to_string()))?;
    if !resp.status().is_success() {
        let t = resp.text().await.unwrap_or_default();
        return Err((axum::http::StatusCode::BAD_GATEWAY, format!("github api error: {}", t)));
    }
    let data: serde_json::Value = resp.json().await.map_err(|e| (axum::http::StatusCode::BAD_GATEWAY, e.to_string()))?;
    Ok(Json(data))
}

pub async fn disconnect(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    conn.execute("DELETE FROM github_connections WHERE user_id=?1", [&claims.sub]).ok();
    Ok(Json(json!({"ok":true})))
}
