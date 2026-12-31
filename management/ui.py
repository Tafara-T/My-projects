import os
import streamlit as st
import requests
import pandas as pd
from sqlalchemy import create_engine, text
from datetime import datetime

# Supply connection details through the runtime environment, never source control.
DB_URL = os.environ["TCDP_UI_DATABASE_URL"]
API_BASE_URL = os.getenv("TCDP_API_BASE_URL", "http://127.0.0.1:8000")
ADMIN_ID = os.environ["TCDP_ADMIN_ID"]

@st.cache_resource
def get_db_engine():
    return create_engine(DB_URL)

engine = get_db_engine()

st.set_page_config(page_title="TCDP Management Plane", page_icon="🛡️", layout="wide")
st.title("TCDP Human-in-the-Loop Approval Dashboard")
st.markdown("Review and authorize AI agent execution requests.")

def get_pending_requests():
    with engine.connect() as conn:
        query = text("""
            SELECT id, tenant_id, agent_id, requested_action, payload_hash, created_at
            FROM approval_requests
            WHERE status = 'pending'
            ORDER BY created_at DESC
        """)
        return [dict(row._mapping) for row in conn.execute(query)]

def get_recent_history():
    with engine.connect() as conn:
        query = text("""
            SELECT id, requested_action, status, approved_at, approved_by
            FROM approval_requests
            WHERE status != 'pending'
            ORDER BY approved_at DESC
            LIMIT 10
        """)
        return [dict(row._mapping) for row in conn.execute(query)]

def process_decision(request_id: str, decision: str):
    url = f"{API_BASE_URL}/approvals/{request_id}/decide"
    payload = {
        "decision": decision,
        "reason": "Admin decision via TCDP Dashboard",
        "approved_by": ADMIN_ID,
    }
    try:
        response = requests.post(url, json=payload, timeout=5)
        response.raise_for_status()
        return True, response.json()
    except requests.exceptions.RequestException as exc:
        return False, str(exc)

col1, col2 = st.columns([2, 1])
with col1:
    st.subheader("Pending Approvals")
    pending = get_pending_requests()
    if not pending:
        st.info("No pending approval requests.")
    else:
        for req in pending:
            with st.expander(f"Action: {req['requested_action']} (ID: {str(req['id'])[:8]}...)"):
                st.write(f"Tenant: {req['tenant_id']}")
                st.write(f"Agent: {req['agent_id']}")
                st.write(f"Payload Hash: {req['payload_hash']}")
                st.write(f"Requested: {req['created_at'] or 'Unknown'}")
                col_a, col_b = st.columns(2)
                with col_a:
                    if st.button("Approve", key=f"app_{req['id']}"):
                        success, msg = process_decision(str(req["id"]), "approve")
                        if success:
                            st.success("Approval recorded.")
                            st.rerun()
                        else:
                            st.error(f"Failed: {msg}")
                with col_b:
                    if st.button("Reject", key=f"rej_{req['id']}"):
                        success, msg = process_decision(str(req["id"]), "reject")
                        if success:
                            st.warning("Request rejected.")
                            st.rerun()
                        else:
                            st.error(f"Failed: {msg}")

with col2:
    st.subheader("Recent History")
    history = get_recent_history()
    if not history:
        st.info("No recent decisions.")
    else:
        df = pd.DataFrame(history)
        df["approved_at"] = df["approved_at"].apply(lambda value: value.strftime("%H:%M:%S") if value else "N/A")
        df["status"] = df["status"].apply(lambda value: "Approved" if "approve" in value.lower() else "Rejected")
        st.dataframe(
            df[["requested_action", "status", "approved_at", "approved_by"]],
            use_container_width=True,
            hide_index=True,
        )

st.markdown("---")
st.caption("TCDP Management Plane | Last refreshed: " + datetime.utcnow().strftime("%Y-%m-%d %H:%M:%S UTC"))
if st.button("Refresh Dashboard"):
    st.rerun()
