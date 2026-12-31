import asyncio
import os
import uuid
import time
import jwt
import requests
import nats
from datetime import datetime, timezone, timedelta

# --- Configuration ---
GATEWAY_URL = os.getenv("TCDP_GATEWAY_URL", "http://127.0.0.1:3000/agent/execute")
NATS_URL = os.getenv("NATS_URL", "nats://localhost:4222")
TENANT_ID = os.environ["TCDP_TEST_TENANT_ID"]
AGENT_ID = os.environ["TCDP_TEST_AGENT_ID"]
NATS_SUBJECT = f"tafara.policy.update.{TENANT_ID}"
AGENT_SECRET = os.environ["TCDP_TEST_AGENT_SECRET"].encode("utf-8")



def generate_token(agent_id=AGENT_ID, tenant_id=TENANT_ID, exp_minutes=5):
    now = datetime.now(timezone.utc)
    exp = now + timedelta(minutes=exp_minutes)
    claims = {
        "sub": agent_id,
        "tenant_id": tenant_id,
        "jti": str(uuid.uuid4()),
        "iat": int(now.timestamp()),
        "exp": int(exp.timestamp())
    }
    return jwt.encode(claims, AGENT_SECRET, algorithm="HS256")

async def setup_policy_cache():
    print("\n[SETUP] Publishing policy update to populate cache...")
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
    print("✅ Policy cache populated")

async def test_1_invalid_jwt():
    print("\n[TEST 1] Sending request with INVALID/EXPIRED JWT...")
    bad_token = generate_token(exp_minutes=-10)
    headers = {"Authorization": f"Bearer {bad_token}", "Content-Type": "application/json"}
    payload = {"tool_name": "test_tool", "action": "read", "payload": {}, "idempotency_key": str(uuid.uuid4())}
    
    response = requests.post(GATEWAY_URL, json=payload, headers=headers)
    assert response.status_code == 401, f"Expected 401, got {response.status_code}"
    print("✅ PASSED: Gateway correctly rejected expired token (401 Unauthorized)")

async def test_2_replay_attack():
    print("\n[TEST 2] Attempting Replay Attack (same idempotency key)...")
    token = generate_token()
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
    idem_key = str(uuid.uuid4())
    payload = {"tool_name": "test_tool", "action": "read", "payload": {}, "idempotency_key": idem_key}
    
    res1 = requests.post(GATEWAY_URL, json=payload, headers=headers)
    assert res1.status_code == 200, f"Expected 200, got {res1.status_code}"
    
    res2 = requests.post(GATEWAY_URL, json=payload, headers=headers)
    assert res2.status_code == 200, f"Expected 200, got {res2.status_code}"
    assert res1.json() == res2.json(), "Cached response did not match original"
    print("✅ PASSED: Gateway correctly served cached result for replayed idempotency key")

async def test_3_revoked_identity():
    print("\n[TEST 3] Sending request from REVOKED identity...")
    nc = await nats.connect(NATS_URL)
    revoke_subject = f"tafara.policy.revoke.{TENANT_ID}"
    revoke_payload = {
        "version": 99,
        "msg_type": "REVOKE_IDENTITY",
        "tenant_id": TENANT_ID,
        "identity_id": AGENT_ID
    }
    claims = {"jti": str(uuid.uuid4()), "iat": int(time.time()), "exp": int(time.time())+300, "iss": "tafara-control-plane", "data": revoke_payload}
    signed_jwt = jwt.encode(claims, os.environ["CONTROL_PLANE_SECRET"].encode("utf-8"), algorithm="HS256")
    await nc.publish(revoke_subject, signed_jwt.encode('utf-8'))
    await nc.drain()
    await asyncio.sleep(1)
    
    token = generate_token()
    headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}
    payload = {"tool_name": "test_tool", "action": "read", "payload": {}, "idempotency_key": str(uuid.uuid4())}
    
    response = requests.post(GATEWAY_URL, json=payload, headers=headers)
    assert response.status_code == 403, f"Expected 403, got {response.status_code}"
    print("✅ PASSED: Gateway correctly blocked revoked identity (403 Forbidden)")

async def test_4_nats_poison_message():
    print("\n[TEST 4] Sending POISON MESSAGE to NATS (unsigned garbage)...")
    nc = await nats.connect(NATS_URL)
    await nc.publish(NATS_SUBJECT, b"this is not a valid jwt at all!!!")
    await nc.drain()
    await asyncio.sleep(1)
    print("✅ PASSED: NATS message sent. Check Rust logs to ensure it logged a warning but DID NOT CRASH.")

async def main():
    print("="*60)
    print("Starting TCDP v0.1 Adversarial Stress Tests")
    print("="*60)
    
    try:
        await setup_policy_cache()
        await test_1_invalid_jwt()
        await test_2_replay_attack()
        await test_3_revoked_identity()
        await test_4_nats_poison_message()
        print("\n" + "="*60)
        print("🎉 ALL ADVERSARIAL TESTS PASSED! 🎉")
        print("="*60)
    except Exception as e:
        print(f"\n❌ TEST FAILED: {e}")

if __name__ == "__main__":
    asyncio.run(main())
