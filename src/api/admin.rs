use crate::api::auth::{extract_claims, require_admin};
use crate::state::AppState;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde_json::json;

pub async fn overview(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let _claims = require_admin(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap_or(0);
    let projects: i64 = conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0)).unwrap_or(0);
    let services: i64 = conn.query_row("SELECT COUNT(*) FROM services", [], |r| r.get(0)).unwrap_or(0);
    let deployments: i64 = conn.query_row("SELECT COUNT(*) FROM deployments", [], |r| r.get(0)).unwrap_or(0);
    let running: i64 = conn
        .query_row("SELECT COUNT(*) FROM services WHERE status='running'", [], |r| r.get(0))
        .unwrap_or(0);
    Ok(Json(json!({
        "users": users,
        "projects": projects,
        "services": services,
        "deployments": deployments,
        "running_services": running,
    })))
}

pub async fn users(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let _claims = require_admin(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let mut stmt = conn
        .prepare("SELECT id,email,name,role,created_at FROM users ORDER BY created_at DESC")
        .unwrap();
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_,String>(0)?,
            "email": r.get::<_,String>(1)?,
            "name": r.get::<_,String>(2)?,
            "role": r.get::<_,String>(3)?,
            "created_at": r.get::<_,String>(4)?,
        }))
    })
    .unwrap();
    let mut out = Vec::new();
    for r in rows {
        out.push(r.unwrap());
    }
    Ok(Json(json!(out)))
}

// unused import guard
#[allow(dead_code)]
fn _use_extract() {
    let _ = extract_claims;
}
