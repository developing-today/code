//! Passkey store + WebAuthn ceremony core (#16731, slice 1 of
//! #13973): passkey credentials stored against the account in the
//! runtime store, with the same audit discipline as the identity
//! store (#13415).
//!
//! - `passkeys` — one row per credential: the serialized
//!   `webauthn_rs::prelude::Passkey`, its binding (`path` — tied to
//!   the sign-in path it was created under — or `standalone`, bound
//!   to the account only), the user-given name, and `status`
//!   (`active` | `revoked`). Unlimited per account by design: the
//!   account-merge workstream's constraint (#13973 §4) is that no
//!   per-account uniqueness may ever be introduced here.
//! - `passkey_providers` — the attachment set: credential id ×
//!   provider. A path-bound passkey starts attached to its bound
//!   provider; a standalone passkey's set is empty.
//! - `passkey_events` — append-only history (`passkey_register` |
//!   `passkey_rebind` | `passkey_attach` | `passkey_detach` |
//!   `passkey_rename` | `passkey_revoke` | `passkey_auth` |
//!   `passkey_auth_denied`), protected by the same no-UPDATE /
//!   no-DELETE triggers as `identity_events`.
//!
//! The ceremony core wraps webauthn-rs (no hand-rolled
//! attestation/assertion crypto): registration and assertion
//! verification, sign-count clone detection, and revocation
//! enforcement at authentication time. The account-session HTTP
//! surface (slice 2 of #13973, #17188) lives in `account.rs` and
//! calls the store operations here; session establishment from a
//! verified passkey assertion (slice 3 of #13973, #18178) is
//! [`session_identity_for`] plus
//! [`PasskeyService::finish_authentication_for_session`] here,
//! with the HTTP login surface in `account.rs`.

use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::Mutex;
use url::Url;
use uuid::Uuid;
use webauthn_rs::prelude::{
    CreationChallengeResponse, Passkey, PasskeyAuthentication, PasskeyRegistration,
    PublicKeyCredential, RegisterPublicKeyCredential, RequestChallengeResponse, Webauthn,
    WebauthnBuilder,
};

