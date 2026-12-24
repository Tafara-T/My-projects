import streamlit as st
import requests
import pandas as pd
from sqlalchemy import create_engine, text
from datetime import datetime

# --- Configuration ---
DB_URL = "postgresql://tafara:tafara_dev_password@localhost:5432/tafara_v01"
API_BASE_URL = "http://127.0.0.1:8000"
ADMIN_ID = "00000000-0000-0000-0000-000000000000" # Mock admin ID for v0.1

# --- Database Connection (Sync for Streamlit) ---
@st.cache_resource
def get_db_engine():
    return create_engine(DB_URL)

engine = get_db_engine()

# --- Page Config ---
st.set_page_config(page_title="TCDP Management Plane", page_icon="🛡️", layout="wide")
st.title("🛡️ TCDP Human-in-the-Loop Approval Dashboard")
st.markdown("Review and authorize AI agent execution requests.")

# --- Helper Functions ---
def get_pending_requests():
    with engine.connect() as conn:
        query = text("""
            SELECT id, tenant_id, agent_id, requested_action, payload_hash, created_at 
            FROM approval_requests 
            WHERE status = 'pending' 
            ORDER BY created_at DESC
        """)
        result = conn.execute(query)
        return [dict(row._mapping) for row in result]

def get_recent_history():
    with engine.connect() as conn:
        query = text("""
            SELECT id, requested_action, status, approved_at, approved_by 
            FROM approval_requests 
            WHERE status != 'pending' 
            ORDER BY approved_at DESC 
            LIMIT 10
        """)
        result = conn.execute(query)
        return [dict(row._mapping) for row in result]

def process_decision(request_id: str, decision: str):
    # The FastAPI endpoint expects 'decision' and 'reason' (we'll pass a default reason)
    url = f"{API_BASE_URL}/approvals/{request_id}/decide"
    payload = {
        "decision": decision,
        "reason": f"Admin decision via TCDP Dashboard",
        "approved_by": ADMIN_ID
    }
    try:
        response = requests.post(url, json=payload, timeout=5)
        response.raise_for_status()
        return True, response.json()
    except requests.exceptions.RequestException as e:
        return False, str(e)

# --- Main Dashboard Layout ---
col1, col2 = st.columns([2, 1])

with col1:
    st.subheader("⏳ Pending Approvals")
    pending = get_pending_requests()
    
    if not pending:
        st.info("No pending approval requests. The queue is clear!")
    else:
        for req in pending:
            with st.expander(f"**Action:** `{req['requested_action']}` (ID: `{str(req['id'])[:8]}...`)"):
                st.write(f"**Tenant:** `{req['tenant_id']}`")
                st.write(f"**Agent:** `{req['agent_id']}`")
                st.write(f"**Payload Hash:** `{req['payload_hash']}`")
                st.write(f"**Requested:** {req['created_at'].strftime('%Y-%m-%d %H:%M:%S UTC') if req['created_at'] else 'Unknown'}")
                
                col_a, col_b = st.columns(2)
                with col_a:
                    if st.button("✅ Approve", key=f"app_{req['id']}"):
                        success, msg = process_decision(str(req['id']), "approve")
                        if success:
                            st.success("Approved! Policy updated via NATS.")
                            st.rerun()
                        else:
                            st.error(f"Failed: {msg}")
                with col_b:
                    if st.button("❌ Reject", key=f"rej_{req['id']}"):
                        success, msg = process_decision(str(req['id']), "reject")
                        if success:
                            st.warning("Rejected.")
                            st.rerun()
                        else:
                            st.error(f"Failed: {msg}")

with col2:
    st.subheader("📜 Recent History")
    history = get_recent_history()
    
    if not history:
        st.info("No recent decisions.")
    else:
        df = pd.DataFrame(history)
        # Format the dataframe for display
        df['approved_at'] = df['approved_at'].apply(lambda x: x.strftime('%H:%M:%S') if x else 'N/A')
        df['status'] = df['status'].apply(lambda x: "✅ Approved" if "approve" in x.lower() else "❌ Rejected")
        
        st.dataframe(
            df[['requested_action', 'status', 'approved_at', 'approved_by']],
            use_container_width=True,
            hide_index=True
        )

# --- Footer ---
st.markdown("---")
st.caption("TCDP v0.1 Management Plane | Last refreshed: " + datetime.utcnow().strftime("%Y-%m-%d %H:%M:%S UTC"))
if st.button("🔄 Refresh Dashboard"):
    st.rerun()
