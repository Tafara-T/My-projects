# TCDP v0.1 stress test and mitigation strategy

The architecture's core principles are sound: fail-closed behaviour, a separate PDP and PEP, tenant isolation, and an untrusted-cognition assumption. But the implementation-level designs contain several flaws that would break those principles, and the closing claim that the architecture is "verified" is premature. A STRIDE table is a threat enumeration, not a proof. The problems fall into four areas: bypass, revocation, the data layer, and approvals.

## 1. Critical findings (fix before writing code)

**C1. The gateway is advisory, not enforcing.**

- `/agent/execute` returns `PASS … proceed to execute tool` to the agent. A compromised agent can skip the gateway and call the tool directly. That breaks the premise that the security boundary holds even if the agent's cognition is subverted.
- *Mitigation:* make the gateway a **credential-brokering proxy**. The agent never holds tool credentials. The gateway holds them, executes the call, and returns the result. If a proxy isn't feasible for some tools, the tool must accept only gateway-signed, short-lived, single-use execution grants (mTLS plus network policy denying agent-to-tool paths).
- *Test:* from the agent's network namespace, call the tool directly. It must fail at the network layer.

**C2. Body identity is not bound to token identity.**

- The request carries `tenant_id` and `agent_id` in the body, and the pipeline sketch doesn't say they must match the JWT claims. Agent A's valid token with agent B's ID in the body is a confused-deputy attack.
- *Mitigation:* derive tenant and agent only from verified token claims. Reject any body field that disagrees, or drop the fields entirely.

**C3. Revocation can silently stop working.**

- `serde_json::from_slice(...).unwrap()` in the NATS handler means one malformed message panics the subscriber task. Invalidation then stops, and the gateway keeps serving stale grants without anyone noticing.
- Revocation is per cache key (`tenant:agent:tool`). Revoking an agent needs a wildcard sweep, and `CachedPolicy` doesn't carry identity status.
- Messages can arrive out of order. An old UPDATE processed after a REVOKE re-inserts the revoked policy.
- Anyone who can publish to `tafara.policy.>` can poison the cache.
- *Mitigation:*
  - Never panic on input. Handle parse errors, count them, and alert.
  - Run a supervised subscriber with a heartbeat. If the gateway hasn't seen a control-plane heartbeat within N seconds, it switches to degraded mode (reject sensitive tools).
  - Keep a separate **revoked-identity set**, checked before the policy lookup.
  - Give every message a monotonic version and tombstones, and ignore anything older than the current version.
  - Add NATS per-publisher ACLs (NKeys/mTLS), and have the backend sign messages and policy bundles with a key the gateway verifies.
  - Make agent tokens short-lived (minutes), so revocation latency is bounded by token lifetime, not cache TTL.

**C4. The TTL contradicts the "last known valid policy" promise.**

- The architecture says the gateway keeps enforcing last known valid policy when the backend is down. But moka evicts after 5 minutes, and a miss means 503. A backend outage longer than 5 minutes therefore denies every agent, which is a self-inflicted outage.
- *Mitigation:* separate *freshness* from *validity*. Allow-grants carry an explicit `valid_until` (signed, e.g. 1 to 24h by risk class) and are served stale up to that limit. Revocations and denials never expire. Add single-flight on cache misses to prevent thundering herds.

**C5. The audit design loses evidence under attack.**

- `try_send` drops events when the channel is full, and an attacker can flood the channel and then act. This contradicts "every incident reconstructable".
- *Mitigation:* write to a local durable log (WAL or append-only file) **before** returning PASS for sensitive actions. Allow best-effort logging only for low-risk REJECTs, and use per-tenant sampling counters so drops are themselves recorded as an event. If the durable write fails, fail closed on sensitive operations.

**C6. The hash chain has bugs and a fundamental limit.**

- The advisory lock key takes the first 16 characters of the UUID text, which includes a hyphen. The `bit(64)` cast will error.
- `NOW()` is the *transaction start* time. With concurrent transactions, the one that acquires the lock later can have an earlier `occurred_at`, so `ORDER BY occurred_at DESC` picks the wrong predecessor and the chain forks.
- The hash omits `occurred_at`, `target_resource`, `reason`, `id` and the policy version, so those fields can be altered undetected. Concatenation with no delimiters is also ambiguous.
- A DBA can recompute the whole chain, or truncate the tail.
- *Mitigation:* add a per-tenant `seq BIGINT` with `UNIQUE(tenant_id, seq)` (or a chain-head row locked `FOR UPDATE`). Hash a canonical, length-prefixed encoding of **all** fields. Periodically publish a signed checkpoint (head hash and seq) to external WORM storage or a transparency log, with the signing key held outside the database.

