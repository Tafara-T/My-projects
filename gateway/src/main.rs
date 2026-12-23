mod models;
mod state;
mod audit_wal;
mod handlers;
mod services;

use axum::{routing::post, Router, extract::DefaultBodyLimit};
use jsonwebtoken::DecodingKey;
use std::sync::Arc;
use tower_http::limit::RequestBodyLimitLayer;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new("info"))
        .with(tracing_subscriber::fmt::layer().json())
        .init();

    tracing::info!("TCDP Rust Gateway starting...");

        // Replace the old audit_wal initialization with this:
    let audit_wal = Arc::new(audit_wal::AuditWal::new(std::path::PathBuf::from("/tmp/tafara_audit.wal")));
    let decoding_key = DecodingKey::from_secret(b"placeholder_secret_for_v01");

    let state = state::GatewayState {
        jwt_decoding_key: Arc::new(decoding_key),
        revoked_identities: Arc::new(dashmap::DashSet::new()),
        policy_cache: Arc::new(moka::future::Cache::new(10_000)),
        consumed_jtis: Arc::new(moka::future::Cache::new(10_000)),
        idempotency_cache: Arc::new(moka::future::Cache::new(10_000)),
        audit_wal,
        http_client: reqwest::Client::builder().timeout(std::time::Duration::from_secs(5)).build()?,
    };

    // Start NATS Subscriber in the background
    let nats_subscriber = services::nats_service::NatsSubscriber::new(state.clone());
    nats_subscriber.start().await?;

    let app = Router::new()
        .route("/agent/execute", post(handlers::execute_tool))
        .with_state(state)
        .layer(DefaultBodyLimit::max(1024 * 50))
        .layer(RequestBodyLimitLayer::new(1024 * 50));

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    tracing::info!("Gateway listening on 0.0.0.0:3000");
    axum::serve(listener, app).await?;

    Ok(())
}
