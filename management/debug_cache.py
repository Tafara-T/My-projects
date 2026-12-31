import asyncio
import os
import requests
import jwt
import uuid
import time
import nats
from datetime import datetime, timezone, timedelta

GATEWAY_URL = os.getenv("TCDP_GATEWAY_URL", "http://127.0.0.1:3000/agent/execute")
NATS_URL = os.getenv("NATS_URL", "nats://localhost:4222")
TENANT_ID = os.environ["TCDP_TEST_TENANT_ID"]
AGENT_ID = os.environ["TCDP_TEST_AGENT_ID"]
NATS_SUBJECT = f"tafara.policy.update.{TENANT_ID}"
AGENT_SECRET = os.environ["TCDP_TEST_AGENT_SECRET"].encode("utf-8")



async def setup_policy_cache():
    print("[SETUP] Publishing policy update to populate cache...")
    nc = await nats.connect(NATS_URL)
    policy_payload = {
        "version": 1,
        "msg_type": "UPDATE",
        "tenant_id": TENANT_ID,
        "identity_id": AGENT_ID,
        "resource_type": "tool",
        "resource_name": "test_tool",
        "policy": {
            "allowed_actions": ["read", "write"],
            "requires_human_approval": False,
            "requires_durable_audit": True,
            "valid_until": "2026-12-31T23:59:59Z"
        }
    }
    claims = {"jti": str(uuid.uuid4()), "iat": int(time.time()), "exp": int(time.time())+300, "iss": "tafara-control-plane", "data": policy_payload}
    signed_jwt = jwt.encode(claims, os.environ["CONTROL_PLANE_SECRET"].encode("utf-8"), algorithm="HS256")
    await nc.publish(NATS_SUBJECT, signed_jwt.encode('utf-8'))
    await nc.drain()
    await asyncio.sleep(1)
    print("✅ Policy cache populated\n")

def main():
    asyncio.run(setup_policy_cache())
    
    now = datetime.now(timezone.utc)
    exp = now + timedelta(minutes=5)
    claims = {
        "sub": AGENT_ID,
        "tenant_id": TENANT_ID,
        "jti": str(uuid.uuid4()),
        "iat": int(now.timestamp()),
        "exp": int(exp.timestamp())
    }
    token = jwt.encode(claims, AGENT_SECRET, algorithm="HS256")

    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
    payload = {
        "tool_name": "test_tool", 
        "action": "read", 
        "payload": {"message": "Hello from TCDP agent!"}, 
        "idempotency_key": str(uuid.uuid4())
    }

    print("[TEST] Sending request to gateway...")
    response = requests.post(GATEWAY_URL, json=payload, headers=headers)
    print(f"Status: {response.status_code}")
    print(f"Response:\n{response.text}")

if __name__ == "__main__":
    main()
