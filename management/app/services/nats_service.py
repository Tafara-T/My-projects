import nats
import jwt
import datetime
import uuid
import structlog
from typing import Dict, Any, Optional
from app.config import settings

logger = structlog.get_logger()

class NatsPublisher:
    def __init__(self):
        self.nc: Optional[nats.NATS] = None
        self._is_connected = False

    async def connect(self) -> None:
        try:
            self.nc = await nats.connect(
                settings.NATS_URL,
                name="tafara-management-plane",
                max_reconnect_attempts=-1,
                reconnect_time_wait=2,
            )
            self._is_connected = True
            logger.info("Successfully connected to NATS", url=settings.NATS_URL)
        except Exception as e:
            logger.error("Failed to connect to NATS", error=str(e))
            raise

    async def disconnect(self) -> None:
        if self.nc and self._is_connected:
            await self.nc.drain()
            self._is_connected = False
            logger.info("Disconnected from NATS")

    def _sign_payload(self, payload: Dict[str, Any]) -> str:
        now = datetime.datetime.now(datetime.timezone.utc)
        jti = str(uuid.uuid4())
        exp = now + datetime.timedelta(minutes=5)  # 5-minute expiration
        
        claims = {
            "jti": jti,
            "iat": int(now.timestamp()),
            "exp": int(exp.timestamp()),  # Added expiration claim
            "iss": settings.CONTROL_PLANE_ISSUER,
            "data": payload
        }
        
        return jwt.encode(
            claims,
            settings.CONTROL_PLANE_SECRET,
            algorithm=settings.CONTROL_PLANE_ALGORITHM
        )

    async def publish_policy_update(self, tenant_id: str, identity_id: str, resource_type: str, resource_name: str, policy_data: Dict[str, Any], version: int) -> None:
        if not self.nc or not self._is_connected:
            return
        subject = f"{settings.NATS_SUBJECT_POLICY_UPDATE}.{tenant_id}"
        payload = {
            "version": version, 
            "msg_type": "UPDATE", 
            "tenant_id": tenant_id, 
            "identity_id": identity_id, 
            "resource_type": resource_type, 
            "resource_name": resource_name, 
            "policy": policy_data
        }
        await self.nc.publish(subject, self._sign_payload(payload).encode('utf-8'))
        logger.info("Published policy update", subject=subject, version=version)

    async def publish_revocation(self, tenant_id: str, identity_id: str, version: int) -> None:
        if not self.nc or not self._is_connected:
            return
        subject = f"{settings.NATS_SUBJECT_POLICY_REVOKE}.{tenant_id}"
        payload = {
            "version": version, 
            "msg_type": "REVOKE_IDENTITY", 
            "tenant_id": tenant_id, 
            "identity_id": identity_id
        }
        await self.nc.publish(subject, self._sign_payload(payload).encode('utf-8'))
        logger.info("Published identity revocation", subject=subject, version=version)

nats_publisher = NatsPublisher()