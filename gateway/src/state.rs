use std::env;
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
    pub consumed_jtis: Arc<DashSet<String>>,
    pub revoked_identities: Arc<DashSet<String>>,
    pub http_client: reqwest::Client,
    pub audit_wal: Arc<AuditWal>,
    pub jwt_secret: String,
    pub approval_secret: String, // F3 FIX
    pub tool_registry: Arc<DashMap<String, ToolConfig>>,
    pub rate_limiter: Arc<TenantRateLimiter>,
}

impl GatewayState {
    pub fn new(jwt_secret: String, approval_secret: String, rate_limit_per_minute: u32) -> Self {
        let registry = DashMap::new();
        // F2 FIX: Load tool configuration strictly from environment variables. 
        // If not set, the registry remains empty (fail closed).
        if let (Ok(url), Ok(auth_val)) = (env::var("TOOL_TARGET_URL"), env::var("TOOL_AUTH_HEADER_VALUE")) {
            let mut headers = HashMap::new();
            headers.insert("X-Tool-Internal-Auth".to_string(), auth_val);
            registry.insert(
                env::var("TOOL_NAME").unwrap_or_else(|_| "default_tool".to_string()),
                ToolConfig { target_url: url, headers_to_inject: headers },
            );
        }

        let quota = Quota::per_minute(NonZeroU32::new(rate_limit_per_minute).unwrap())
            .allow_burst(NonZeroU32::new(rate_limit_per_minute).unwrap());
        
        let rate_limiter = RateLimiter::keyed(quota);

        Self {
            policy_cache: Arc::new(Cache::new(1000)),
            idempotency_cache: Arc::new(Cache::new(10000)),
            consumed_jtis: Arc::new(DashSet::new()),
            revoked_identities: Arc::new(DashSet::new()),
            http_client: reqwest::Client::new(),
            audit_wal: Arc::new(AuditWal::new(std::path::PathBuf::from("./data/audit.wal"))),
            jwt_secret,
            approval_secret, // F3 FIX
            tool_registry: Arc::new(registry),
            rate_limiter: Arc::new(rate_limiter),
        }
    }
}
