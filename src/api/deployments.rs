use crate::api::auth::require_user;
use crate::crypto;
use crate::models::Deployment;
use crate::state::{AppState, RunningProcess};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde::Deserialize;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, BufReader};
use uuid::Uuid;

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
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

#[derive(Deserialize)]
pub struct DeployReq {
    pub commit_sha: Option<String>,
}

pub async fn deploy(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
    Json(_req): Json<DeployReq>,
) -> Result<Json<Deployment>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    // verify ownership
    {
        let conn = st.db.lock().unwrap();
        if !owned_service(&conn, &service_id, &claims.sub) {
            return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
        }
    }
    // create deployment row
    let dep_id = Uuid::new_v4().to_string();
    let created = now();
    {
        let conn = st.db.lock().unwrap();
        conn.execute(
            "INSERT INTO deployments (id,service_id,status,created_at) VALUES (?1,?2,'queued',?3)",
            rusqlite::params![dep_id, service_id, created],
        )
        .map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    // spawn build
    let st2 = st.clone();
    let sid = service_id.clone();
    let did = dep_id.clone();
    let handle = tokio::spawn(async move {
        run_build_deploy(st2, sid, did).await;
    });
    {
        let mut q = st.builds.lock().await;
        q.active.insert(dep_id.clone(), handle);
    }
    let dep = fetch_deployment(&st, &dep_id).map_err(|e| (axum::http::StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(dep))
}

pub async fn list(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<Vec<Deployment>>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    if !owned_service(&conn, &service_id, &claims.sub) {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    let mut stmt = conn
        .prepare("SELECT id,service_id,status,commit_sha,build_log,runtime_log,artifact_path,port,pid,error,created_at,started_at,finished_at FROM deployments WHERE service_id=?1 ORDER BY created_at DESC")
        .unwrap();
    let rows = stmt
        .query_map([&service_id], |r| row_to_dep(r))
        .unwrap();
    let mut out = Vec::new();
    for r in rows {
        out.push(r.unwrap());
    }
    Ok(Json(out))
}

pub async fn get(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<Deployment>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let dep = fetch_deployment(&st, &id).map_err(|_| (axum::http::StatusCode::NOT_FOUND, "not found".into()))?;
    // ownership check
    let conn = st.db.lock().unwrap();
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM deployments d JOIN services s ON s.id=d.service_id JOIN projects p ON p.id=s.project_id WHERE d.id=?1 AND p.owner_id=?2",
            rusqlite::params![id, claims.sub],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if ok == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    Ok(Json(dep))
}

pub async fn logs(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let conn = st.db.lock().unwrap();
    let ok: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM deployments d JOIN services s ON s.id=d.service_id JOIN projects p ON p.id=s.project_id WHERE d.id=?1 AND p.owner_id=?2",
            rusqlite::params![id, claims.sub],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if ok == 0 {
        return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
    }
    let (build_log, runtime_log): (String, String) = conn
        .query_row("SELECT build_log,runtime_log FROM deployments WHERE id=?1", [&id], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap_or_default();
    Ok(Json(serde_json::json!({"build_log": build_log, "runtime_log": runtime_log})))
}

pub async fn cancel(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    {
        let conn = st.db.lock().unwrap();
        let ok: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM deployments d JOIN services s ON s.id=d.service_id JOIN projects p ON p.id=s.project_id WHERE d.id=?1 AND p.owner_id=?2",
                rusqlite::params![id, claims.sub],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if ok == 0 {
            return Err((axum::http::StatusCode::NOT_FOUND, "not found".into()));
        }
    }
    // cancel build task if active
    {
        let mut q = st.builds.lock().await;
        if let Some(h) = q.active.remove(&id) {
            h.abort();
        }
    }
    {
        let conn = st.db.lock().unwrap();
        conn.execute("UPDATE deployments SET status='cancelled',finished_at=?1 WHERE id=?2", rusqlite::params![now(), id])
            .ok();
    }
    Ok(Json(serde_json::json!({"ok":true})))
}

fn fetch_deployment(st: &AppState, id: &str) -> Result<Deployment, String> {
    let conn = st.db.lock().unwrap();
    conn.query_row(
        "SELECT id,service_id,status,commit_sha,build_log,runtime_log,artifact_path,port,pid,error,created_at,started_at,finished_at FROM deployments WHERE id=?1",
        [id],
        |r| row_to_dep(r),
    )
    .map_err(|e| e.to_string())
}

fn row_to_dep(r: &rusqlite::Row) -> rusqlite::Result<Deployment> {
    Ok(Deployment {
        id: r.get(0)?,
        service_id: r.get(1)?,
        status: r.get(2)?,
        commit_sha: r.get(3)?,
        build_log: r.get(4)?,
        runtime_log: r.get(5)?,
        artifact_path: r.get(6)?,
        port: r.get(7)?,
        pid: r.get(8)?,
        error: r.get(9)?,
        created_at: r.get(10)?,
        started_at: r.get(11)?,
        finished_at: r.get(12)?,
    })
}

fn set_status(st: &AppState, dep_id: &str, status: &str, error: Option<&str>) {
    let conn = st.db.lock().unwrap();
    if let Some(e) = error {
        conn.execute("UPDATE deployments SET status=?1,error=?2 WHERE id=?3", rusqlite::params![status, e, dep_id]).ok();
    } else {
        conn.execute("UPDATE deployments SET status=?1 WHERE id=?2", rusqlite::params![status, dep_id]).ok();
    }
}

fn append_log(st: &AppState, dep_id: &str, field: &str, text: &str) {
    let conn = st.db.lock().unwrap();
    let col = if field == "build" { "build_log" } else { "runtime_log" };
    // append
    let prev: String = conn
        .query_row(&format!("SELECT {} FROM deployments WHERE id=?1", col), [dep_id], |r| r.get(0))
        .unwrap_or_default();
    let mut newv = prev;
    newv.push_str(text);
    // cap at 200k
    if newv.len() > 200_000 {
        let start = newv.len() - 200_000;
        newv = newv[start..].to_string();
    }
    conn.execute(&format!("UPDATE deployments SET {}=?1 WHERE id=?2", col), rusqlite::params![newv, dep_id]).ok();
}

fn get_service(st: &AppState, service_id: &str) -> Option<(String, String, String, String, String, String, String, i64)> {
    // (project_id, name, language, repo_url, branch, build_command, start_command, port)
    let conn = st.db.lock().unwrap();
    conn.query_row(
        "SELECT project_id,name,language,repo_url,branch,build_command,start_command,port FROM services WHERE id=?1",
        [service_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
    )
    .ok()
}

fn get_owner_and_env(st: &AppState, service_id: &str) -> (Option<String>, Vec<(String, String)>) {
    // owner user id + decrypted env vars
    let conn = st.db.lock().unwrap();
    let owner: Option<String> = conn
        .query_row(
            "SELECT p.owner_id FROM services s JOIN projects p ON p.id=s.project_id WHERE s.id=?1",
            [service_id],
            |r| r.get(0),
        )
        .ok();
    let mut stmt = conn
        .prepare("SELECT key,value_enc,is_secret FROM env_vars WHERE service_id=?1")
        .unwrap();
    let rows = stmt.query_map([service_id], |r| {
        let key: String = r.get(0)?;
        let enc: String = r.get(1)?;
        let is_secret: i64 = r.get(2)?;
        let val = crypto::decrypt(&st.config.encryption_key, &enc).unwrap_or_default();
        Ok((key, val, is_secret))
    });
    let mut envs = Vec::new();
    if let Ok(rows) = rows {
        for r in rows.flatten() {
            envs.push((r.0, r.1));
        }
    }
    (owner, envs)
}

fn git_token(st: &AppState, user_id: &str) -> Option<String> {
    let conn = st.db.lock().unwrap();
    let enc: Option<String> = conn
        .query_row(
            "SELECT token_enc FROM github_connections WHERE user_id=?1 ORDER BY created_at DESC LIMIT 1",
            [user_id],
            |r| r.get(0),
        )
        .ok();
    enc.and_then(|e| crypto::decrypt(&st.config.encryption_key, &e).ok())
}

pub async fn run_build_deploy(st: AppState, service_id: String, dep_id: String) {
    // mark building
    set_status(&st, &dep_id, "building", None);
    let (project_id, _name, language, repo_url, branch, build_command, start_command, configured_port) =
        match get_service(&st, &service_id) {
            Some(x) => x,
            None => {
                set_status(&st, &dep_id, "failed", Some("service not found"));
                return;
            }
        };
    let (owner, envs) = get_owner_and_env(&st, &service_id);

    let data_dir = st.config.data_dir.clone();
    let work_root = PathBuf::from(&data_dir).join("builds").join(&service_id).join(&dep_id);
    let src_dir = work_root.join("src");
    let _ = tokio::fs::create_dir_all(&work_root).await;

    // clone or use local path
    if !repo_url.is_empty() {
        // remove src if exists
        let _ = tokio::fs::remove_dir_all(&src_dir).await;
        let _ = tokio::fs::create_dir_all(&src_dir).await;
        // if repo_url is local path, copy; else git clone
        let is_local = std::path::Path::new(&repo_url).exists();
        if is_local {
            // copy directory
            let status = tokio::process::Command::new("cp")
                .env("PATH", augmented_path())
                .arg("-r")
                .arg(format!("{}/.", repo_url))
                .arg(&src_dir)
                .status()
                .await;
            if !status.map(|s| s.success()).unwrap_or(false) {
                set_status(&st, &dep_id, "failed", Some("failed to copy local source"));
                return;
            }
        } else {
            // git clone
            let clone_url = if let Some(uid) = &owner {
                if let Some(tok) = git_token(&st, uid) {
                    // inject token into https url
                    if repo_url.starts_with("https://") {
                        repo_url.replacen("https://", &format!("https://{}@", tok), 1)
                    } else {
                        repo_url.clone()
                    }
                } else {
                    repo_url.clone()
                }
            } else {
                repo_url.clone()
            };
            let out = tokio::process::Command::new("git")
                .env("PATH", augmented_path())
                .arg("clone")
                .arg("--depth")
                .arg("1")
                .arg("--branch")
                .arg(&branch)
                .arg(&clone_url)
                .arg(&src_dir)
                .output()
                .await;
            match out {
                Ok(o) if o.status.success() => {}
                Ok(o) => {
                    let err = String::from_utf8_lossy(&o.stderr).to_string();
                    append_log(&st, &dep_id, "build", &err);
                    set_status(&st, &dep_id, "failed", Some(&format!("git clone failed: {}", err)));
                    return;
                }
                Err(e) => {
                    set_status(&st, &dep_id, "failed", Some(&format!("git spawn failed: {}", e)));
                    return;
                }
            }
        }
    } else {
        // no repo: create empty src dir
        let _ = tokio::fs::create_dir_all(&src_dir).await;
    }

    // build command
    let build_cmd = if build_command.trim().is_empty() {
        // auto-detect
        if src_dir.join("Cargo.toml").exists() {
            "cargo build --release".to_string()
        } else if src_dir.join("package.json").exists() {
            "npm install && npm run build".to_string()
        } else if src_dir.join("requirements.txt").exists() || src_dir.join("main.py").exists() {
            "pip install -r requirements.txt".to_string()
        } else if src_dir.join("go.mod").exists() {
            "go build -o app .".to_string()
        } else {
            String::new()
        }
    } else {
        build_command.clone()
    };

    if !build_cmd.trim().is_empty() {
        set_status(&st, &dep_id, "building", None);
        // run via shell
        let mut cmd = tokio::process::Command::new("sh");
        cmd.arg("-c").arg(&build_cmd).current_dir(&src_dir);
        for (k, v) in &envs {
            cmd.env(k, v);
        }
        cmd.env("PORT", "8080");
        cmd.env("PATH", augmented_path());
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                set_status(&st, &dep_id, "failed", Some(&format!("spawn build failed: {}", e)));
                return;
            }
        };
        // stream output
        if let Some(stdout) = child.stdout.take() {
            let stc = st.clone();
            let didc = dep_id.clone();
            tokio::spawn(async move {
                let mut r = BufReader::new(stdout).lines();
                while let Ok(Some(line)) = r.next_line().await {
                    append_log(&stc, &didc, "build", &format!("{}\n", line));
                }
            });
        }
        if let Some(stderr) = child.stderr.take() {
            let stc = st.clone();
            let didc = dep_id.clone();
            tokio::spawn(async move {
                let mut r = BufReader::new(stderr).lines();
                while let Ok(Some(line)) = r.next_line().await {
                    append_log(&stc, &didc, "build", &format!("{}\n", line));
                }
            });
        }
        let status = child.wait().await;
        match status {
            Ok(s) if s.success() => {}
            Ok(s) => {
                set_status(&st, &dep_id, "failed", Some(&format!("build exited with {}", s)));
                return;
            }
            Err(e) => {
                set_status(&st, &dep_id, "failed", Some(&format!("build wait error: {}", e)));
                return;
            }
        }
    }

    // mark built
    set_status(&st, &dep_id, "built", None);
    {
        let conn = st.db.lock().unwrap();
        conn.execute("UPDATE deployments SET artifact_path=?1 WHERE id=?2", rusqlite::params![src_dir.to_string_lossy(), dep_id]).ok();
    }

    // deploy: allocate port
    let port = if configured_port > 0 {
        configured_port as u16
    } else {
        find_free_port(10000).await
    };

    set_status(&st, &dep_id, "deploying", None);

    // stop existing process for service if any
    {
        let mut rt = st.runtime.lock().await;
        if let Some(mut rp) = rt.processes.remove(&service_id) {
            if let Some(mut child) = rp.child.take() {
                let _ = child.kill().await;
            }
        }
    }

    // spawn runtime process
    let start_cmd = if start_command.trim().is_empty() {
        // default
        if src_dir.join("Cargo.toml").exists() {
            "./target/release/app".to_string()
        } else if src_dir.join("package.json").exists() {
            "npm start".to_string()
        } else if src_dir.join("main.py").exists() {
            "python main.py".to_string()
        } else if src_dir.join("go.mod").exists() {
            "./app".to_string()
        } else {
            String::new()
        }
    } else {
        start_command.clone()
    };

    if start_cmd.trim().is_empty() {
        // static site: no process; mark running with no pid
        let conn = st.db.lock().unwrap();
        conn.execute(
            "UPDATE deployments SET status='running',port=?1,started_at=?2 WHERE id=?3",
            rusqlite::params![port as i64, now(), dep_id],
        )
        .ok();
        conn.execute("UPDATE services SET status='running',port=?1,updated_at=?2 WHERE id=?3", rusqlite::params![port as i64, now(), service_id]).ok();
        set_status(&st, &dep_id, "running", None);
        return;
    }

    let mut cmd = tokio::process::Command::new("sh");
    cmd.arg("-c").arg(&start_cmd).current_dir(&src_dir);
    for (k, v) in &envs {
        cmd.env(k, v);
    }
    cmd.env("PORT", port.to_string());
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            set_status(&st, &dep_id, "failed", Some(&format!("start spawn failed: {}", e)));
            return;
        }
    };
    let pid = child.id().unwrap_or(0);
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // stream runtime logs
    if let Some(out) = stdout {
        let stc = st.clone();
        let didc = dep_id.clone();
        tokio::spawn(async move {
            let mut r = BufReader::new(out).lines();
            while let Ok(Some(line)) = r.next_line().await {
                append_log(&stc, &didc, "runtime", &format!("{}\n", line));
            }
        });
    }
    if let Some(err) = stderr {
        let stc = st.clone();
        let didc = dep_id.clone();
        tokio::spawn(async move {
            let mut r = BufReader::new(err).lines();
            while let Ok(Some(line)) = r.next_line().await {
                append_log(&stc, &didc, "runtime", &format!("{}\n", line));
            }
        });
    }

    // store process
    {
        let mut rt = st.runtime.lock().await;
        rt.processes.insert(
            service_id.clone(),
            RunningProcess {
                pid,
                port,
                service_id: service_id.clone(),
                deployment_id: dep_id.clone(),
                child: Some(child),
                started_at: chrono::Utc::now(),
            },
        );
    }

    // health check: tcp connect
    let mut healthy = false;
    for _ in 0..30 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        // check process still alive
        {
            let mut rt = st.runtime.lock().await;
            if let Some(rp) = rt.processes.get_mut(&service_id) {
                if let Some(child) = rp.child.as_mut() {
                    match child.try_wait() {
                        Ok(Some(status)) => {
                            // exited
                            set_status(&st, &dep_id, "crashed", Some(&format!("process exited: {}", status)));
                            // cleanup
                            rt.processes.remove(&service_id);
                            return;
                        }
                        Ok(None) => {}
                        Err(_) => {}
                    }
                }
            }
        }
        if tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
            healthy = true;
            break;
        }
    }

    if healthy {
        let conn = st.db.lock().unwrap();
        conn.execute(
            "UPDATE deployments SET status='running',port=?1,pid=?2,started_at=?3 WHERE id=?4",
            rusqlite::params![port as i64, pid as i64, now(), dep_id],
        )
        .ok();
        conn.execute("UPDATE services SET status='running',port=?1,updated_at=?2 WHERE id=?3", rusqlite::params![port as i64, now(), service_id]).ok();
        drop(conn);
        set_status(&st, &dep_id, "running", None);
        // spawn crash watcher
        let stc = st.clone();
        let sidc = service_id.clone();
        let didc = dep_id.clone();
        tokio::spawn(async move {
            crash_watcher(stc, sidc, didc).await;
        });
    } else {
        // kill
        {
            let mut rt = st.runtime.lock().await;
            if let Some(mut rp) = rt.processes.remove(&service_id) {
                if let Some(mut child) = rp.child.take() {
                    let _ = child.kill().await;
                }
            }
        }
        set_status(&st, &dep_id, "failed", Some("health check failed (port not reachable)"));
        let conn = st.db.lock().unwrap();
        conn.execute("UPDATE services SET status='failed',updated_at=?1 WHERE id=?2", rusqlite::params![now(), service_id]).ok();
    }
}

