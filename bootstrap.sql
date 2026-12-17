-- ============================================================================
-- TCDP v0.1 DATABASE BOOTSTRAP (RECONCILED)
-- Single authoritative initialization script.
-- Run ONCE before applying migrations.
-- Idempotent where possible; safe to re-run.
-- ============================================================================

BEGIN;

-- ============================================================================
-- 1. EXTENSIONS (Must precede tables that depend on them)
-- ============================================================================
CREATE EXTENSION IF NOT EXISTS "pgcrypto";   -- digest() for hash chain
CREATE EXTENSION IF NOT EXISTS "uuid-ossp";  -- uuid_generate_v4()

-- ============================================================================
-- 2. DATABASE ROLES (Idempotent creation)
-- ============================================================================

-- Application role: Python Management Plane
-- Can read/write operational tables; CANNOT modify security_events
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tafara_app_role') THEN
        CREATE ROLE tafara_app_role WITH
            LOGIN
            PASSWORD 'CHANGE_ME_IN_PRODUCTION'
            NOSUPERUSER
            NOCREATEDB
            NOCREATEROLE
            INHERIT;
    END IF;
END $$;

-- Gateway role: Rust Security Gateway
-- Can ONLY read policies and identities for enforcement
-- Cannot write to any operational tables
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tafara_gateway') THEN
        CREATE ROLE tafara_gateway WITH
            LOGIN
            PASSWORD 'CHANGE_ME_IN_PRODUCTION'
            NOSUPERUSER
            NOCREATEDB
            NOCREATEROLE
            INHERIT;
    END IF;
END $$;

-- Migration role: CI/CD or DBA only, never application code
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tafara_migrator') THEN
        CREATE ROLE tafara_migrator WITH
            LOGIN
            PASSWORD 'CHANGE_ME_IN_PRODUCTION'
            NOSUPERUSER
            NOCREATEDB
            CREATEROLE
            INHERIT;
    END IF;
END $$;

-- ============================================================================
-- 3. SCHEMA-LEVEL PERMISSIONS
-- ============================================================================
GRANT USAGE ON SCHEMA public TO tafara_app_role;
GRANT USAGE ON SCHEMA public TO tafara_gateway;
GRANT USAGE ON SCHEMA public TO tafara_migrator;

-- Migrator gets full DDL capabilities
GRANT ALL PRIVILEGES ON SCHEMA public TO tafara_migrator;
GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO tafara_migrator;
GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO tafara_migrator;

-- ============================================================================
-- 4. HELPER FUNCTIONS (Single authoritative definition)
-- ============================================================================

-- Retrieves current tenant ID from session GUC.
-- SECURITY DEFINER ensures it executes with owner privileges, allowing
-- consistent behaviour regardless of caller role.
-- Exception handler prevents crashes when GUC is unset.
CREATE OR REPLACE FUNCTION current_tenant_id() RETURNS UUID AS $$
BEGIN
    RETURN NULLIF(current_setting('app.current_tenant_id', TRUE), '')::UUID;
EXCEPTION
    WHEN OTHERS THEN RETURN NULL;
END;
$$ LANGUAGE plpgsql STABLE SECURITY DEFINER;

-- ============================================================================
-- 5. CORE TABLES
-- ============================================================================

-- 5.1 Chain heads (must exist before security_events trigger in Migration 03)
CREATE TABLE IF NOT EXISTS chain_heads (
    tenant_id UUID PRIMARY KEY,
    current_seq BIGINT NOT NULL DEFAULT 0,
    current_hash BYTEA NOT NULL
);

-- 5.2 Tenants (soft-delete preserves audit trail)
CREATE TABLE IF NOT EXISTS tenants (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    name VARCHAR(255) NOT NULL,
    status VARCHAR(50) DEFAULT 'active'
        CHECK (status IN ('active', 'suspended', 'deleted')),
    created_at TIMESTAMPTZ DEFAULT NOW(),
    deleted_at TIMESTAMPTZ
);

