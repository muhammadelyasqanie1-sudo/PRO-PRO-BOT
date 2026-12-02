use crate::api::auth::require_user;
use crate::models::Project;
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
pub struct CreateProjectReq {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Deserialize)]
pub struct UpdateProjectReq {
    pub name: Option<String>,
    pub description: Option<String>,
}

pub async fn list(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<Project>>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let mut stmt = conn
        .prepare("SELECT id,owner_id,name,description,created_at,updated_at FROM projects WHERE owner_id=?1 ORDER BY created_at DESC")
        .unwrap();
    let rows = stmt
        .query_map([&claims.sub], |r| {
            Ok(Project {
                id: r.get(0)?,
                owner_id: r.get(1)?,
                name: r.get(2)?,
                description: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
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
    Json(req): Json<CreateProjectReq>,
) -> Result<Json<Project>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let id = Uuid::new_v4().to_string();
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err((axum::http::StatusCode::BAD_REQUEST, "name required".into()));
    }
    let desc = req.description.unwrap_or_default();
    let now = now();
    let conn = st.db.lock().unwrap();
    conn.execute(
        "INSERT INTO projects (id,owner_id,name,description,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![id, claims.sub, name, desc, now, now],
    )
    .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(Project {
        id,
        owner_id: claims.sub,
        name,
        description: desc,
        created_at: now.clone(),
        updated_at: now,
    }))
}

pub async fn get(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Project>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let row = conn.query_row(
        "SELECT id,owner_id,name,description,created_at,updated_at FROM projects WHERE id=?1 AND owner_id=?2",
        rusqlite::params![id, claims.sub],
        |r| {
            Ok(Project {
                id: r.get(0)?,
                owner_id: r.get(1)?,
                name: r.get(2)?,
                description: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        },
    );
    match row {
        Ok(p) => Ok(Json(p)),
        Err(_) => Err((axum::http::StatusCode::NOT_FOUND, "not found".into())),
    }
}

pub async fn update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<UpdateProjectReq>,
) -> Result<Json<Project>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let existing = conn.query_row(
        "SELECT id,owner_id,name,description,created_at,updated_at FROM projects WHERE id=?1 AND owner_id=?2",
        rusqlite::params![id, claims.sub],
        |r| {
            Ok(Project {
                id: r.get(0)?,
                owner_id: r.get(1)?,
                name: r.get(2)?,
                description: r.get(3)?,
                created_at: r.get(4)?,
                updated_at: r.get(5)?,
            })
        },
    );
    let mut p = match existing {
        Ok(p) => p,
        Err(_) => return Err((axum::http::StatusCode::NOT_FOUND, "not found".into())),
    };
    if let Some(n) = req.name {
        p.name = n;
    }
    if let Some(d) = req.description {
        p.description = d;
    }
    let now = now();
    p.updated_at = now.clone();
    conn.execute(
        "UPDATE projects SET name=?1,description=?2,updated_at=?3 WHERE id=?4",
        rusqlite::params![p.name, p.description, p.updated_at, id],
    )
    .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(p))
}

pub async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let n = conn
        .execute("DELETE FROM projects WHERE id=?1 AND owner_id=?2", rusqlite::params![id, claims.sub])
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if n == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}
