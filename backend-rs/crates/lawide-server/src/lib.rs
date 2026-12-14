//! Japan Law IDE Viewer — Rust Axum HTTP Server library.

pub mod config;
pub mod hover;
pub mod query;
pub mod routes;
pub mod security;
pub mod state;
pub mod static_files;

pub use config::ServerConfig;
pub use routes::build_router;
pub use state::AppState;