**C7. RLS as written will not hold.**

- RLS doesn't apply to table owners unless you use `FORCE ROW LEVEL SECURITY`, and superusers and `BYPASSRLS` roles skip it entirely.
- `ALTER TABLE … DISABLE ROW LEVEL SECURITY FOR UPDATE` is not valid SQL, and the append-only guarantee doesn't come from RLS anyway.
- `FOR INSERT WITH CHECK (true)` lets a compromised backend insert events into *any* tenant.
- `CREATE ROLE gateway_reader` doesn't bypass RLS. With no tenant GUC set, it sees zero rows. Granting `BYPASSRLS` would give the gateway cross-tenant read, which is a blast-radius problem.
- Session GUCs under PgBouncer transaction pooling leak across tenants unless you use `SET LOCAL` inside every transaction.
- `ON DELETE CASCADE` from tenants and identities deletes audit evidence, which contradicts append-only.
- No FK enforces that `policies.identity_id` belongs to the same tenant, so a cross-tenant reference is possible.
- *Mitigation:*
  - Use `FORCE RLS`.
  - Check `tenant_id = current_tenant_id()` on INSERT.
  - `REVOKE UPDATE, DELETE, TRUNCATE` on `security_events`, and add triggers that raise on those operations.
  - Use composite FKs `(tenant_id, id)`.
  - Replace cascades with `RESTRICT` and soft-delete.
  - Set the tenant only via `SET LOCAL` in a transaction wrapper.
  - Run a dedicated gateway role that sees only what it needs, or have it receive signed policy bundles instead of querying the DB.

**C8. Approval tokens: replay, trust root and review.**

- A stateless gateway can't prevent an approved token being used repeatedly until `exp`.
- HS256 means the gateway holds the secret that mints approvals, so compromising it also forges approvals. Algorithm confusion is a further risk.
- `payload_hash` only works if both sides use a canonical JSON form.
- There is no approver role model, no separation of duties, and nowhere to store the payload the human reviews. Only a hash is stored, so approvers can't see what they approve.
- *Mitigation:*
  - Use asymmetric signing (EdDSA/ES256), with the private key in a KMS/HSM and a pinned algorithm.
  - Bind tokens to `idempotency_key` and a `jti`, with a small consumed-token store. State here is unavoidable and acceptable.
  - Canonicalise payloads (RFC 8785 JCS) before hashing.
  - Store the payload encrypted with a retention limit, so approvers see the real content.
  - Show the approver gateway-derived facts, never agent-written text.
  - Enforce approver ≠ requester and require step-up MFA.

## 2. High-severity findings

| # | Finding | Mitigation |
| --- | --- | --- |
| H1 | **Idempotency replay bypasses revocation.** A cached PASS is returned without re-evaluating policy, so a revoked agent can retry an old key. | Key on `(tenant, agent, key)` plus payload hash. Re-check revocation before returning any cached outcome. Return the stored *execution result*, not a fresh PASS. |
| H2 | **Authorized-but-malicious is rated "Medium" and deferred.** Indirect prompt injection followed by exfiltration through a permitted tool such as `send_email` is the main real-world attack. | Add **parameter-level constraints** in v0.1 (recipient/domain allowlists, row limits, path scopes). Classify egress tools and require approval for them. Apply per-agent volume and rate budgets. |
| H3 | **Bearer JWT theft.** If the agent's key lives in the same process as the LLM runtime, code execution steals it. | Keep keys outside the model process. Use a token broker with workload identity (SPIFFE or similar). Use sender-constrained tokens (mTLS or DPoP). |
| H4 | **The control plane is the root of trust.** The same backend writes policies and signs approvals, so compromising it compromises everything. | Sign policy bundles with a KMS/HSM key and verify them in the gateway. Require dual-control for high-risk policy changes. |
| H5 | **Cache key mismatch.** The DB unique key includes `resource_type`, but the cache key doesn't, so entries can collide. `expires_at` exists in `CachedPolicy` but not in the `policies` table. | Align the key and schema. Normalise `tool_name` and `action` (case, Unicode, whitespace) before matching. |
| H6 | **Status code semantics.** 503 conventionally triggers retries, so agent retry storms can amplify an outage. Distinct 401/403/reason strings enable policy enumeration. | Use a non-retryable error body and a bounded `Retry-After`. Return uniform external reasons and keep detailed reasons in the audit log only. |
| H7 | **Unauthenticated DoS and parser abuse.** JWT verification is CPU-bound, and `serde_json::Value` allows deep nesting. | Apply cheap pre-auth limits (per-IP, body size, JSON depth, timeouts). Run per-tenant quotas across replicas. |
| H8 | **Plain SHA-256 of low-entropy payloads is guessable.** | Use per-tenant keyed HMAC for payload hashes. Plan for retention and erasure obligations (GDPR). |
| H9 | **DEFER has an unspecified owner.** The gateway DB role is read-only, yet something must create the `approval_requests` row. | Specify the flow: the gateway calls an authenticated backend endpoint. Define what happens when it is down (reject, with a clear error). |
| H10 | **Code-level issues.** `unwrap()` on request extensions, `req` used after being moved in `record_audit`, a stub identity layer returning `Ok`, and DEFER returning a bare status code with no `DeferResponse` body. Also, `Next<B>` is axum 0.6-style. | Write the real pipeline with typed extractors and no panics. Add `#![deny(clippy::unwrap_used)]`. |

