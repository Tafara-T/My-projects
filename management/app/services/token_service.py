import uuid
import jwt
import datetime
from app.config import settings

def generate_approval_token(
    tenant_id: str,
    agent_id: str,
    idempotency_key: str,
    action: str,
    payload_hash: str,
    expires_in_minutes: int = 5
) -> str:
    """
    Generates a short-lived, asymmetrically signed approval token.
    """
    now = datetime.datetime.now(datetime.timezone.utc)
    exp = now + datetime.timedelta(minutes=expires_in_minutes)
    jti = str(uuid.uuid4())

    claims = {
        "jti": jti,
        "tenant_id": tenant_id,
        "agent_id": agent_id,
        "idempotency_key": idempotency_key,
        "action": action,
        "payload_hash": payload_hash,
        "iat": int(now.timestamp()),
        "exp": int(exp.timestamp()),
        "iss": settings.APPROVAL_TOKEN_ISSUER,
    }

    # Sign with EdDSA (Ed25519)
    token = jwt.encode(
        claims,
        settings.APPROVAL_TOKEN_PRIVATE_KEY,
        algorithm=settings.APPROVAL_TOKEN_ALGORITHM
    )
    
    return token
