from contextlib import asynccontextmanager
from fastapi import FastAPI
import structlog
from app.api import approvals
from app.services import nats_service

# Configure structured logging
structlog.configure(
    processors=[
        structlog.processors.add_log_level,
        structlog.processors.TimeStamper(fmt="iso"),
        structlog.processors.JSONRenderer()
    ]
)
logger = structlog.get_logger()

@asynccontextmanager
async def lifespan(app: FastAPI):
    # Startup
    logger.info("TCDP Management Plane starting up...")
    try:
        await nats_service.nats_publisher.connect()
    except Exception as e:
        logger.error("Critical failure connecting to NATS", error=str(e))
        # Depending on strictness, you might want to exit here, 
        # but for v0.1 we log and continue (NATS is for cache sync, not core API)
    
    yield
    
    # Shutdown
    logger.info("TCDP Management Plane shutting down...")
    await nats_service.nats_publisher.disconnect()

app = FastAPI(
    title="TCDP Management Plane",
    version="0.1.0",
    description="Administration, policy management, and approval workflows for TCDP v0.1",
    lifespan=lifespan
)

# Include routers
app.include_router(approvals.router)

@app.get("/health")
async def health_check():
    is_nats_connected = nats_service.nats_publisher._is_connected
    return {
        "status": "healthy", 
        "service": "tafara-management",
        "nats_connected": is_nats_connected
    }