pub const BINDING_PATH: &str = "path";
pub const BINDING_STANDALONE: &str = "standalone";

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_REVOKED: &str = "revoked";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyRow {
    /// base64url of the WebAuthn credential id (the store key).
    pub credential_id: String,
    pub account_id: String,
    pub name: String,
    /// `path` | `standalone`
    pub binding: String,
    pub bound_provider: Option<String>,
    pub bound_subject: Option<String>,
    /// `active` | `revoked`
    pub status: String,
    /// The stored credential's sign counter after the last
    /// accepted authentication (0 before the first).
    pub sign_count: u32,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    /// The attachment set, in provider order.
    pub providers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyEvent {
    pub ts_unix: i64,
    /// passkey_register | passkey_rebind | passkey_attach |
    /// passkey_detach | passkey_rename | passkey_revoke |
    /// passkey_auth | passkey_auth_denied
    pub event: String,
    pub credential_id: String,
    pub account_id: String,
    pub actor: String,
}

pub struct PasskeyStore {
    conn: Mutex<Connection>,
}

impl PasskeyStore {
    /// Open (or create) the passkey database at `path`; `None`
    /// opens an in-memory database (tests).
    pub fn open(path: Option<&Path>) -> Result<Self, String> {
        let conn = match path {
            Some(p) => {
                if let Some(parent) = p.parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent).map_err(|e| {
                            format!(
                                "failed to create passkey db directory {}: {e}",
                                parent.display()
                            )
                        })?;
                    }
                }
                Connection::open(p)
                    .map_err(|e| format!("failed to open passkey db {}: {e}", p.display()))?
            }
            None => Connection::open_in_memory()
                .map_err(|e| format!("failed to open in-memory passkey db: {e}"))?,
        };
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS passkeys (
                credential_id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                credential_json TEXT NOT NULL,
                binding TEXT NOT NULL,
                bound_provider TEXT,
                bound_subject TEXT,
                name TEXT NOT NULL,
                status TEXT NOT NULL,
                sign_count INTEGER NOT NULL,
                created_at INTEGER NOT NULL,
                last_used_at INTEGER
            );
            CREATE TABLE IF NOT EXISTS passkey_providers (
                credential_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                PRIMARY KEY (credential_id, provider)
            );
            CREATE TABLE IF NOT EXISTS passkey_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ts_unix INTEGER NOT NULL,
                event TEXT NOT NULL,
                credential_id TEXT NOT NULL,
                account_id TEXT NOT NULL,
                actor TEXT NOT NULL
            );
            CREATE TRIGGER IF NOT EXISTS passkey_events_no_update
            BEFORE UPDATE ON passkey_events BEGIN
                SELECT RAISE(ABORT, 'passkey history is append-only');
            END;
            CREATE TRIGGER IF NOT EXISTS passkey_events_no_delete
            BEFORE DELETE ON passkey_events BEGIN
                SELECT RAISE(ABORT, 'passkey history is append-only');
            END;",
        )
        .map_err(|e| format!("failed to initialise passkey schema: {e}"))?;
        Ok(PasskeyStore {
            conn: Mutex::new(conn),
        })
    }

    fn record_event(
        conn: &Connection,
        event: &str,
        credential_id: &str,
        account_id: &str,
        actor: &str,
    ) -> Result<(), String> {
        conn.execute(
            "INSERT INTO passkey_events (ts_unix, event, credential_id, account_id, actor)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                crate::registry::now_unix(),
                event,
                credential_id,
                account_id,
                actor
            ],
        )
        .map_err(|e| format!("passkey event insert failed: {e}"))?;
        Ok(())
    }

    fn row_from(
        conn: &Connection,
        credential_id: String,
        account_id: String,
        name: String,
        binding: String,
        bound_provider: Option<String>,
        bound_subject: Option<String>,
        status: String,
        sign_count: i64,
        created_at: i64,
        last_used_at: Option<i64>,
    ) -> Result<PasskeyRow, String> {
        let mut stmt = conn
            .prepare(
                "SELECT provider FROM passkey_providers
                 WHERE credential_id = ?1 ORDER BY provider",
            )
            .map_err(|e| format!("passkey providers query failed: {e}"))?;
        let providers = stmt
            .query_map(rusqlite::params![credential_id], |row| {
                row.get::<_, String>(0)
            })
            .map_err(|e| format!("passkey providers query failed: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("passkey provider read failed: {e}"))?;
        Ok(PasskeyRow {
            credential_id,
            account_id,
            name,
            binding,
            bound_provider,
            bound_subject,
            status,
            sign_count: sign_count as u32,
            created_at,
            last_used_at,
            providers,
        })
    }

    fn load_row(conn: &Connection, credential_id: &str) -> Result<Option<PasskeyRow>, String> {
        let row = conn
            .query_row(
                "SELECT account_id, name, binding, bound_provider, bound_subject,
                        status, sign_count, created_at, last_used_at
                 FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<String>>(3)?,
                        row.get::<_, Option<String>>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, i64>(6)?,
                        row.get::<_, i64>(7)?,
                        row.get::<_, Option<i64>>(8)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("passkey query failed: {e}"))?;
        match row {
            None => Ok(None),
            Some((
                account_id,
                name,
                binding,
                bound_provider,
                bound_subject,
                status,
                sign_count,
                created_at,
                last_used_at,
            )) => Ok(Some(Self::row_from(
                conn,
                credential_id.to_string(),
                account_id,
                name,
                binding,
                bound_provider,
                bound_subject,
                status,
                sign_count,
                created_at,
                last_used_at,
            )?)),
        }
    }

    /// Store a freshly verified registration. The credential id
    /// must be unseen anywhere in the store (webauthn-rs requires
    /// the relying party to assert this); a duplicate is an error,
    /// never a silent overwrite. Writes the `passkey_register`
    /// event in the same transaction.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_registered(
        &self,
        account_id: &str,
        passkey: &Passkey,
        name: &str,
        binding: &str,
        bound_provider: Option<&str>,
        bound_subject: Option<&str>,
        actor: &str,
    ) -> Result<PasskeyRow, String> {
        check_binding(binding, bound_provider, bound_subject)?;
        let credential_id = crate::b64url(passkey.cred_id().as_ref());
        let credential_json = serde_json::to_string(passkey)
            .map_err(|e| format!("passkey credential encode failed: {e}"))?;
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey register transaction failed: {e}"))?;
        let inserted = tx
            .execute(
                "INSERT OR IGNORE INTO passkeys
                 (credential_id, account_id, credential_json, binding, bound_provider,
                  bound_subject, name, status, sign_count, created_at, last_used_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'active', 0, ?8, NULL)",
                rusqlite::params![
                    credential_id,
                    account_id,
                    credential_json,
                    binding,
                    bound_provider,
                    bound_subject,
                    name,
                    crate::registry::now_unix()
                ],
            )
            .map_err(|e| format!("passkey insert failed: {e}"))?;
        if inserted == 0 {
            return Err(format!(
                "credential {credential_id} is already registered; refusing to overwrite"
            ));
        }
        if binding == BINDING_PATH {
            tx.execute(
                "INSERT OR IGNORE INTO passkey_providers (credential_id, provider)
                 VALUES (?1, ?2)",
                rusqlite::params![credential_id, bound_provider.unwrap()],
            )
            .map_err(|e| format!("passkey attachment insert failed: {e}"))?;
        }
        Self::record_event(&tx, "passkey_register", &credential_id, account_id, actor)?;
        let row = Self::load_row(&tx, &credential_id)?.expect("just inserted");
        tx.commit()
            .map_err(|e| format!("passkey register commit failed: {e}"))?;
        Ok(row)
    }

    /// One credential: its row and the parsed `Passkey` the
    /// ceremony core authenticates against.
    pub fn credential(&self, credential_id: &str) -> Result<Option<(PasskeyRow, Passkey)>, String> {
        let conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let Some(row) = Self::load_row(&conn, credential_id)? else {
            return Ok(None);
        };
        let credential_json: String = conn
            .query_row(
                "SELECT credential_json FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |r| r.get(0),
            )
            .map_err(|e| format!("passkey credential query failed: {e}"))?;
        let passkey: Passkey = serde_json::from_str(&credential_json)
            .map_err(|e| format!("passkey credential decode failed: {e}"))?;
        Ok(Some((row, passkey)))
    }

    /// Every credential row of an account, in creation order.
    pub fn list_for_account(&self, account_id: &str) -> Result<Vec<PasskeyRow>, String> {
        let conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let mut stmt = conn
            .prepare(
                "SELECT credential_id FROM passkeys WHERE account_id = ?1
                 ORDER BY rowid ASC",
            )
            .map_err(|e| format!("passkey list query failed: {e}"))?;
        let ids = stmt
            .query_map(rusqlite::params![account_id], |row| row.get::<_, String>(0))
            .map_err(|e| format!("passkey list query failed: {e}"))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("passkey list read failed: {e}"))?;
        let mut out = Vec::with_capacity(ids.len());
        for id in ids {
            out.push(Self::load_row(&conn, &id)?.expect("listed credential exists"));
        }
        Ok(out)
    }

    /// The account's active credentials with their parsed
    /// `Passkey`s — the authentication allow-list source. Revoked
    /// credentials are excluded here AND refused again at finish
    /// time (a revocation between begin and finish must hold).
    pub fn active_credentials_for_account(
        &self,
        account_id: &str,
    ) -> Result<Vec<(PasskeyRow, Passkey)>, String> {
        let mut out = Vec::new();
        for row in self.list_for_account(account_id)? {
            if row.status == STATUS_ACTIVE {
                let (_, passkey) = self
                    .credential(&row.credential_id)?
                    .expect("listed credential exists");
                out.push((row, passkey));
            }
        }
        Ok(out)
    }

    /// Persist a verified authentication: the updated credential
    /// (webauthn-rs may rotate internals), the new sign counter,
    /// and the last-used stamp, with the `passkey_auth` event.
    pub fn record_authentication(
        &self,
        credential_id: &str,
        updated: &Passkey,
        sign_count: u32,
        actor: &str,
    ) -> Result<(), String> {
        let credential_json = serde_json::to_string(updated)
            .map_err(|e| format!("passkey credential encode failed: {e}"))?;
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey auth transaction failed: {e}"))?;
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey auth lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Err(format!("unknown credential {credential_id}"));
        };
        let now = crate::registry::now_unix();
        tx.execute(
            "UPDATE passkeys SET credential_json = ?1, sign_count = ?2, last_used_at = ?3
             WHERE credential_id = ?4",
            rusqlite::params![credential_json, sign_count as i64, now, credential_id],
        )
        .map_err(|e| format!("passkey auth update failed: {e}"))?;
        Self::record_event(&tx, "passkey_auth", credential_id, &account_id, actor)?;
        tx.commit()
            .map_err(|e| format!("passkey auth commit failed: {e}"))?;
        Ok(())
    }

    /// Record a refused authentication (revoked credential,
    /// sign-count regression) in the history, mirroring how a
    /// denied door login is audited: the denial is a fact about the
    /// account's security posture, not a silent drop.
    pub fn record_auth_denied(&self, credential_id: &str, actor: &str) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let account_id: Option<String> = conn
            .query_row(
                "SELECT account_id FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey denial lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Err(format!("unknown credential {credential_id}"));
        };
        Self::record_event(
            &conn,
            "passkey_auth_denied",
            credential_id,
            &account_id,
            actor,
        )
    }

    /// Revoke a credential: status flips to `revoked`, the row is
    /// retained, and the `passkey_revoke` event joins the history.
    /// Returns false when the credential was not active.
    pub fn revoke(&self, credential_id: &str, actor: &str) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey revoke transaction failed: {e}"))?;
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM passkeys
                 WHERE credential_id = ?1 AND status = 'active'",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey revoke lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Ok(false);
        };
        tx.execute(
            "UPDATE passkeys SET status = 'revoked' WHERE credential_id = ?1",
            rusqlite::params![credential_id],
        )
        .map_err(|e| format!("passkey revoke failed: {e}"))?;
        Self::record_event(&tx, "passkey_revoke", credential_id, &account_id, actor)?;
        tx.commit()
            .map_err(|e| format!("passkey revoke commit failed: {e}"))?;
        Ok(true)
    }

    /// Change a credential's binding (slice 2's surface calls
    /// this): `path` re-ties it to the named sign-in path,
    /// `standalone` cuts it loose to the account. Audited as
    /// `passkey_rebind` because it widens or narrows what the
    /// credential can open (#13973 §4).
    pub fn rebind(
        &self,
        credential_id: &str,
        binding: &str,
        bound_provider: Option<&str>,
        bound_subject: Option<&str>,
        actor: &str,
    ) -> Result<bool, String> {
        check_binding(binding, bound_provider, bound_subject)?;
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey rebind transaction failed: {e}"))?;
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey rebind lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Ok(false);
        };
        tx.execute(
            "UPDATE passkeys SET binding = ?1, bound_provider = ?2, bound_subject = ?3
             WHERE credential_id = ?4",
            rusqlite::params![binding, bound_provider, bound_subject, credential_id],
        )
        .map_err(|e| format!("passkey rebind failed: {e}"))?;
        Self::record_event(&tx, "passkey_rebind", credential_id, &account_id, actor)?;
        tx.commit()
            .map_err(|e| format!("passkey rebind commit failed: {e}"))?;
        Ok(true)
    }

    /// Attach a credential to one more provider (its attachment
    /// set grows; the binding is unchanged). Audited as
    /// `passkey_attach`. Returns false when already attached.
    pub fn attach_provider(
        &self,
        credential_id: &str,
        provider: &str,
        actor: &str,
    ) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey attach transaction failed: {e}"))?;
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey attach lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Err(format!("unknown credential {credential_id}"));
        };
        let inserted = tx
            .execute(
                "INSERT OR IGNORE INTO passkey_providers (credential_id, provider)
                 VALUES (?1, ?2)",
                rusqlite::params![credential_id, provider],
            )
            .map_err(|e| format!("passkey attach failed: {e}"))?;
        if inserted == 1 {
            Self::record_event(&tx, "passkey_attach", credential_id, &account_id, actor)?;
        }
        tx.commit()
            .map_err(|e| format!("passkey attach commit failed: {e}"))?;
        Ok(inserted == 1)
    }

    /// Detach a credential from one provider (its attachment set
    /// shrinks; the binding is unchanged). Audited as
    /// `passkey_detach`. Returns false when the credential was not
    /// attached to that provider.
    pub fn detach_provider(
        &self,
        credential_id: &str,
        provider: &str,
        actor: &str,
    ) -> Result<bool, String> {
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey detach transaction failed: {e}"))?;
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey detach lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Err(format!("unknown credential {credential_id}"));
        };
        let deleted = tx
            .execute(
                "DELETE FROM passkey_providers
                 WHERE credential_id = ?1 AND provider = ?2",
                rusqlite::params![credential_id, provider],
            )
            .map_err(|e| format!("passkey detach failed: {e}"))?;
        if deleted == 1 {
            Self::record_event(&tx, "passkey_detach", credential_id, &account_id, actor)?;
        }
        tx.commit()
            .map_err(|e| format!("passkey detach commit failed: {e}"))?;
        Ok(deleted == 1)
    }

    /// Rename a credential (the user-given name shown in the
    /// account surface's listing). Audited as `passkey_rename`.
    /// Returns false when the credential does not exist.
    pub fn rename(
        &self,
        credential_id: &str,
        name: &str,
        actor: &str,
    ) -> Result<bool, String> {
        if name.trim().is_empty() {
            return Err("a passkey name must not be empty".to_string());
        }
        let mut conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let tx = conn
            .transaction()
            .map_err(|e| format!("passkey rename transaction failed: {e}"))?;
        let account_id: Option<String> = tx
            .query_row(
                "SELECT account_id FROM passkeys WHERE credential_id = ?1",
                rusqlite::params![credential_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| format!("passkey rename lookup failed: {e}"))?;
        let Some(account_id) = account_id else {
            return Ok(false);
        };
        tx.execute(
            "UPDATE passkeys SET name = ?1 WHERE credential_id = ?2",
            rusqlite::params![name, credential_id],
        )
        .map_err(|e| format!("passkey rename failed: {e}"))?;
        Self::record_event(&tx, "passkey_rename", credential_id, &account_id, actor)?;
        tx.commit()
            .map_err(|e| format!("passkey rename commit failed: {e}"))?;
        Ok(true)
    }

    /// The full append-only passkey history, in order.
    pub fn events(&self) -> Result<Vec<PasskeyEvent>, String> {
        let conn = self.conn.lock().map_err(|_| "passkey lock poisoned")?;
        let mut stmt = conn
            .prepare(
                "SELECT ts_unix, event, credential_id, account_id, actor
                 FROM passkey_events ORDER BY id ASC",
            )
            .map_err(|e| format!("passkey events query failed: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(PasskeyEvent {
                    ts_unix: row.get(0)?,
                    event: row.get(1)?,
                    credential_id: row.get(2)?,
                    account_id: row.get(3)?,
                    actor: row.get(4)?,
                })
            })
            .map_err(|e| format!("passkey events query failed: {e}"))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("passkey event read failed: {e}"))?);
        }
        Ok(out)
    }
}