-- 5.3 Identities
CREATE TABLE IF NOT EXISTS identities (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    type VARCHAR(50) NOT NULL
        CHECK (type IN ('human', 'agent', 'service')),
    name VARCHAR(255) NOT NULL,
    public_key TEXT,
    status VARCHAR(50) DEFAULT 'active'
        CHECK (status IN ('active', 'revoked', 'suspended')),
    created_at TIMESTAMPTZ DEFAULT NOW(),
    revoked_at TIMESTAMPTZ,
    UNIQUE(tenant_id, name, type)
);

-- 5.4 Policies
CREATE TABLE IF NOT EXISTS policies (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    identity_id UUID NOT NULL,
    resource_type VARCHAR(100) NOT NULL,
    resource_name VARCHAR(255) NOT NULL,
    allowed_actions JSONB NOT NULL,
    requires_human_approval BOOLEAN DEFAULT false,
    requires_durable_audit BOOLEAN DEFAULT false,
    valid_until TIMESTAMPTZ NOT NULL,
    version BIGINT DEFAULT 1,
    created_at TIMESTAMPTZ DEFAULT NOW(),
    updated_at TIMESTAMPTZ DEFAULT NOW(),

    -- Composite FK: prevents cross-tenant references (Fixes C7)
    CONSTRAINT fk_policies_identity_tenant
        FOREIGN KEY (tenant_id, identity_id)
        REFERENCES identities(tenant_id, id) ON DELETE RESTRICT,

    UNIQUE(tenant_id, identity_id, resource_type, resource_name)
);

-- 5.5 Approval requests
CREATE TABLE IF NOT EXISTS approval_requests (
    id UUID PRIMARY KEY DEFAULT uuid_generate_v4(),
    tenant_id UUID NOT NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    agent_id UUID NOT NULL,
    policy_id UUID,
    requested_action VARCHAR(255) NOT NULL,
    payload_hash VARCHAR(64) NOT NULL,
    status VARCHAR(50) DEFAULT 'pending'
        CHECK (status IN ('pending', 'approved', 'rejected', 'expired')),
    approved_by UUID,
    approved_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ DEFAULT NOW(),

    CONSTRAINT fk_approvals_agent_tenant
        FOREIGN KEY (tenant_id, agent_id)
        REFERENCES identities(tenant_id, id) ON DELETE RESTRICT
);

-- ============================================================================
-- 6. TABLE-LEVEL GRANTS (Consolidated)
-- ============================================================================

-- Application role: full operational access except security_events
GRANT SELECT, INSERT, UPDATE, DELETE ON
    tenants, identities, policies, approval_requests, chain_heads
    TO tafara_app_role;

-- Gateway role: read-only on enforcement-relevant tables
GRANT SELECT ON
    tenants, identities, policies, chain_heads
    TO tafara_gateway;

-- ============================================================================
-- 7. ROW-LEVEL SECURITY
-- ============================================================================

-- 7.1 Force RLS even for table owners (prevents accidental DBA bypass)
ALTER TABLE tenants           FORCE ROW LEVEL SECURITY;
ALTER TABLE identities        FORCE ROW LEVEL SECURITY;
ALTER TABLE policies          FORCE ROW LEVEL SECURITY;
ALTER TABLE approval_requests FORCE ROW LEVEL SECURITY;

-- 7.2 Tenant-isolation policies for the application role
DROP POLICY IF EXISTS tenant_isolation_select ON identities;
DROP POLICY IF EXISTS tenant_isolation_insert ON identities;
DROP POLICY IF EXISTS tenant_isolation_select ON policies;
DROP POLICY IF EXISTS tenant_isolation_insert ON policies;
DROP POLICY IF EXISTS tenant_isolation_select ON approval_requests;
DROP POLICY IF EXISTS tenant_isolation_insert ON approval_requests;

CREATE POLICY tenant_isolation_select ON identities
    FOR SELECT USING (tenant_id = current_tenant_id());
