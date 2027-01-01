-- Companion table for per-client ID Launchpad public identity metadata ONLY.
-- Raw private keys, seeds, PKCS#8 blobs, JWK private parameters, or session cookies
-- must NEVER be stored in this table.
CREATE TABLE IF NOT EXISTS pm_mcpx_client_identity (
  client_id TEXT PRIMARY KEY,
  id_graph_id TEXT,
  id_public_key TEXT,
  id_key_ref TEXT,
  identity_created_at TEXT,
  updated_at TEXT NOT NULL
);
