//! Japan Law IDE Viewer — Rust Axum HTTP server entrypoint (`lawide-server`).

use std::net::SocketAddr;

use lawide_server::{build_router, AppState, ServerConfig};
use tokio::net::TcpListener;
use tracing::info;

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => {
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received SIGINT, shutting down gracefully...");
        }
        _ = terminate => {
            info!("Received SIGTERM, shutting down gracefully...");
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,sqlx=warn")),
        )
        .init();

    let config = ServerConfig::from_env();
    let bind_addr = config.socket_addr()?;

    let state = AppState::initialize(config).await?;
    let app = build_router(state);

    let listener = TcpListener::bind(bind_addr).await?;
    let actual_addr = listener.local_addr()?;

    println!("LawIDE Rust Backend listening on http://{actual_addr}");
    info!("LawIDE Rust Backend listening on http://{actual_addr}");

    // `ConnectInfo` exposes the TCP peer address so first-time setup can be restricted to
    // loopback clients (see `lawide_auth::router`).
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    info!("LawIDE Rust Backend stopped cleanly.");
    Ok(())
}
