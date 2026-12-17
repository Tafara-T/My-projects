import asyncio
import uuid
from datetime import datetime, timezone, timedelta
from sqlalchemy.ext.asyncio import create_async_engine
from app.config import settings
from app.models.approval import Base, ApprovalRequest

async def seed_db():
    engine = create_async_engine(settings.DATABASE_URL)
    
    async with engine.begin() as conn:
        # 1. Create tables
        await conn.run_sync(Base.metadata.create_all)
        print("✅ Database tables created.")
        
        # 2. Generate mock IDs
        request_id = uuid.uuid4()
        tenant_id = uuid.uuid4()
        agent_id = uuid.uuid4()
        
        # 3. Insert a mock pending approval request
        stmt = ApprovalRequest.__table__.insert().values(
            id=request_id,
            tenant_id=tenant_id,
            agent_id=agent_id,
            requested_action="execute_script",
            payload_hash="a" * 64, # dummy hash
            status="pending",
            expires_at=datetime.now(timezone.utc) + timedelta(hours=1)
        )
        await conn.execute(stmt)
        print("✅ Mock approval request inserted.")
        print("\n--- COPY THESE IDs FOR TESTING ---")
        print(f"REQUEST_ID : {request_id}")
        print(f"AGENT_ID   : {agent_id}")
        print(f"TENANT_ID  : {tenant_id}")
        print("----------------------------------\n")

if __name__ == "__main__":
    asyncio.run(seed_db())
