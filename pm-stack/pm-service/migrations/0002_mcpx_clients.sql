-- Managed private MCPX clients live in the PM_AUTH_DB, separate from Surface C.
-- Lifecycle entries are appended atomically with the state change.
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
