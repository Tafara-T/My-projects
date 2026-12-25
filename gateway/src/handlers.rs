use governor::clock::{Clock, QuantaClock};
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use jsonwebtoken::{decode, DecodingKey, Validation, Algorithm};
use serde_json::json;
use uuid::Uuid;
use sha2::{Digest, Sha256};

use crate::models::{AgentClaims, ApprovalClaims, AgentExecutionRequest, ExecutionResult};
use crate::state::GatewayState;

pub async fn execute_tool(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(req): Json<AgentExecutionRequest>,
) -> Response {
    let auth_header = match headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        Some(h) => h,
        None => return (StatusCode::UNAUTHORIZED, Json(json!({"error": "Missing authorization token"}))).into_response(),
    };

    let token = match auth_header.strip_prefix("Bearer ") {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid token format"}))).into_response(),
    };

    let decoding_key = DecodingKey::from_secret(state.jwt_secret.as_bytes());
    let mut validation = Validation::new(Algorithm::HS256);
    validation.validate_exp = true;

    let token_data = match decode::<AgentClaims>(token, &decoding_key, &validation) {
        Ok(data) => data,
        Err(e) => return (StatusCode::UNAUTHORIZED, Json(json!({"error": format!("Invalid token: {}", e)}))).into_response(),
    };

    let claims = token_data.claims;
    let tenant_id = match Uuid::parse_str(&claims.tenant_id) {
        Ok(id) => id,
        Err(_) => return (StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid tenant_id"}))).into_response(),
    };
    let agent_id = match Uuid::parse_str(&claims.sub) {
        Ok(id) => id,
        Err(_) => return (StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid agent_id"}))).into_response(),
    };

    // NEW: Per-tenant rate limiting check
    let rate_limit_key = tenant_id.to_string();
    if let Err(not_until) = state.rate_limiter.check_key(&rate_limit_key) {
        let wait_secs = not_until.wait_time_from(QuantaClock::default().now()).as_secs();
        tracing::warn!("Rate limit exceeded for tenant {}", tenant_id);
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, wait_secs.to_string())],
            Json(json!({
                "error": "Rate limit exceeded",
                "retry_after_seconds": wait_secs
            }))
        ).into_response();
    }

    let revoke_key = format!("{}:{}", tenant_id, agent_id);
    if state.revoked_identities.contains(&revoke_key) {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "Agent identity revoked"}))).into_response();
    }

    let cache_key = format!("{}:{}:{}", tenant_id, agent_id, req.tool_name);
    let policy = match state.policy_cache.get(&cache_key).await {
        Some(p) => p,
        None => return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error": "Policy unavailable"}))).into_response(),
    };

    if !policy.allowed_actions.contains(&req.action) {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "Action not permitted"}))).into_response();
    }

    if policy.requires_human_approval {
        let approval_token = match req.approval_token.as_ref() {
            Some(t) => t,
            None => return (StatusCode::FORBIDDEN, Json(json!({"error": "Human approval token required"}))).into_response(),
        };

        let mut approval_validation = Validation::new(Algorithm::HS256);
        approval_validation.validate_exp = true;
        
        let approval_decoding_key = DecodingKey::from_secret(state.approval_secret.as_bytes());
        let approval_data = match decode::<ApprovalClaims>(approval_token, &approval_decoding_key, &approval_validation) {
            Ok(data) => data,
            Err(_) => return (StatusCode::FORBIDDEN, Json(json!({"error": "Invalid or expired approval token"}))).into_response(),
        };

        let approval_claims = approval_data.claims;

        if approval_claims.agent_id != claims.sub {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "Approval token agent mismatch"}))).into_response();
        }

        if approval_claims.action != req.action {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "Approval token action mismatch"}))).into_response();
        }

        let payload_str = serde_json::to_string(&req.payload).unwrap_or_default();
        let actual_payload_hash = hex::encode(Sha256::digest(payload_str.as_bytes()));
        if approval_claims.payload_hash != actual_payload_hash {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "Approval token payload hash mismatch"}))).into_response();
        }

        // F3 FIX: Atomic check-and-insert using DashSet to prevent race conditions
        // insert() returns true if the value was newly inserted, false if it already existed.
        if !state.consumed_jtis.insert(approval_claims.jti.clone()) {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "Approval token already consumed"}))).into_response();
        }
    }

    let idem_key = format!("{}:{}:v{}", agent_id, req.idempotency_key, policy.version);
    if let Some(cached_result) = state.idempotency_cache.get(&idem_key).await {
        return (StatusCode::OK, Json(cached_result)).into_response();
    }

    let tool_config = match state.tool_registry.get(&req.tool_name) {
        Some(config) => config.clone(),
        None => return (StatusCode::NOT_FOUND, Json(json!({"error": "Tool not configured in registry"}))).into_response(),
    };

    let mut outbound_headers = reqwest::header::HeaderMap::new();
    outbound_headers.insert(reqwest::header::CONTENT_TYPE, "application/json".parse().unwrap());
    
    for (key, value) in &tool_config.headers_to_inject {
        if let Ok(header_value) = value.parse() {
            if let Ok(header_name) = key.parse::<reqwest::header::HeaderName>() {
                outbound_headers.insert(header_name, header_value);
            }
        }
    }

    let client = &state.http_client;
    let response = match client
        .post(&tool_config.target_url)
        .headers(outbound_headers)
        .json(&req.payload)
        .send()
        .await
    {
        Ok(resp) => resp,
        Err(e) => return (StatusCode::BAD_GATEWAY, Json(json!({"error": format!("Tool proxy failed: {}", e)}))).into_response(),
    };

    let status_code = response.status().as_u16();
    let mut response_body: serde_json::Value = response.json().await.unwrap_or_else(|_| json!({"error": "Invalid JSON from tool"}));

    if let Some(headers) = response_body.get_mut("headers") {
        if let Some(headers_obj) = headers.as_object_mut() {
            for key in tool_config.headers_to_inject.keys() {
                headers_obj.remove(key);
            }
            headers_obj.remove("Authorization");
        }
    }

    let result = ExecutionResult {
        status_code,
        response_body: response_body.clone(),
        executed_at: Utc::now(),
    };

    if policy.requires_durable_audit {
        if let Err(e) = state.audit_wal.write_event(&json!({
            "tenant_id": tenant_id,
            "agent_id": agent_id,
            "tool": req.tool_name,
            "action": req.action,
            "result": "success",
            "status_code": status_code
        })).await {
            tracing::error!("CRITICAL: Audit WAL write failed: {}", e);
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": "Audit logging failed, execution aborted"}))).into_response();
        }
    }

    state.idempotency_cache.insert(idem_key, result.clone()).await;

    (StatusCode::from_u16(status_code).unwrap_or(StatusCode::OK), Json(result)).into_response()
}