## 3. Stress test suite

### Fault injection (chaos)

| Test | Method | Pass criterion |
| --- | --- | --- |
| Control-plane blackout | Kill backend and NATS for 10 min, 1 h, 25 h | Valid grants served until `valid_until`, then rejected. Revoked identities never pass. |
| Poison message | Publish malformed, oversized and out-of-order NATS messages | Subscriber survives and alerts. Stale update cannot resurrect a revoked policy. |
| Dropped revocation | Drop the revoke message | Agent denied within the token TTL. Heartbeat loss triggers degraded mode. |
| Audit flood | Saturate the audit channel, then run a sensitive action | Sensitive action blocked or durably logged. Drops are recorded. |
| DB failover and pool reuse | Fail over mid-transaction, with PgBouncer | No cross-tenant leakage. Tenant GUC never persists across transactions. |

### Adversarial

| Test | Method | Pass criterion |
| --- | --- | --- |
| Direct tool bypass | Call tools from the agent network | Blocked at the network layer. |
| Token and body mismatch | Agent A's token with agent B's ID | Rejected and logged. |
| JWT abuse | `alg:none`, algorithm confusion, bad `kid`, wrong `aud`/`iss`, expired, future `iat` | All rejected. |
| Approval replay | Reuse a token, change payload key order or whitespace, change the action, use another agent | Rejected, except the exact approved single use. |
| Idempotency abuse | Replay a PASS key after revocation, and with a different payload | Rejected. |
| Prompt-injection exfiltration | Injected content drives an *authorized* send tool to an external address | Blocked by parameter constraints or egress approval. |
| Tenant escape | IDOR on all management endpoints, SQL injection that tries `SET app.current_tenant_id` | Zero cross-tenant rows. Run as an automated test with a dedicated role that has no `BYPASSRLS`. |
| Audit tamper | Edit a middle row, delete the tail, recompute the chain as DBA | Mid-row edit fails verification. Tail truncation and recompute are caught by the external checkpoint. |

### Concurrency and load

- Run 1,000+ concurrent inserts per tenant. The chain must be gap-free and linear (verify `seq`).
- Test thundering-herd cache misses and rate-limit fairness across replicas (noisy neighbour).
- Fuzz the gateway: JWT parser, JSON body, NATS payloads, header edge cases, with `cargo-fuzz`.
- Property test: for any policy state and request, no PASS exists without a matching, valid, unrevoked grant.

## 4. Recommended order of work

1. **Decide the enforcement topology (C1, C2).** Everything else is cosmetic if agents can bypass the gateway.
2. **Define the trust roots (C8, H3, H4).** Cover KMS-held signing keys, signed policy bundles, and agent key custody.
3. **Rewrite the revocation and cache model (C3, C4, H1, H5)** around versions, tombstones, `valid_until` and a revoked-identity set.
4. **Fix the schema and audit design (C5, C6, C7)** before the first migration.
5. **Build the stress suite alongside the code.** Treat the "disable detection, enforcement must still hold" and "policy backend unavailable" cases as release blockers.

## 5. Wording to revise

Phrases like "mathematically sound", "can *never* query another tenant", "provably resilient" and "architecture is verified" are claims you can't back up yet. A supportable version is "design reviewed, with these specific tests passing."
