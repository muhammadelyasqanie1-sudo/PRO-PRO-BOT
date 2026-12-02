use crate::api::auth::require_user;
use crate::api::deployments;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde_json::json;

pub async fn start(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    // trigger a deploy of latest? For start, just redeploy last successful? Simpler: require a deployment exists.
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1 AND p.owner_id=?2",
            rusqlite::params![service_id, claims.sub],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if ok == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    // find latest deployment
    let dep_id: Option<String> = conn
        .query_row(
            "SELECT id FROM deployments WHERE service_id=?1 ORDER BY created_at DESC LIMIT 1",
            [&service_id],
            |r| r.get(0),
        )
        .ok();
    drop(conn);
    if let Some(did) = dep_id {
        // redeploy
        let st2 = st.clone();
        let sid = service_id.clone();
        tokio::spawn(async move {
            deployments::run_build_deploy(st2, sid, did).await;
        });
    } else {
        return Err((axum::http::StatusCode::BAD_REQUEST, "no deployment to start; deploy first".into()));
    }
    Ok(Json(json!({"ok":true})))
}

pub async fn stop(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    {
        let conn = st.db.lock().unwrap();
        let ok: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1 AND p.owner_id=?2",
                rusqlite::params![service_id, claims.sub],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if ok == 0 {
            return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
        }
    }
    {
        let mut rt = st.runtime.lock().await;
        if let Some(mut rp) = rt.processes.remove(&service_id) {
            if let Some(mut child) = rp.child.take() {
                let _ = child.kill().await;
            }
        }
    }
    {
        let conn = st.db.lock().unwrap();
        conn.execute("UPDATE services SET status='stopped',updated_at=?1 WHERE id=?2", rusqlite::params![chrono::Utc::now().to_rfc3339(), service_id]).ok();
    }
    Ok(Json(json!({"ok":true})))
}

pub async fn restart(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    stop(State(st.clone()), headers.clone(), Path(service_id.clone())).await.ok();
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    start(State(st), headers, Path(service_id)).await
}

pub async fn redeploy(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    // create new deployment
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1 AND p.owner_id=?2",
            rusqlite::params![service_id, claims.sub],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if ok == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    drop(conn);
    // call deploy logic by creating deployment row
    let dep_id = uuid::Uuid::new_v4().to_string();
    {
        let conn = st.db.lock().unwrap();
        conn.execute(
            "INSERT INTO deployments (id,service_id,status,created_at) VALUES (?1,?2,'queued',?3)",
            rusqlite::params![dep_id, service_id, chrono::Utc::now().to_rfc3339()],
        )
        .ok();
    }
    let st2 = st.clone();
    let sid = service_id.clone();
    let did = dep_id.clone();
    tokio::spawn(async move {
        deployments::run_build_deploy(st2, sid, did).await;
    });
    Ok(Json(json!({"ok":true,"deployment_id":dep_id})))
}
