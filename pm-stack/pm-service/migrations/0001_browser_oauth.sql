-- Server-side state for the pm-service Code+PKCE and browser-session flow.
-- Provider tokens are not stored. The pending verifier expires with its state;
-- session principals contain identity metadata only and are re-resolved live.

CREATE TABLE pm_oauth_pending_login (
  state TEXT PRIMARY KEY,
  nonce TEXT NOT NULL,
  verifier TEXT NOT NULL,
  created_at INTEGER NOT NULL
);

CREATE INDEX pm_oauth_pending_login_created_at_idx
  ON pm_oauth_pending_login (created_at);

CREATE TABLE pm_browser_session (
  session_id TEXT PRIMARY KEY,
  principal_json TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  last_seen_at INTEGER NOT NULL
);

CREATE TABLE pm_browser_session_audit (
  event_id TEXT PRIMARY KEY,
  event TEXT NOT NULL CHECK (event IN ('login', 'logout', 'revoked')),
  session_id TEXT NOT NULL,
  account_id TEXT NOT NULL,
  binding_id TEXT NOT NULL,
  at INTEGER NOT NULL
);

CREATE INDEX pm_browser_session_audit_account_at_idx
  ON pm_browser_session_audit (account_id, at);
