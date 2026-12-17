use axum::{
    extract::{FromRequest, Request},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    Json,
};
use jsonwebtoken::{decode, DecodingKey, Validation, Algorithm};
use serde_json::Value;
use uuid::Uuid;

use crate::models::AgentClaims;
use crate::state::GatewayState;

pub struct VerifiedIdentity {
    pub tenant_id: Uuid,
    pub agent_id: Uuid,
    pub token_jti: Uuid,
}

#[derive(Debug)]
pub enum AuthError {
    MissingToken,
    InvalidToken(String),
    ConfusedDeputy, // Body contained identity fields
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            AuthError::MissingToken => (StatusCode::UNAUTHORIZED, "Missing authorization token"),
            AuthError::InvalidToken(e) => (StatusCode::UNAUTHORIZED, format!("Invalid token: {}", e)),
            AuthError::ConfusedDeputy => (StatusCode::BAD_REQUEST, "Identity fields must not be present in request body"),
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

#[axum::async_trait]
impl<S> FromRequest<S> for VerifiedIdentity
where
    S: Send + Sync, // We will access GatewayState via axum's State extractor in the handler, 
                    // but for FromRequest we need the state. In Axum 0.7, we use Request extensions.
{
    type Rejection = AuthError;

    async fn from_request(req: Request, _state: &S) -> Result<Self, Self::Rejection> {
        // 1. Extract and verify JWT
        let auth_header = req.headers()
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .ok_or(AuthError::MissingToken)?;

        let token = auth_header.strip_prefix("Bearer ").ok_or(AuthError::MissingToken)?;

        // Retrieve decoding key from extensions (set by a lightweight middleware)
        let decoding_key = req.extensions()
            .get::<DecodingKey>()
            .ok_or(AuthError::InvalidToken("Server misconfiguration".into()))?;

        let mut validation = Validation::new(Algorithm::ES256); // Pin algorithm
        validation.validate_exp = true;
        validation.required_spec_claims.insert("exp".to_string());

        let token_data = decode::<AgentClaims>(token, decoding_key, &validation)
            .map_err(|e| AuthError::InvalidToken(e.to_string()))?;

        let claims = token_data.claims;

        // 2. Confused Deputy Check: Ensure the body doesn't contain identity fields
        // We peek at the body by checking if it was already parsed and injected into extensions
        if let Some(body_value) = req.extensions().get::<Value>() {
            if body_value.get("tenant_id").is_some() || body_value.get("agent_id").is_some() {
                return Err(AuthError::ConfusedDeputy);
            }
        }

        // 3. Parse and return verified identity
        let tenant_id = Uuid::parse_str(&claims.tenant_id)
            .map_err(|_| AuthError::InvalidToken("Invalid tenant_id format".into()))?;
        let agent_id = Uuid::parse_str(&claims.sub)
            .map_err(|_| AuthError::InvalidToken("Invalid agent_id format".into()))?;
        let token_jti = Uuid::parse_str(&claims.jti)
            .map_err(|_| AuthError::InvalidToken("Invalid jti format".into()))?;

        Ok(VerifiedIdentity { tenant_id, agent_id, token_jti })
    }
}