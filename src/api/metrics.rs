use crate::api::auth::require_user;
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use serde_json::json;
use sysinfo::{Pid, System};

pub async fn service_metrics(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(service_id): Path<String>,
) -> Result<Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    let claims = require_user(&st, &headers)?;
    let (status, port, pid): (String, i64, i64) = {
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
        conn.query_row(
            "SELECT status,port,pid FROM services WHERE id=?1",
            [&service_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap_or(("unknown".into(), 0, 0))
    };

    // ownership check already done; runtime process check
    let mut rt_pid = pid;
    {
        let rt = st.runtime.lock().await;
        if let Some(rp) = rt.processes.get(&service_id) {
            rt_pid = rp.pid as i64;
        }
    }

    let mut sys = System::new_all();
    sys.refresh_all();
    let (cpu, mem_bytes, uptime) = if rt_pid > 0 {
        if let Some(proc) = sys.process(Pid::from_u32(rt_pid as u32)) {
            (Some(proc.cpu_usage()), Some(proc.memory()), None::<u64>)
        } else {
            (None, None, None)
        }
    } else {
        (None, None, None)
    };

    // system-wide
    let total_mem = sys.total_memory();
    let used_mem = sys.used_memory();

    Ok(Json(json!({
        "service_id": service_id,
        "status": status,
        "port": port,
        "pid": rt_pid,
        "process": {
            "cpu_percent": cpu,
            "memory_bytes": mem_bytes,
        },
        "host": {
            "total_memory_bytes": total_mem,
            "used_memory_bytes": used_mem,
            "cpu_count": sys.cpus().len(),
        },
        "note": "Process metrics from /proc via sysinfo; N/A when process not running."
    })))
}