async fn crash_watcher(st: AppState, service_id: String, dep_id: String) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let mut exited = false;
        let mut status_code = String::new();
        {
            let mut rt = st.runtime.lock().await;
            if let Some(rp) = rt.processes.get_mut(&service_id) {
                if let Some(child) = rp.child.as_mut() {
                    match child.try_wait() {
                        Ok(Some(s)) => {
                            exited = true;
                            status_code = s.to_string();
                        }
                        _ => {}
                    }
                }
            } else {
                // process removed; stop watching
                return;
            }
        }
        if exited {
            {
                let mut rt = st.runtime.lock().await;
                rt.processes.remove(&service_id);
            }
            set_status(&st, &dep_id, "crashed", Some(&format!("process exited: {}", status_code)));
            let conn = st.db.lock().unwrap();
            conn.execute("UPDATE services SET status='crashed',updated_at=?1 WHERE id=?2", rusqlite::params![now(), service_id]).ok();
            return;
        }
    }
}

async fn find_free_port(start: u16) -> u16 {
    for p in start..start + 1000 {
        if tokio::net::TcpListener::bind(("127.0.0.1", p)).await.is_ok() {
            return p;
        }
    }
    start
}

fn augmented_path() -> String {
    let base = std::env::var("PATH").unwrap_or_default();
    let cargo = format!("{}/.cargo/bin", std::env::var("HOME").unwrap_or_else(|_| "/root".to_string()));
    format!("{}:/usr/local/bin:/usr/bin:/bin:{}", cargo, base)
}
