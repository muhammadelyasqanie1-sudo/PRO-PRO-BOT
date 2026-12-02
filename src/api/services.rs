use crate::api::auth::require_user;
use crate::models::Service;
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
pub struct CreateServiceReq {
    pub name: String,
    pub language: Option<String>,
    pub repo_url: Option<String>,
    pub branch: Option<String>,
    pub build_command: Option<String>,
    pub start_command: Option<String>,
    pub port: Option<i64>,
}

#[derive(Deserialize)]
pub struct UpdateServiceReq {
    pub name: Option<String>,
    pub language: Option<String>,
    pub repo_url: Option<String>,
    pub branch: Option<String>,
    pub build_command: Option<String>,
    pub start_command: Option<String>,
    pub port: Option<i64>,
}

fn default_build(lang: &str) -> &'static str {
    match lang {
        "rust" => "cargo build --release",
        "node" => "npm install && npm run build",
        "python" => "pip install -r requirements.txt",
        "go" => "go build -o app .",
        "static" => "",
        _ => "",
    }
}
fn default_start(lang: &str) -> &'static str {
    match lang {
        "rust" => "./target/release/app",
        "node" => "npm start",
        "python" => "python main.py",
        "go" => "./app",
        "static" => "",
        _ => "",
    }
}

pub async fn list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(project_id): Path<String>,
) -> Result<Json<Vec<Service>>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    // verify project ownership
    let conn = st.db.lock().unwrap();
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM projects WHERE id=?1 AND owner_id=?2",
            rusqlite::params![project_id, claims.sub],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if ok == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "project not found".into()));
    }
    let mut stmt = conn
        .prepare("SELECT id,project_id,name,language,repo_url,branch,build_command,start_command,port,status,created_at,updated_at FROM services WHERE project_id=?1 ORDER BY created_at DESC")
        .unwrap();
    let rows = stmt
        .query_map([&project_id], |r| {
            Ok(Service {
                id: r.get(0)?,
                project_id: r.get(1)?,
                name: r.get(2)?,
                language: r.get(3)?,
                repo_url: r.get(4)?,
                branch: r.get(5)?,
                build_command: r.get(6)?,
                start_command: r.get(7)?,
                port: r.get(8)?,
                status: r.get(9)?,
                created_at: r.get(10)?,
                updated_at: r.get(11)?,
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
    Path(project_id): Path<String>,
    Json(req): Json<CreateServiceReq>,
) -> Result<Json<Service>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM projects WHERE id=?1 AND owner_id=?2",
            rusqlite::params![project_id, claims.sub],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if ok == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "project not found".into()));
    }
    let id = Uuid::new_v4().to_string();
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err((axum::http::StatusCode::BAD_REQUEST, "name required".into()));
    }
    let lang = req.language.unwrap_or_else(|| "rust".to_string());
    let repo_url = req.repo_url.unwrap_or_default();
    let branch = req.branch.unwrap_or_else(|| "main".to_string());
    let build_command = req.build_command.unwrap_or_else(|| default_build(&lang).to_string());
    let start_command = req.start_command.unwrap_or_else(|| default_start(&lang).to_string());
    let port = req.port.unwrap_or(0);
    let now = now();
    conn.execute(
        "INSERT INTO services (id,project_id,name,language,repo_url,branch,build_command,start_command,port,status,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
        rusqlite::params![id, project_id, name, lang, repo_url, branch, build_command, start_command, port, "stopped", now, now],
    )
    .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(Service {
        id,
        project_id,
        name,
        language: lang,
        repo_url,
        branch,
        build_command,
        start_command,
        port,
        status: "stopped".to_string(),
        created_at: now.clone(),
        updated_at: now,
    }))
}

pub async fn get(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Service>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let row = conn.query_row(
        "SELECT s.id,s.project_id,s.name,s.language,s.repo_url,s.branch,s.build_command,s.start_command,s.port,s.status,s.created_at,s.updated_at FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1 AND p.owner_id=?2",
        rusqlite::params![id, claims.sub],
        |r| {
            Ok(Service {
                id: r.get(0)?,
                project_id: r.get(1)?,
                name: r.get(2)?,
                language: r.get(3)?,
                repo_url: r.get(4)?,
                branch: r.get(5)?,
                build_command: r.get(6)?,
                start_command: r.get(7)?,
                port: r.get(8)?,
                status: r.get(9)?,
                created_at: r.get(10)?,
                updated_at: r.get(11)?,
            })
        },
    );
    match row {
        Ok(s) => Ok(Json(s)),
        Err(_) => Err((axum::http::StatusCode::NOT_FOUND, "not found".into())),
    }
}

pub async fn update(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(req): Json<UpdateServiceReq>,
) -> Result<Json<Service>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let existing = conn.query_row(
        "SELECT s.id,s.project_id,s.name,s.language,s.repo_url,s.branch,s.build_command,s.start_command,s.port,s.status,s.created_at,s.updated_at FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1 AND p.owner_id=?2",
        rusqlite::params![id, claims.sub],
        |r| {
            Ok(Service {
                id: r.get(0)?,
                project_id: r.get(1)?,
                name: r.get(2)?,
                language: r.get(3)?,
                repo_url: r.get(4)?,
                branch: r.get(5)?,
                build_command: r.get(6)?,
                start_command: r.get(7)?,
                port: r.get(8)?,
                status: r.get(9)?,
                created_at: r.get(10)?,
                updated_at: r.get(11)?,
            })
        },
    );
    let mut s = match existing {
        Ok(s) => s,
        Err(_) => return Err((axum::http::StatusCode::NOT_FOUND, "not found".into())),
    };
    if let Some(v) = req.name { s.name = v; }
    if let Some(v) = req.language { s.language = v; }
    if let Some(v) = req.repo_url { s.repo_url = v; }
    if let Some(v) = req.branch { s.branch = v; }
    if let Some(v) = req.build_command { s.build_command = v; }
    if let Some(v) = req.start_command { s.start_command = v; }
    if let Some(v) = req.port { s.port = v; }
    let now = now();
    s.updated_at = now.clone();
    conn.execute(
        "UPDATE services SET name=?1,language=?2,repo_url=?3,branch=?4,build_command=?5,start_command=?6,port=?7,updated_at=?8 WHERE id=?9",
        rusqlite::params![s.name, s.language, s.repo_url, s.branch, s.build_command, s.start_command, s.port, s.updated_at, id],
    )
    .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(s))
}

pub async fn delete(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let n = conn
        .execute(
            "DELETE FROM services WHERE id=?1 AND project_id IN (SELECT id FROM projects WHERE owner_id=?2)",
            rusqlite::params![id, claims.sub],
        )
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if n == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}
