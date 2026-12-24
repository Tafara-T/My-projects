use std::env;
use tracing_subscriber;

use crate::handlers::execute_tool;
use crate::services::nats_service::start_nats_subscriber;
use crate::state::GatewayState;

mod audit_wal;
mod handlers;
mod models;
mod services;
mod state;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();
    tracing::info!("TCDP Rust Gateway starting...");

    let jwt_secret = env::var("TCDP_JWT_SECRET")
        .unwrap_or_else(|_| "placeholder_secret_for_v01".to_string());

    // FIX: Do not wrap in Arc. GatewayState is Clone.
    let state = GatewayState::new(jwt_secret);

    let nats_state = state.clone();
    let nats_url = env::var("NATS_URL").unwrap_or_else(|_| "nats://localhost:4222".to_string());
    tokio::spawn(async move {
        if let Err(e) = start_nats_subscriber(nats_state, &nats_url).await {
            tracing::error!("NATS subscriber failed: {}", e);
        }
    });

    let app = axum::Router::new()
        .route("/agent/execute", axum::routing::post(execute_tool))
        .with_state(state); // FIX: Pass by value

    let port = env::var("PORT").unwrap_or_else(|_| "3000".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("Gateway listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