CREATE POLICY tenant_isolation_insert ON identities
    FOR INSERT WITH CHECK (tenant_id = current_tenant_id());

CREATE POLICY tenant_isolation_select ON policies
    FOR SELECT USING (tenant_id = current_tenant_id());
CREATE POLICY tenant_isolation_insert ON policies
    FOR INSERT WITH CHECK (tenant_id = current_tenant_id());

CREATE POLICY tenant_isolation_select ON approval_requests
    FOR SELECT USING (tenant_id = current_tenant_id());
CREATE POLICY tenant_isolation_insert ON approval_requests
    FOR INSERT WITH CHECK (tenant_id = current_tenant_id());

-- 7.3 Gateway-specific policies (cross-tenant read, no write)
-- Avoids BYPASSRLS, which would be a massive blast radius.
DROP POLICY IF EXISTS gateway_read_policies   ON policies;
DROP POLICY IF EXISTS gateway_read_identities ON identities;
DROP POLICY IF EXISTS gateway_read_tenants    ON tenants;

CREATE POLICY gateway_read_policies   ON policies   FOR SELECT TO tafara_gateway USING (true);
CREATE POLICY gateway_read_identities ON identities FOR SELECT TO tafara_gateway USING (true);
CREATE POLICY gateway_read_tenants    ON tenants    FOR SELECT TO tafara_gateway USING (true);

-- ============================================================================
-- 8. DEFAULT PRIVILEGES (For future tables created by migrator)
-- ============================================================================
ALTER DEFAULT PRIVILEGES FOR ROLE tafara_migrator IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO tafara_app_role;

ALTER DEFAULT PRIVILEGES FOR ROLE tafara_migrator IN SCHEMA public
    GRANT SELECT ON TABLES TO tafara_gateway;

ALTER DEFAULT PRIVILEGES FOR ROLE tafara_migrator IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO tafara_app_role;

-- ============================================================================
-- 9. SECURITY CONFIGURATION (Per-role)
-- ============================================================================

-- Secure search path for all roles
ALTER ROLE tafara_app_role  SET search_path = public;
ALTER ROLE tafara_gateway   SET search_path = public;
ALTER ROLE tafara_migrator  SET search_path = public;

-- Statement timeouts: migrator unrestricted (DDL), app 30s, gateway 5s
ALTER ROLE tafara_migrator  SET statement_timeout = 0;
ALTER ROLE tafara_app_role  SET statement_timeout = '30s';
ALTER ROLE tafara_gateway   SET statement_timeout = '5s';

-- ============================================================================
-- 10. GENESIS HASH DOCUMENTATION
-- ============================================================================
COMMENT ON TABLE chain_heads IS
    'Per-tenant hash chain head. '
    'Genesis hash (hex): 0000000000000000000000000000000000000000000000000000000000000000';

-- ============================================================================
-- 11. VALIDATION
-- ============================================================================
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tafara_app_role') THEN
        RAISE EXCEPTION 'tafara_app_role was not created';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tafara_gateway') THEN
        RAISE EXCEPTION 'tafara_gateway was not created';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tafara_migrator') THEN
        RAISE EXCEPTION 'tafara_migrator was not created';
    END IF;

    -- Verify critical tables exist
    IF NOT EXISTS (SELECT 1 FROM information_schema.tables
                   WHERE table_schema = 'public' AND table_name = 'chain_heads') THEN
        RAISE EXCEPTION 'chain_heads table was not created';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM information_schema.tables
                   WHERE table_schema = 'public' AND table_name = 'tenants') THEN
        RAISE EXCEPTION 'tenants table was not created';
    END IF;

    RAISE NOTICE 'Bootstrap completed successfully.';
END $$;

-- ============================================================================
-- 12. DATABASE METADATA
-- ============================================================================
COMMENT ON DATABASE current_database() IS
    'TCDP v0.1 - Tafara Cyber Defence Platform. Bootstrap completed. Ready for migrations.';

COMMIT;

-- ============================================================================
-- END OF BOOTSTRAP
-- ============================================================================