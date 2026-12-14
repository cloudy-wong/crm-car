pub mod admin;
pub mod attachments;
pub mod auth;
pub mod bootstrap;
pub mod dr;
pub mod error;
pub mod export;
pub mod http;
pub mod identity;
pub mod state;

pub use http::router;
pub use state::ServerState;

pub fn build_router(state: ServerState) -> axum::Router {
    router(state)
}
