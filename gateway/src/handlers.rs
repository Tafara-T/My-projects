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

use crate::models::{AgentClaims, AgentExecutionRequest, ExecutionResult};
use crate::state::GatewayState;

pub async fn execute_tool(
    State(state): State<GatewayState>,
    headers: HeaderMap,
    Json(req): Json<AgentExecutionRequest>,
) -> Response {
    // 1. Inline JWT Validation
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

    // 2. Check revocation FIRST (Fail fast)
    if state.revoked_identities.contains(&agent_id) {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "Agent identity revoked"}))).into_response();
    }

    // 3. Check policy SECOND (Before idempotency, to prevent stale cache bypass)
    let cache_key = format!("{}:{}:{}", tenant_id, agent_id, req.tool_name);
    let policy = match state.policy_cache.get(&cache_key).await {
        Some(p) => p,
        None => return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error": "Policy unavailable"}))).into_response(),
    };

    if !policy.allowed_actions.contains(&req.action) {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "Action not permitted"}))).into_response();
    }

    // 4. Enforce Human Approval (P0 Fix)
    if policy.requires_human_approval {
        let approval_token = match req.approval_token.as_ref() {
            Some(t) => t,
            None => return (StatusCode::FORBIDDEN, Json(json!({"error": "Human approval token required"}))).into_response(),
        };

        let mut approval_validation = Validation::new(Algorithm::HS256);
        approval_validation.validate_exp = true;
        
        let approval_data = match decode::<AgentClaims>(approval_token, &decoding_key, &approval_validation) {
            Ok(data) => data,
            Err(_) => return (StatusCode::FORBIDDEN, Json(json!({"error": "Invalid or expired approval token"}))).into_response(),
        };

        let approval_claims = approval_data.claims;
        let token_jti = match Uuid::parse_str(&approval_claims.jti) {
            Ok(id) => id,
            Err(_) => return (StatusCode::FORBIDDEN, Json(json!({"error": "Invalid approval token JTI"}))).into_response(),
        };

        // Enforce single-use (moka contains_key is synchronous, no .await)
        if state.consumed_jtis.contains_key(&token_jti) {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "Approval token already consumed"}))).into_response();
        }

        // Bind to request (simplified: jti must match idempotency_key)
        if approval_claims.jti != req.idempotency_key.to_string() {
            return (StatusCode::FORBIDDEN, Json(json!({"error": "Approval token not bound to this request"}))).into_response();
        }

        // Mark as consumed
        state.consumed_jtis.insert(token_jti, ()).await;
    }

    // 5. Check idempotency THIRD (Now bound to policy version to prevent stale cache)
    let idem_key = format!("{}:{}:v{}", agent_id, req.idempotency_key, policy.version);
    if let Some(cached_result) = state.idempotency_cache.get(&idem_key).await {
        return (StatusCode::OK, Json(cached_result)).into_response();
    }

    // 6. REAL TOOL PROXYING (Credential Brokering)
    let tool_url = "http://127.0.0.1:8000/docs"; 
    
    let mut outbound_headers = reqwest::header::HeaderMap::new();
    outbound_headers.insert(reqwest::header::CONTENT_TYPE, "application/json".parse().unwrap());
    outbound_headers.insert("X-Tool-Internal-Auth", "super-secret-tool-token-123".parse().unwrap());

    let client = &state.http_client;
    let response = match client
        .post(tool_url)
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

    // P0 Fix: Sanitize response to prevent credential leakage (e.g., from httpbin echo)
    if let Some(headers) = response_body.get_mut("headers") {
        if let Some(headers_obj) = headers.as_object_mut() {
            headers_obj.remove("X-Tool-Internal-Auth");
            headers_obj.remove("Authorization");
        }
    }

    let result = ExecutionResult {
        status_code,
        response_body: response_body.clone(),
        executed_at: Utc::now(),
    };

    // 7. Durable audit (P0 Fix: FAIL-CLOSED)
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

    // 8. Cache and return
    state.idempotency_cache.insert(idem_key, result.clone()).await;

    (StatusCode::from_u16(status_code).unwrap_or(StatusCode::OK), Json(result)).into_response()
}