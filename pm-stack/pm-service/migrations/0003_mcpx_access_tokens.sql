-- Short-lived, audience-bound MCPX bearer tokens. Credentials never leave the
-- PM control plane except during issuance; only bearer digests are stored here.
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