/// The account-session identity a verified assertion by this
/// credential establishes (slice 3 of #13973, #18178) — the scope
/// rule of #13973 §4/§5.3, as a pure function of the stored row:
///
/// - a `standalone` passkey binds to the account only, so it
///   establishes the session on its own: identity
///   `passkey:<credential_id>`, whatever sign-in path (if any)
///   the assertion was presented under;
/// - a `path` passkey reaches sessions for exactly its attached
///   providers: the assertion must name one of them (`provider`),
///   and the session identity is
///   `<provider>:passkey:<credential_id>`; any other provider —
///   or none — is refused;
/// - a revoked credential establishes nothing (defence in depth:
///   `finish_authentication` already refuses revoked rows before
///   this is consulted).
pub fn session_identity_for(
    row: &PasskeyRow,
    provider: Option<&str>,
) -> Result<String, String> {
    if row.status != STATUS_ACTIVE {
        return Err(format!(
            "credential {} is {}; it establishes no session",
            row.credential_id, row.status
        ));
    }
    match row.binding.as_str() {
        BINDING_STANDALONE => Ok(format!("passkey:{}", row.credential_id)),
        BINDING_PATH => {
            let Some(provider) = provider.filter(|p| !p.is_empty()) else {
                return Err(format!(
                    "credential {} is path-bound; a session requires the sign-in path it is asserted under",
                    row.credential_id
                ));
            };
            if row.providers.iter().any(|p| p == provider) {
                Ok(format!("{provider}:passkey:{}", row.credential_id))
            } else {
                Err(format!(
                    "credential {} is not attached to provider {provider}; it establishes no session for that path",
                    row.credential_id
                ))
            }
        }
        other => Err(format!("unknown passkey binding {other}")),
    }
}

