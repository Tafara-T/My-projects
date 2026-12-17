from pydantic import BaseModel, Field
from typing import Optional
import uuid

class ApprovalDecisionRequest(BaseModel):
    decision: str = Field(..., pattern="^(approve|reject)$")
    reason: Optional[str] = Field(None, max_length=500)
    approved_by: uuid.UUID 

class ApprovalResponse(BaseModel):
    approval_request_id: uuid.UUID
    status: str
    approval_token: Optional[str] = None
    message: str
