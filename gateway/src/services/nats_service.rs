use tracing::{info, warn, error};
use jsonwebtoken::{decode, DecodingKey, Validation, Algorithm};
use futures::StreamExt;

use crate::models::ControlPlaneClaims;
use crate::state::GatewayState;

pub struct NatsSubscriber {
    state: GatewayState,
    decoding_key: DecodingKey,
}

impl NatsSubscriber {
    pub fn new(state: GatewayState) -> Self {
        let secret = b"tafara-nats-control-plane-shared-secret-v01";
        let decoding_key = DecodingKey::from_secret(secret);
        Self { state, decoding_key }
    }

    pub async fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        info!("Connecting to NATS for policy updates...");
        let nc = async_nats::connect("nats://localhost:4222").await?;
        info!("Successfully connected to NATS subscriber");

        let state_clone = self.state.clone();
        let decoding_key = self.decoding_key.clone();
        
        tokio::spawn(async move {
            if let Err(e) = subscribe_to_updates(nc, state_clone, decoding_key).await {
                error!("NATS subscriber task failed: {}", e);
            }
        });
        Ok(())
    }
}

async fn subscribe_to_updates(
    nc: async_nats::Client,
    state: GatewayState,
    decoding_key: DecodingKey,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut sub = nc.subscribe("tafara.policy.>").await?;
    info!("Subscribed to tafara.policy.>");

    let mut validation = Validation::new(Algorithm::HS256);
    validation.set_issuer(&["tafara-control-plane"]);

    while let Some(msg) = sub.next().await {
        let payload_str = String::from_utf8_lossy(&msg.payload);
        
        let token_data = match decode::<ControlPlaneClaims>(&payload_str, &decoding_key, &validation) {
            Ok(data) => data,
            Err(e) => {
                warn!("Failed to decode or verify NATS JWT: {}", e);
                continue;
            }
        };
        
        let data = token_data.claims.data;
        
        match data.msg_type {
            crate::models::MessageType::Update => {
                if let Some(policy) = data.policy {
                    let cache_key = format!("{}:{}:{}", data.tenant_id, data.identity_id, data.resource_type.as_deref().unwrap_or("unknown"));
                    let cached_policy = crate::models::CachedPolicy {
                        allowed_actions: policy.allowed_actions,
                        requires_human_approval: policy.requires_human_approval,
                        requires_durable_audit: policy.requires_durable_audit,
                        valid_until: policy.valid_until,
                        version: data.version,
                    };
                    // FIX: Added .clone() here as suggested by the compiler
                    state.policy_cache.insert(cache_key.clone(), cached_policy).await;
                    info!("Updated policy cache for {} (v{})", cache_key, data.version);
                }
            }
            crate::models::MessageType::RevokeIdentity => {
                state.revoked_identities.insert(data.identity_id);
                info!("Added identity {} to revocation set", data.identity_id);
            }
        }
    }
    Ok(())
}
