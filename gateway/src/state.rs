use std::sync::Arc;
use dashmap::DashSet;
use moka::future::Cache;
use jsonwebtoken::DecodingKey;
use reqwest::Client;

use crate::models::{CachedPolicy, ExecutionResult};
use crate::audit_wal::AuditWal;

#[derive(Clone)]
pub struct GatewayState {
    pub jwt_decoding_key: Arc<DecodingKey>,
    pub revoked_identities: Arc<DashSet<uuid::Uuid>>,
    pub policy_cache: Arc<Cache<String, CachedPolicy>>,
    pub consumed_jtis: Arc<Cache<uuid::Uuid, ()>>,
    pub idempotency_cache: Arc<Cache<String, ExecutionResult>>,
    pub audit_wal: Arc<AuditWal>,
    pub http_client: Client, // For proxying tool calls
    // pub tool_credentials: Arc<ToolCredentialStore>, // Omitted for brevity
}