/// The canonical store form of a credential id presented by a
/// client. The store keys credentials by the base64url encoding of
/// the raw id bytes (from `Passkey::cred_id()` at registration), but
/// an assertion's `PublicKeyCredential.id` arrives carrying the
/// base64url *text* bytes — normalize both shapes to the stored
/// form: text that round-trips as base64url of a plausible raw id
/// is already canonical; anything else is raw bytes to encode.
fn canonical_cred_id(bytes: &[u8]) -> String {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if let Ok(raw) =
            base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, text)
        {
            if raw.len() >= 16 && crate::b64url(&raw) == text {
                return text.to_string();
            }
        }
    }
    crate::b64url(bytes)
}

fn check_binding(
    binding: &str,
    bound_provider: Option<&str>,
    bound_subject: Option<&str>,
) -> Result<(), String> {
    match binding {
        BINDING_PATH => {
            if bound_provider.is_none() || bound_subject.is_none() {
                return Err(
                    "a path-bound passkey must name its bound provider and subject".to_string(),
                );
            }
            Ok(())
        }
        BINDING_STANDALONE => {
            if bound_provider.is_some() || bound_subject.is_some() {
                return Err(
                    "a standalone passkey binds to the account only; bound provider/subject must be unset"
                        .to_string(),
                );
            }
            Ok(())
        }
        other => Err(format!(
            "unknown passkey binding {other} (known: {BINDING_PATH}, {BINDING_STANDALONE})"
        )),
    }
}

