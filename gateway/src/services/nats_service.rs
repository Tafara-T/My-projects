use crate::models::{ControlPlaneClaims, MessageType, Policy};
use crate::state::GatewayState;
use futures::StreamExt; // FIX: Use futures crate
use tracing;

pub async fn start_nats_subscriber(
    state: GatewayState, // FIX: Take by value (it's Clone)
    nats_url: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    tracing::info!("Connecting to NATS for policy updates...");
    let client = async_nats::connect(nats_url).await?;
    tracing::info!("Successfully connected to NATS subscriber");
    
    let mut sub = client.subscribe("tafara.policy.>").await?;
    tracing::info!("Subscribed to tafara.policy.>");

    while let Some(msg) = sub.next().await {
        let payload_str = String::from_utf8_lossy(&msg.payload);
        
        let secret = b"tafara-nats-control-plane-shared-secret-v01";
        let decoding_key = jsonwebtoken::DecodingKey::from_secret(secret);
        let mut validation = jsonwebtoken::Validation::new(jsonwebtoken::Algorithm::HS256);
        validation.validate_exp = true;

        let token_data = match jsonwebtoken::decode::<ControlPlaneClaims>(&payload_str, &decoding_key, &validation) {
            Ok(data) => data,
            Err(e) => {
                tracing::warn!("Failed to decode or verify NATS JWT: {}", e);
                continue;
            }
        };

        let msg_data = token_data.claims.data;

        if msg_data.msg_type == MessageType::RevokeIdentity { 
            let revoke_key = format!("{}:{}", msg_data.tenant_id, msg_data.identity_id);
            state.revoked_identities.insert(revoke_key);
            tracing::info!("Added identity {} to revocation set", msg_data.identity_id);
            continue; 
        }

        if msg_data.msg_type == MessageType::Update {
            if let Some(policy_data) = msg_data.policy {
                let cache_key = format!("{}:{}:{}", msg_data.tenant_id, msg_data.identity_id, msg_data.resource_name.clone().unwrap_or_default());
                
                let full_policy = Policy {
                    version: msg_data.version as i64,
                    msg_type: "UPDATE".to_string(),
                    tenant_id: msg_data.tenant_id.to_string(),
                    identity_id: msg_data.identity_id.to_string(),
                    resource_type: msg_data.resource_type.map(|r| r.to_string()), 
                    resource_name: msg_data.resource_name.map(|r| r.to_string()),
                    allowed_actions: policy_data.allowed_actions,
                    requires_human_approval: policy_data.requires_human_approval,
                    requires_durable_audit: policy_data.requires_durable_audit,
                    valid_until: Some(policy_data.valid_until.to_rfc3339()),
                };

                if let Some(current_policy) = state.policy_cache.get(&cache_key).await {
                    if full_policy.version <= current_policy.version {
                        tracing::info!("Ignoring stale policy update for {} (v{} <= v{})", cache_key, full_policy.version, current_policy.version);
                        continue;
                    }
                }

                state.policy_cache.insert(cache_key.clone(), full_policy).await;
                tracing::info!("Updated policy cache for {} (v{})", cache_key, msg_data.version);
            }
        }
    }

    Ok(())
}
