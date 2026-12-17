import asyncio
import sys
import os

# Add the management directory to the path so we can import app modules
sys.path.insert(0, os.path.abspath(os.path.dirname(__file__)))

from app.services.nats_service import nats_publisher

async def main():
    print("Connecting to NATS...")
    await nats_publisher.connect()
    
    print("Publishing test policy update...")
    await nats_publisher.publish_policy_update(
        tenant_id="123e4567-e89b-12d3-a456-426614174000",
        identity_id="987fcdeb-51a2-43d1-b678-901234567890",
        resource_type="tool",
        resource_name="send_email",
        policy_data={
            "allowed_actions": ["execute"],
            "requires_human_approval": True,
            "requires_durable_audit": True,
            "valid_until": "2026-12-31T23:59:59Z"
        },
        version=1
    )
    
    print("Publishing test revocation...")
    await nats_publisher.publish_revocation(
        tenant_id="123e4567-e89b-12d3-a456-426614174000",
        identity_id="987fcdeb-51a2-43d1-b678-901234567890",
        version=2
    )
    
    print("Waiting 2 seconds for messages to flush...")
    await asyncio.sleep(2)
    
    print("Disconnecting...")
    await nats_publisher.disconnect()
    print("Done!")

if __name__ == "__main__":
    asyncio.run(main())
