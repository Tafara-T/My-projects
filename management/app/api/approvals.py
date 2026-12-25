from fastapi import APIRouter, Depends, HTTPException, status
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy import select, update, func
import uuid
import structlog

from app.db.session import get_db
from app.models.approval import ApprovalRequest
from app.schemas.approval import ApprovalDecisionRequest, ApprovalResponse
from app.services.token_service import generate_approval_token
from app.services.nats_service import nats_publisher

logger = structlog.get_logger()
router = APIRouter(prefix="/approvals", tags=["approvals"])

@router.post("/{request_id}/decide", response_model=ApprovalResponse)
async def decide_approval(
    request_id: uuid.UUID,
    decision_req: ApprovalDecisionRequest,
    db: AsyncSession = Depends(get_db)
):
    logger.info("Processing approval decision", request_id=str(request_id), decision=decision_req.decision)

    # 1. Fetch the pending approval request
    stmt = select(ApprovalRequest).where(ApprovalRequest.id == request_id)
    result = await db.execute(stmt)
    approval = result.scalar_one_or_none()

    if not approval:
        raise HTTPException(
            status_code=status.HTTP_404_NOT_FOUND,
            detail="Approval request not found"
        )

    if approval.status != "pending":
        raise HTTPException(
            status_code=status.HTTP_400_BAD_REQUEST,
            detail=f"Request is already {approval.status}"
        )

    # 2. Process the decision
    approval_token = None
    new_status = decision_req.decision # 'approve' or 'reject'
    message = "Request rejected"

    if decision_req.decision == "approve":
        # Generate the asymmetrically signed token
        approval_token = generate_approval_token(
            tenant_id=str(approval.tenant_id),
            agent_id=str(approval.agent_id),
            idempotency_key=str(request_id),
            action=approval.requested_action,
            payload_hash=approval.payload_hash,
            expires_in_minutes=5
        )
        message = "Request approved. Use the provided token to retry the agent execution."
        logger.info("Approval token generated", request_id=str(request_id))
        
        # Trigger NATS policy update (simplified for v0.1)
        # In a full system, you'd fetch the actual policy and publish it
        await nats_publisher.publish_policy_update(
            tenant_id=str(approval.tenant_id),
            identity_id=str(approval.agent_id),
            resource_type="approval_granted",
            # F5 FIX: Align resource_name with Gateway's cache lookup key format
                resource_name=f"{tenant_id}:{agent_id}:{tool_name}",
            policy_data={
                "allowed_actions": [approval.requested_action],
                "requires_human_approval": False,
                "requires_durable_audit": True,
                "valid_until": "2026-12-31T23:59:59Z"
            },
            version=1
        )
    else:
        # Trigger NATS revocation if rejected
        await nats_publisher.publish_revocation(
            tenant_id=str(approval.tenant_id),
            identity_id=str(approval.agent_id),
            version=1
        )

    # F4 FIX: Extract secure header identity before the update
    approver_id = request.headers.get("X-Approver-Id", "unknown")

    # 3. Update the database record
    update_stmt = (
        update(ApprovalRequest)
        .where(ApprovalRequest.id == request_id)
        .values(
            status=new_status,
            approved_by=approver_id,
            approved_at=func.now()
        )
    )
    await db.execute(update_stmt)
    await db.commit()

    logger.info("Approval decision recorded and NATS notified", request_id=str(request_id), status=new_status)

    return ApprovalResponse(
        approval_request_id=request_id,
        status=new_status,
        approval_token=approval_token,
        message=message
    )