use crm_core::ports::MemoryFiles;
use crm_core::SystemClock;
use crm_server::{bootstrap, ServerState};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let (mut db, key) = match bootstrap::open_from_env() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("启动失败：{e}");
            std::process::exit(2);
        }
    };
    let password =
        std::env::var("CRM_ADMIN_PASSWORD").unwrap_or_else(|_| "AdminPassw0rd!".to_string());
    match bootstrap::ensure_admin(&mut db, &password) {
        Ok(status) => eprintln!("初始化：{status}"),
        Err(e) => {
            eprintln!("初始化失败：{}", e.0.message);
            std::process::exit(2);
        }
    }
    let state = ServerState::new(db, Arc::new(MemoryFiles::new()), key, Arc::new(SystemClock));
    let addr = std::env::var("CRM_BIND").unwrap_or_else(|_| "127.0.0.1:8787".to_string());
    let cors = CorsLayer::new()
        .allow_origin([
            "https://localhost:5173".parse().expect("origin"),
            "http://localhost:5173".parse().expect("origin"),
        ])
        .allow_methods(Any)
        .allow_headers(Any);
    let app = crm_server::router(state).layer(cors);
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    eprintln!("crm-server 监听 http://{addr}");
    axum::serve(listener, app).await.expect("serve");
}
