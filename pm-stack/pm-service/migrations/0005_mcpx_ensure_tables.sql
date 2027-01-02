-- Idempotent ensure-schema migration for PM_AUTH_DB MCPX authority, client
-- registry, audit triggers, access tokens, identity metadata, host config,
-- and temporary enrollment shortlinks. Safe to re-run on both fresh databases
-- and databases that have already applied 0002..0004.

CREATE TABLE IF NOT EXISTS pm_mcpx_client (
  client_id TEXT PRIMARY KEY NOT NULL,
  owner_account TEXT NOT NULL,
  owner_binding TEXT NOT NULL,
  policy_json TEXT NOT NULL CHECK (json_valid(policy_json)),
  secret_digest TEXT NOT NULL CHECK (length(secret_digest) = 64),
  revision INTEGER NOT NULL CHECK (revision >= 1),
  created_at INTEGER NOT NULL,
  changed_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL CHECK (expires_at > created_at),
  revoked_at INTEGER
);
CREATE INDEX IF NOT EXISTS pm_mcpx_client_owner_idx ON pm_mcpx_client(owner_account, owner_binding, client_id);

CREATE TABLE IF NOT EXISTS pm_mcpx_client_audit (
  seq INTEGER PRIMARY KEY,
  client_id TEXT NOT NULL REFERENCES pm_mcpx_client(client_id),
  revision INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('created', 'rotated', 'policy_changed', 'revoked', 'usage')),
  at INTEGER NOT NULL,
  alias TEXT,
  outcome TEXT CHECK (outcome IN ('allowed', 'denied', 'failed'))
);
CREATE INDEX IF NOT EXISTS pm_mcpx_client_audit_idx ON pm_mcpx_client_audit(client_id, seq);

CREATE TRIGGER IF NOT EXISTS pm_mcpx_client_create_audit AFTER INSERT ON pm_mcpx_client BEGIN
  INSERT INTO pm_mcpx_client_audit(client_id, revision, kind, at)
  VALUES (NEW.client_id, NEW.revision, 'created', NEW.changed_at);
END;

CREATE TRIGGER IF NOT EXISTS pm_mcpx_client_update_audit AFTER UPDATE ON pm_mcpx_client BEGIN
  INSERT INTO pm_mcpx_client_audit(client_id, revision, kind, at)
  VALUES (NEW.client_id, NEW.revision,
    CASE WHEN NEW.revoked_at IS NOT NULL THEN 'revoked'
         WHEN NEW.secret_digest <> OLD.secret_digest THEN 'rotated'
         ELSE 'policy_changed' END,
    NEW.changed_at);
END;

CREATE TABLE IF NOT EXISTS pm_mcpx_access_token (
  token_digest TEXT PRIMARY KEY NOT NULL CHECK (length(token_digest) = 64),
  client_id TEXT NOT NULL REFERENCES pm_mcpx_client(client_id),
  revision INTEGER NOT NULL CHECK (revision >= 1),
  resource TEXT NOT NULL CHECK (resource = 'https://mcpx.security.cab/mcp'),
  scopes_json TEXT NOT NULL CHECK (json_valid(scopes_json)),
  expires_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS pm_mcpx_access_token_client_idx ON pm_mcpx_access_token(client_id, revision, expires_at);
CREATE INDEX IF NOT EXISTS pm_mcpx_access_token_expiry_idx ON pm_mcpx_access_token(expires_at);

CREATE TABLE IF NOT EXISTS pm_mcpx_client_identity (
  client_id TEXT PRIMARY KEY,
  id_graph_id TEXT,
  id_public_key TEXT,
  id_key_ref TEXT,
  identity_created_at TEXT,
  updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pm_mcpx_client_host_config (
  client_id TEXT PRIMARY KEY,
  allow_as_host INTEGER NOT NULL DEFAULT 0,
  expected_capabilities_json TEXT NOT NULL DEFAULT '[]',
  disallow_extra_capabilities INTEGER NOT NULL DEFAULT 0,
  auto_pools_json TEXT NOT NULL DEFAULT '[]',
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS pm_enroll_links (
  slug TEXT PRIMARY KEY,
  owner_account TEXT NOT NULL,
  owner_binding TEXT NOT NULL,
  kind TEXT NOT NULL,
  label TEXT NOT NULL,
  client_name_prefix TEXT NOT NULL,
  scopes_json TEXT NOT NULL,
  expected_capabilities_json TEXT NOT NULL,
  disallow_extra_capabilities INTEGER NOT NULL DEFAULT 0,
  auto_pools_json TEXT NOT NULL,
  system_reqs_json TEXT NOT NULL,
  max_uses INTEGER,
  uses_count INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL,
  revoked_at INTEGER,
  created_at INTEGER NOT NULL
);
