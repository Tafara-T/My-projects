use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use jsonwebtoken::{decode, DecodingKey, Validation, Algorithm};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::models::{AgentExecutionRequest, ExecutionResult};
use crate::state::GatewayState;

#[derive(Deserialize)]
struct AgentClaims {
    sub: String,
    tenant_id: String,
    jti: String,
}

pub async fn execute_tool(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(req): Json<AgentExecutionRequest>,
) -> Response {
    // 1. Inline JWT Validation (Bypasses custom extractor E0195 compiler bug)
    let auth_header = match headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        Some(h) => h,
        None => return (StatusCode::UNAUTHORIZED, Json(json!({"error": "Missing authorization token"}))).into_response(),
    };

    let token = match auth_header.strip_prefix("Bearer ") {
        Some(t) => t,
        None => return (StatusCode::UNAUTHORIZED, Json(json!({"error": "Invalid token format"}))).into_response(),
    };

    let secret = b"placeholder_secret_for_v01";
    let decoding_key = DecodingKey::from_secret(secret);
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

    // 2. Check revocation (Fail fast)
    if state.revoked_identities.contains(&agent_id) {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "Agent identity revoked"}))).into_response();
    }

    // 3. Check idempotency
    let idem_key = format!("{}:{}", agent_id, req.idempotency_key);
    if let Some(cached_result) = state.idempotency_cache.get(&idem_key).await {
        return (StatusCode::OK, Json(cached_result)).into_response();
    }

    // 4. Check policy
    let cache_key = format!("{}:{}:{}", tenant_id, agent_id, req.tool_name);
    let policy = match state.policy_cache.get(&cache_key).await {
        Some(p) => p,
        None => return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error": "Policy unavailable"}))).into_response(),
    };

    if !policy.allowed_actions.contains(&req.action) {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "Action not permitted"}))).into_response();
    }

    // 5. Mock execution
    let result = ExecutionResult {
        status_code: 200,
        response_body: json!({"status": "success", "tool": req.tool_name, "action": req.action}),
        executed_at: Utc::now(),
    };

    // 6. Durable audit
    if policy.requires_durable_audit {
        let _ = state.audit_wal.write_event(&json!({
            "tenant_id": tenant_id,
            "agent_id": agent_id,
            "tool": req.tool_name,
            "action": req.action,
            "result": "success"
        })).await;
    }

    // 7. Cache and return
    state.idempotency_cache.insert(idem_key, result.clone()).await;

    (StatusCode::OK, Json(result)).into_response()
}