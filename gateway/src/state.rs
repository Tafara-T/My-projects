use dashmap::DashMap;
use dashmap::DashSet;
use governor::{Quota, RateLimiter, clock::DefaultClock, state::keyed::DefaultKeyedStateStore};
use moka::future::Cache;
use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::Arc;

use crate::audit_wal::AuditWal;
use crate::models::{ExecutionResult, Policy};

#[derive(Clone, Debug)]
pub struct ToolConfig {
    pub target_url: String,
    pub headers_to_inject: HashMap<String, String>,
}

// K=String, S=DefaultKeyedStateStore<String>, C=DefaultClock
pub type TenantRateLimiter = RateLimiter<String, DefaultKeyedStateStore<String>, DefaultClock>;

#[derive(Clone)]
pub struct GatewayState {
    pub policy_cache: Arc<Cache<String, Policy>>,
    pub idempotency_cache: Arc<Cache<String, ExecutionResult>>,
    pub consumed_jtis: Arc<Cache<String, ()>>,
    pub revoked_identities: Arc<DashSet<String>>,
    pub http_client: reqwest::Client,
    pub audit_wal: Arc<AuditWal>,
    pub jwt_secret: String,
    pub tool_registry: Arc<DashMap<String, ToolConfig>>,
    pub rate_limiter: Arc<TenantRateLimiter>,
}

impl GatewayState {
    pub fn new(jwt_secret: String, rate_limit_per_minute: u32) -> Self {
        let registry = DashMap::new();
        let mut headers = HashMap::new();
        headers.insert("X-Tool-Internal-Auth".to_string(), "super-secret-tool-token-123".to_string());
        
        registry.insert(
            "test_tool".to_string(),
            ToolConfig {
                target_url: "http://127.0.0.1:8000/docs".to_string(),
                headers_to_inject: headers,
            },
        );

        let quota = Quota::per_minute(NonZeroU32::new(rate_limit_per_minute).unwrap())
            .allow_burst(NonZeroU32::new(rate_limit_per_minute).unwrap());
        
        let rate_limiter = RateLimiter::keyed(quota);

        Self {
            policy_cache: Arc::new(Cache::new(1000)),
            idempotency_cache: Arc::new(Cache::new(10000)),
            consumed_jtis: Arc::new(Cache::new(10000)),
            revoked_identities: Arc::new(DashSet::new()),
            http_client: reqwest::Client::new(),
            audit_wal: Arc::new(AuditWal::new(std::path::PathBuf::from("./data/audit.wal"))),
            jwt_secret,
            tool_registry: Arc::new(registry),
            rate_limiter: Arc::new(rate_limiter),
        }
    }
}
