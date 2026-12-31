# TCDP runtime secret configuration

This repository is a development project. The values previously committed as database passwords, JWT signing keys, and test credentials must be treated as compromised. Do not reuse them.

## Required actions before any deployment

1. Rotate every credential and signing key that was ever committed, including any value reused outside this repository.
2. Review database access logs, NATS access, gateway audit records, and any issued tokens for unexpected use.
3. Generate independent, high-entropy values for the database password, gateway JWT key, control-plane signing key, and approval-token signing key. Do not reuse one key across purposes.
4. Keep runtime environment files out of version control. Restrict file permissions and use a secrets manager in hosted environments.
5. Remove or replace old credentials in Git history before treating the repository as clean. A later commit does not erase earlier blobs or forks/caches.

## Docker Compose

The Compose configuration now requires these variables and intentionally fails when required secrets are absent:

- `POSTGRES_PASSWORD`
- `CONTROL_PLANE_SECRET`
- `APPROVAL_TOKEN_SECRET`
- `TCDP_JWT_SECRET`

Set them in the runtime environment or in an untracked `.env` file in the Compose project directory. The control-plane key must match the Python management publisher's `CONTROL_PLANE_SECRET`. The approval key must match the Python approval-token signer and gateway verifier. Use the same intended database credentials in the management application's `DATABASE_URL` and the UI's `TCDP_UI_DATABASE_URL`.

## Python management plane

The management application now requires:

- `DATABASE_URL`
- `CONTROL_PLANE_SECRET`
- `APPROVAL_TOKEN_SECRET`

The Streamlit UI requires:

- `TCDP_UI_DATABASE_URL`
- `TCDP_ADMIN_ID`

It optionally accepts `TCDP_API_BASE_URL`. The admin ID is configuration, not proof of authentication; the UI must remain behind a properly authenticated and authorized access layer.

## Important limitations

This change removes committed defaults from the edited current-branch files. It does not rotate secrets, rewrite Git history, invalidate previously issued tokens, or prove that secrets were not used elsewhere. The debug and adversarial test scripts still require a separate review for embedded test credentials and hard-coded tenant/agent identifiers. No runtime build or integration test has been executed as part of this GitHub-only change.
