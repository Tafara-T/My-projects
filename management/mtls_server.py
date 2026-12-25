import ssl
import uvicorn
from app.main import app

if __name__ == "__main__":
    print("🔒 Starting mTLS-enforced Uvicorn server on port 8443...")
    uvicorn.run(
        app, 
        host="0.0.0.0", 
        port=8443,
        # Server's own identity
        ssl_keyfile="../certs/server.key",
        ssl_certfile="../certs/server.crt",
        # CA to verify the client (Rust Gateway)
        ssl_ca_certs="../certs/ca.crt",
        # ENFORCE: Reject any connection that does not provide a valid client cert
        ssl_cert_reqs=ssl.CERT_REQUIRED
    )
