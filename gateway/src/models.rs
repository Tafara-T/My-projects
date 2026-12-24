use serde::{Deserialize, Serialize};
use uuid::Uuid;
use chrono::{DateTime, Utc};

#[allow(dead_code)]
#[derive(Debug, Deserialize, Serialize)]
pub struct AgentClaims {
    pub sub: String,
    pub tenant_id: String,
    pub jti: String,
    pub iat: i64,
    pub exp: i64,
}

// F2 FIX: Dedicated struct for approval tokens
#[derive(Debug, Serialize, Deserialize)]
pub struct ApprovalClaims {
    pub jti: String,
    pub tenant_id: String,
    pub agent_id: String,
    pub action: String,
    pub payload_hash: String,
    pub exp: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct AgentExecutionRequest {
    pub tool_name: String,
    pub action: String,
    pub payload: serde_json::Value,
    pub idempotency_key: String,
    pub approval_token: Option<String>, // F2: Added for human-in-the-loop
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CachedPolicy {
    pub allowed_actions: Vec<String>,
    pub requires_human_approval: bool,
    pub requires_durable_audit: bool,
    pub valid_until: DateTime<Utc>,
    pub version: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ExecutionResult {
    pub status_code: u16,
    pub response_body: serde_json::Value,
    pub executed_at: chrono::DateTime<chrono::Utc>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Policy {
    pub version: i64,
    pub msg_type: String,
    pub tenant_id: String,
    pub identity_id: String,
    pub resource_type: Option<String>,
    pub resource_name: Option<String>,
    pub allowed_actions: Vec<String>,
    pub requires_human_approval: bool,
    pub requires_durable_audit: bool,
    pub valid_until: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize, Serialize)]
pub struct ControlPlaneMessage {
    pub version: u64,
    pub msg_type: MessageType,
    pub tenant_id: Uuid,
    pub identity_id: Uuid,
    #[serde(default)]
    pub resource_type: Option<String>,
    #[serde(default)]
    pub resource_name: Option<String>,
    #[serde(default)]
    pub policy: Option<PolicyData>,
}

#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MessageType {
    Update,
    RevokeIdentity,
}

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct PolicyData {
    pub allowed_actions: Vec<String>,
    pub requires_human_approval: bool,
    pub requires_durable_audit: bool,
    pub valid_until: DateTime<Utc>,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct ControlPlaneClaims {
    pub jti: String,
    pub iat: i64,
    pub iss: String,
    pub data: ControlPlaneMessage,
}