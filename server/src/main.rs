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
    // 浏览器开发端口 + Tauri 在线客户端 WebView 来源；额外来源可用 CRM_CORS_ORIGINS 逗号分隔。
    let mut origins: Vec<axum::http::HeaderValue> = vec![
        "https://localhost:5173".parse().expect("origin"),
        "http://localhost:5173".parse().expect("origin"),
        "tauri://localhost".parse().expect("origin"),
        "http://tauri.localhost".parse().expect("origin"),
        "https://tauri.localhost".parse().expect("origin"),
    ];
    if let Ok(extra) = std::env::var("CRM_CORS_ORIGINS") {
        for origin in extra.split(',').map(str::trim).filter(|v| !v.is_empty()) {
            if let Ok(value) = origin.parse::<axum::http::HeaderValue>() {
                origins.push(value);
            } else {
                eprintln!("忽略无效 CORS 来源: {origin}");
            }
        }
    }
    let cors = CorsLayer::new()
        .allow_origin(origins)
        .allow_methods(Any)
        .allow_headers(Any);
    let app = crm_server::router(state).layer(cors);
    let listener = tokio::net::TcpListener::bind(&addr).await.expect("bind");
    eprintln!("crm-server 监听 http://{addr}");
    axum::serve(listener, app).await.expect("serve");
}
