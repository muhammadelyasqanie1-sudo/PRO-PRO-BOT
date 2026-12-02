use crate::auth::{hash_password, issue_token, verify_password, verify_token};
use crate::config::Config;
use crate::models::User;
use crate::state::AppState;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
pub struct RegisterReq {
    pub email: String,
    pub password: String,
    pub name: Option<String>,
}

#[derive(Deserialize)]
pub struct LoginReq {
    pub email: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct AuthResp {
    pub token: String,
    pub user: User,
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub async fn register(
    State(st): State<AppState>,
    Json(req): Json<RegisterReq>,
) -> Result<Json<AuthResp>, (StatusCode, String)> {
    let email = req.email.trim().to_lowercase();
    if email.is_empty() || req.password.len() < 6 {
        return Err((StatusCode::BAD_REQUEST, "invalid email or password".into()));
    }
    let conn = st.db.lock().unwrap();
    // check existing
    let exists: i64 = conn
        .query_row("SELECT COUNT(*) FROM users WHERE email=?1", [&email], |r| r.get(0))
        .unwrap_or(0);
    if exists > 0 {
        return Err((StatusCode::CONFLICT, "email already registered".into()));
    }
    let id = Uuid::new_v4().to_string();
    let name = req.name.unwrap_or_else(|| email.clone());
    let role = if st.config.owner_email.as_ref().map(|e| e == &email).unwrap_or(false) {
        "owner"
    } else {
        "user"
    };
    let ph = hash_password(&req.password).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    conn.execute(
        "INSERT INTO users (id,email,password_hash,name,role,created_at) VALUES (?1,?2,?3,?4,?5,?6)",
        rusqlite::params![id, email, ph, name, role, now()],
    )
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    drop(conn);
    let token = issue_token(&st.config, &id, &email, role).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(AuthResp {
        token,
        user: User {
            id,
            email,
            name,
            role: role.to_string(),
            created_at: now(),
        },
    }))
}

pub async fn login(
    State(st): State<AppState>,
    Json(req): Json<LoginReq>,
) -> Result<Json<AuthResp>, (StatusCode, String)> {
    let email = req.email.trim().to_lowercase();
    let conn = st.db.lock().unwrap();
    let row: Result<(String, String, String, String, String), _> = conn.query_row(
        "SELECT id,password_hash,name,role,created_at FROM users WHERE email=?1",
        [&email],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    );
    match row {
        Ok((id, ph, name, role, created_at)) => {
            if !verify_password(&req.password, &ph) {
                return Err((StatusCode::UNAUTHORIZED, "invalid credentials".into()));
            }
            drop(conn);
            let token = issue_token(&st.config, &id, &email, &role)
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
            Ok(Json(AuthResp {
                token,
                user: User {
                    id,
                    email,
                    name,
                    role,
                    created_at,
                },
            }))
        }
        Err(_) => Err((StatusCode::UNAUTHORIZED, "invalid credentials".into())),
    }
}

pub async fn me(
    State(st): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<User>, (StatusCode, String)> {
    let claims = extract_claims(&st.config, &headers)?;
    let conn = st.db.lock().unwrap();
    let row = conn.query_row(
        "SELECT id,email,name,role,created_at FROM users WHERE id=?1",
        [&claims.sub],
        |r| {
            Ok(User {
                id: r.get(0)?,
                email: r.get(1)?,
                name: r.get(2)?,
                role: r.get(3)?,
                created_at: r.get(4)?,
            })
        },
    );
    match row {
        Ok(u) => Ok(Json(u)),
        Err(_) => Err((StatusCode::NOT_FOUND, "user not found".into())),
    }
}

pub fn extract_claims(cfg: &Config, headers: &HeaderMap) -> Result<crate::auth::Claims, (StatusCode, String)> {
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
    let token = auth.strip_prefix("Bearer ").unwrap_or("").trim();
    if token.is_empty() {
        return Err((StatusCode::UNAUTHORIZED, "missing token".into()));
    }
    verify_token(cfg, token).map_err(|e| (StatusCode::UNAUTHORIZED, e))
}

pub fn require_user(st: &AppState, headers: &HeaderMap) -> Result<crate::auth::Claims, (StatusCode, String)> {
    extract_claims(&st.config, headers)
}

pub fn require_admin(st: &AppState, headers: &HeaderMap) -> Result<crate::auth::Claims, (StatusCode, String)> {
    let c = extract_claims(&st.config, headers)?;
    if c.role != "admin" && c.role != "owner" {
        return Err((StatusCode::FORBIDDEN, "admin only".into()));
    }
    Ok(c)
}
