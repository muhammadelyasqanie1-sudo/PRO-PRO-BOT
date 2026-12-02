mod auth;
mod config;
mod crypto;
mod db;
mod models;
mod state;

mod api;

use crate::config::Config;
use crate::state::AppState;
use axum::routing::{get, post};
use axum::Router;
use std::net::SocketAddr;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

#[tokio::main]
async fn main() {
    env_logger::init();
    let cfg = Config::from_env();
    let state = AppState::new(cfg.clone());
    let app = build_router(state, &cfg);

    let addr: SocketAddr = format!("{}:{}", cfg.web_host, cfg.web_port)
        .parse()
        .expect("valid addr");
    log::info!("AFG Cloud listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

fn build_router(state: AppState, cfg: &Config) -> Router {
    let api = Router::new()
        .route("/health", get(api::health::health))
        .route("/auth/register", post(api::auth::register))
        .route("/auth/login", post(api::auth::login))
        .route("/auth/me", get(api::auth::me))
        .route("/projects", get(api::projects::list).post(api::projects::create))
        .route("/projects/{id}", get(api::projects::get).put(api::projects::update).delete(api::projects::delete))
        .route("/projects/{id}/services", get(api::services::list).post(api::services::create))
        .route("/services/{id}", get(api::services::get).put(api::services::update).delete(api::services::delete))
        .route("/services/{id}/env", get(api::env_vars::list).post(api::env_vars::create))
        .route("/services/{id}/env/{key}", axum::routing::put(api::env_vars::update).delete(api::env_vars::delete))
        .route("/services/{id}/deploy", post(api::deployments::deploy))
        .route("/services/{id}/deployments", get(api::deployments::list))
        .route("/deployments/{id}", get(api::deployments::get))
        .route("/deployments/{id}/logs", get(api::deployments::logs))
        .route("/deployments/{id}/cancel", post(api::deployments::cancel))
        .route("/services/{id}/start", post(api::runtime::start))
        .route("/services/{id}/stop", post(api::runtime::stop))
        .route("/services/{id}/restart", post(api::runtime::restart))
        .route("/services/{id}/redeploy", post(api::runtime::redeploy))
        .route("/services/{id}/metrics", get(api::metrics::service_metrics))
        .route("/github/connect", post(api::github::connect))
        .route("/github/repos", get(api::github::repos))
        .route("/github/disconnect", post(api::github::disconnect))
        .route("/admin/overview", get(api::admin::overview))
        .route("/admin/users", get(api::admin::users))
        .with_state(state.clone());

    let mut router = Router::new().nest("/api", api);

    // static frontend
    let dist = cfg.frontend_dir.clone();
    if std::path::Path::new(&dist).exists() {
        let serve_dir = ServeDir::new(&dist).fallback(ServeFile::new(format!("{}/index.html", dist)));
        router = router.fallback_service(serve_dir);
    } else {
        router = router.route("/", get(|| async { "AFG Cloud control plane running. Frontend not built." }));
    }

    router.layer(CorsLayer::permissive()).layer(TraceLayer::new_for_http())
}