/// The WebAuthn user handle for an account: derived deterministically
/// from the account id (the same derivation shape as
/// `identities::enrolled_account_id`), so a ceremony always names
/// the same user handle for the same account without a second
/// stored mapping.
fn account_user_handle(account_id: &str) -> Uuid {
    let digest = Sha256::digest(account_id.as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(bytes)
}

/// The ceremony core: webauthn-rs verification over the passkey
/// store. One service per relying party (the provider's issuer).
pub struct PasskeyService {
    webauthn: Webauthn,
    store: PasskeyStore,
}

impl PasskeyService {
    pub fn new(
        rp_id: &str,
        rp_origin: &str,
        rp_name: &str,
        store: PasskeyStore,
    ) -> Result<Self, String> {
        let origin = Url::parse(rp_origin).map_err(|e| format!("invalid RP origin: {e}"))?;
        let webauthn = WebauthnBuilder::new(rp_id, &origin)
            .map_err(|e| format!("webauthn builder failed: {e}"))?
            .rp_name(rp_name)
            .build()
            .map_err(|e| format!("webauthn build failed: {e}"))?;
        Ok(PasskeyService { webauthn, store })
    }

    pub fn store(&self) -> &PasskeyStore {
        &self.store
    }

    /// Begin a registration for `account_id`. The account's
    /// existing credential ids are excluded, so the same
    /// authenticator cannot register the same credential twice.
    pub fn begin_registration(
        &self,
        account_id: &str,
        user_name: &str,
        user_display_name: &str,
    ) -> Result<(CreationChallengeResponse, PasskeyRegistration), String> {
        let existing = self.store.list_for_account(account_id)?;
        let exclude: Vec<_> = existing
            .iter()
            .map(|row| {
                let raw = base64::Engine::decode(
                    &base64::engine::general_purpose::URL_SAFE_NO_PAD,
                    row.credential_id.as_bytes(),
                )
                .map_err(|e| format!("stored credential id decode failed: {e}"))?;
                Ok(webauthn_rs::prelude::CredentialID::from(raw))
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.webauthn
            .start_passkey_registration(
                account_user_handle(account_id),
                user_name,
                user_display_name,
                Some(exclude),
            )
            .map_err(|e| format!("passkey registration start failed: {e}"))
    }

    /// Finish a registration: verify the attestation response and
    /// store the credential with its binding. `binding` defaults
    /// per #13973: the caller passes the session's sign-in path
    /// (`path` + provider/subject) or the user's explicit
    /// distinct choice (`standalone`).
    #[allow(clippy::too_many_arguments)]
    pub fn finish_registration(
        &self,
        account_id: &str,
        state: &PasskeyRegistration,
        response: &RegisterPublicKeyCredential,
        name: &str,
        binding: &str,
        bound_provider: Option<&str>,
        bound_subject: Option<&str>,
        actor: &str,
    ) -> Result<PasskeyRow, String> {
        let passkey = self
            .webauthn
            .finish_passkey_registration(response, state)
            .map_err(|e| format!("passkey registration verification failed: {e}"))?;
        self.store.insert_registered(
            account_id,
            &passkey,
            name,
            binding,
            bound_provider,
            bound_subject,
            actor,
        )
    }

    /// Begin an authentication for `account_id` over its active
    /// credentials. An account with no active passkey cannot start
    /// (there is nothing to assert with).
    pub fn begin_authentication(
        &self,
        account_id: &str,
    ) -> Result<(RequestChallengeResponse, PasskeyAuthentication), String> {
        let creds = self.store.active_credentials_for_account(account_id)?;
        if creds.is_empty() {
            return Err(format!("account {account_id} has no active passkey"));
        }
        let passkeys: Vec<Passkey> = creds.into_iter().map(|(_, pk)| pk).collect();
        self.webauthn
            .start_passkey_authentication(&passkeys)
            .map_err(|e| format!("passkey authentication start failed: {e}"))
    }

    /// Finish an authentication: resolve the asserted credential,
    /// refuse revoked rows, verify the assertion, and enforce
    /// sign-count monotonicity (WebAuthn §21: a counter that does
    /// not advance past the stored one may be a cloned credential
    /// — reject and audit it). On success the updated credential
    /// and counter are persisted with the `passkey_auth` event.
    pub fn finish_authentication(
        &self,
        state: &PasskeyAuthentication,
        response: &PublicKeyCredential,
        actor: &str,
    ) -> Result<PasskeyRow, String> {
        let credential_id = canonical_cred_id(response.id.as_ref());
        let Some((row, mut passkey)) = self.store.credential(&credential_id)? else {
            return Err(format!("unknown credential {credential_id}"));
        };
        if row.status != STATUS_ACTIVE {
            let _ = self.store.record_auth_denied(&credential_id, actor);
            return Err(format!(
                "credential {credential_id} is {}; assertion denied",
                row.status
            ));
        }
        let result = match self.webauthn.finish_passkey_authentication(response, state) {
            Ok(result) => result,
            Err(e) => {
                // A failed verification is a denial too: audit it
                // before returning (denied assertions are audited,
                // #13973).
                let _ = self.store.record_auth_denied(&credential_id, actor);
                return Err(format!("passkey authentication verification failed: {e}"));
            }
        };
        let new_counter = result.counter();
        if new_counter != 0 && new_counter <= row.sign_count {
            let _ = self.store.record_auth_denied(&credential_id, actor);
            return Err(format!(
                "sign-count regression on credential {credential_id}: stored {}, presented {} — possible cloned authenticator",
                row.sign_count, new_counter
            ));
        }
        passkey.update_credential(&result);
        self.store
            .record_authentication(&credential_id, &passkey, new_counter, actor)?;
        self.store
            .credential(&credential_id)
            .map(|c| c.expect("just authenticated").0)
    }

    /// Finish an authentication for session establishment
    /// (slice 3 of #13973, #18178): verify the assertion exactly
    /// as [`Self::finish_authentication`] does, then apply the
    /// binding scope rule ([`session_identity_for`]) to decide
    /// whether the assertion establishes an account session and
    /// under which identity. A cryptographically valid assertion
    /// presented under a sign-in path the credential does not
    /// reach is a denial: it is audited as `passkey_auth_denied`
    /// (the `passkey_auth` event from the verified assertion
    /// stands — the authenticator did authenticate; the scope
    /// refused the session) and no identity is returned. The
    /// caller mints the session itself (see
    /// `FlowState::establish_session_cookie`), so establishment
    /// keeps the door login's rate limit and store.
    pub fn finish_authentication_for_session(
        &self,
        state: &PasskeyAuthentication,
        response: &PublicKeyCredential,
        provider: Option<&str>,
        actor: &str,
    ) -> Result<(PasskeyRow, String), String> {
        let row = self.finish_authentication(state, response, actor)?;
        match session_identity_for(&row, provider) {
            Ok(identity_key) => Ok((row, identity_key)),
            Err(reason) => {
                let _ = self.store.record_auth_denied(&row.credential_id, actor);
                Err(reason)
            }
        }
    }
}
