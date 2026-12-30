//! Scoped live-session discovery (#32507). WebSocket and iroh carry the
//! same signed hint. The authenticated application supplies the expected
//! host key, membership decision, live head and transport address separately.
//! Never dial a URL or grant a read, write or roster lookup from this record.
//! Reconcile only inside a replica restricted to the same reader set.

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use anyhow::{Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_store::collab_graph::Session;
use iroh_blobs::api::{Store, blobs::BlobStatus};
use iroh_docs::{AuthorId, api::Doc, store::Query};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;

const SCHEMA: &str = "id.collab.directory/v1";
const MAX_ENTRIES: usize = 256;
const SAFE_INTEGER: u64 = (1 << 53) - 1;
const IO_BOUND: Duration = Duration::from_secs(2);
/// A host refresh is required at least every two minutes.
pub const MAX_LEASE_MS: u64 = 120_000;
/// Upper bound including framing and signature, independent of the step cap.
pub const MAX_HINT_BYTES: usize = 2048;

pub(super) fn hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(super) fn graph(s: &str) -> bool {
    s.strip_prefix("content/raw-blake3-256.").is_some_and(hash)
}

fn key_hex(pin: [u8; 32]) -> String {
    p2panda_core::Hash::from_bytes(pin).to_hex()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Live {
    session: String,
    head: String,
    roster: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Hint {
    schema: String,
    doc: String,
    host: String,
    serial: u64,
    issued_ms: u64,
    expires_ms: u64,
    live: Option<Live>,
}

impl Hint {
    fn check(&self) -> Result<()> {
        ensure!(
            self.schema == SCHEMA
                && graph(&self.doc)
                && hash(&self.host)
                && self.serial <= SAFE_INTEGER
                && self.issued_ms < self.expires_ms
                && self.expires_ms <= SAFE_INTEGER
                && self.expires_ms - self.issued_ms <= MAX_LEASE_MS,
            "invalid directory entry"
        );
        if let Some(live) = &self.live {
            ensure!(
                (1..=512).contains(&live.session.len())
                    && !live.session.chars().any(char::is_control)
                    && hash(&live.head)
                    && graph(&live.roster),
                "invalid session hint"
            );
        }
        Ok(())
    }

    const fn fresh(&self, now_ms: u64) -> bool {
        self.issued_ms <= now_ms && now_ms < self.expires_ms
    }
}

/// A hint signed by the hosting node. The serial is a persisted monotone
/// counter per (document, host), independent of editor and batch versions.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedHint {
    hint: Hint,
    signature: String,
}

impl fmt::Debug for SignedHint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedHint").finish_non_exhaustive()
    }
}

impl SignedHint {
    /// Advertise the host's current revision or operation hash and an
    /// opaque, access-controlled roster pointer. No participant data.
    pub fn issue(
        key: &SigningKey,
        session: &Session,
        head: &str,
        roster: &str,
        serial: u64,
        issued_ms: u64,
        expires_ms: u64,
    ) -> Result<Self> {
        ensure!(
            session.host == key_hex(key.verifying_key().to_bytes())
                && graph(&session.doc)
                && (1..=512).contains(&session.session.len())
                && hash(head)
                && graph(roster),
            "session host or position mismatch"
        );
        let live = Live {
            session: session.session.clone(),
            head: head.to_owned(),
            roster: roster.to_owned(),
        };
        Self::sign(key, &session.doc, Some(live), serial, issued_ms, expires_ms)
    }

    /// An explicit host closure supersedes old heartbeats. A peer miss or
    /// an expired heartbeat alone never asserts that the session ended.
    pub fn close(
        key: &SigningKey,
        doc: &str,
        serial: u64,
        issued_ms: u64,
        expires_ms: u64,
    ) -> Result<Self> {
        Self::sign(key, doc, None, serial, issued_ms, expires_ms)
    }

    fn sign(
        key: &SigningKey,
        doc: &str,
        live: Option<Live>,
        serial: u64,
        issued_ms: u64,
        expires_ms: u64,
    ) -> Result<Self> {
        ensure!(graph(doc), "invalid descriptor");
        let hint = Hint {
            schema: SCHEMA.into(),
            doc: doc.to_owned(),
            host: key_hex(key.verifying_key().to_bytes()),
            serial,
            issued_ms,
            expires_ms,
            live,
        };
        hint.check()?;
        let signature = key.sign(&serde_json::to_vec(&hint)?);
        let signed = Self {
            hint,
            signature: URL_SAFE_NO_PAD.encode(signature.to_bytes()),
        };
        signed.wire()?;
        Ok(signed)
    }

    /// Exact private wire bytes. Do not share with an uncleared reader.
    pub fn wire(&self) -> Result<Vec<u8>> {
        let bytes = serde_json::to_vec(self)?;
        ensure!(bytes.len() <= MAX_HINT_BYTES, "directory hint too large");
        Ok(bytes)
    }

    fn parse(doc: &str, pin: [u8; 32], bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_HINT_BYTES && graph(doc),
            "directory input"
        );
        let signed: Self = serde_json::from_slice(bytes)?;
        signed.hint.check()?;
        ensure!(
            signed.hint.doc == doc && signed.hint.host == key_hex(pin) && signed.wire()? == bytes,
            "directory identity or encoding mismatch"
        );
        let raw = URL_SAFE_NO_PAD.decode(&signed.signature)?;
        let signature = Signature::from_bytes(raw.as_slice().try_into()?);
        VerifyingKey::from_bytes(&pin)?
            .verify_strict(&serde_json::to_vec(&signed.hint)?, &signature)?;
        Ok(signed)
    }
}

/// Current authority supplied by the host, independent of the hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Classification and session membership were independently verified.
    Member,
    /// Existence only, no roster or head.
    NotMember,
    /// Explicit withdrawal.
    Revoked,
}

/// Both existing carriers resolve to the same authenticated host key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrier {
    /// Use the host's configured authenticated origin.
    WebSocket,
    /// Match this key against the actual QUIC endpoint ID.
    Iroh,
}

/// Routing information only. Reauthorize the join and every protected read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Exact descriptor ID independently selected by the caller.
    pub doc: String,
    /// Configured transport.
    pub carrier: Carrier,
    /// Pinned host key.
    pub host: [u8; 32],
    /// Live session identifier.
    pub session: String,
    /// Matched hash, never a competing head selection.
    pub head: String,
    /// Scoped pointer, never an inline roster.
    pub roster: String,
}

/// Distinguish uncertainty, withdrawals and explicit absence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// No hint for this pinned pair on this replica.
    NotHeld,
    /// The pinned host explicitly closed the session.
    NoSession,
    /// A session exists, but membership or clearance is missing.
    NotMember,
    /// Current account or document permission was withdrawn.
    Revoked,
    /// The known host supplied no live session observation.
    HostUnreachable,
    /// Expired or different from a fresh independently verified observation.
    Stale,
    /// Two distinct signed records used the same serial.
    Conflict,
    /// Metadata agrees. Carries no grant.
    Found(Target),
}

struct Slot {
    signed: SignedHint,
    conflict: bool,
}

/// Bounded host-local directory. Keep the watermark beyond expiry until
/// every earlier heartbeat could no longer pass the maximum lease check.
#[derive(Default)]
pub struct Directory {
    entries: BTreeMap<(String, [u8; 32]), Slot>,
}

impl fmt::Debug for Directory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Directory")
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl Directory {
    /// Ingest bytes from either carrier. Exact repeats do not advance the
    /// slot. Conflicts require a new, higher signed serial before use.
    pub fn ingest(&mut self, doc: &str, pin: [u8; 32], bytes: &[u8], now_ms: u64) -> Result<bool> {
        let signed = SignedHint::parse(doc, pin, bytes)?;
        let next = &signed.hint;
        ensure!(next.fresh(now_ms), "stale directory hint");
        let key = (doc.to_owned(), pin);
        if let Some(slot) = self.entries.get_mut(&key) {
            let prior = &slot.signed.hint;
            if prior.serial == next.serial {
                if slot.signed.signature != signed.signature {
                    slot.conflict = true;
                }
                ensure!(!slot.conflict, "conflicting directory hint");
                return Ok(false);
            }
            ensure!(
                prior.serial < next.serial && prior.issued_ms <= next.issued_ms,
                "directory rollback"
            );
        } else {
            self.entries
                .retain(|_, slot| slot.signed.hint.issued_ms + MAX_LEASE_MS > now_ms);
            ensure!(self.entries.len() < MAX_ENTRIES, "directory full");
        }
        self.entries.insert(
            key,
            Slot {
                signed,
                conflict: false,
            },
        );
        Ok(true)
    }

    /// Supply a fresh observation from the authenticated pinned host,
    /// or None on host loss. Directory data cannot supply this observation.
    pub fn lookup(
        &self,
        doc: &str,
        pin: [u8; 32],
        observed: Option<(&str, &str)>,
        now_ms: u64,
        access: Access,
        carrier: Carrier,
    ) -> Lookup {
        if access == Access::Revoked {
            return Lookup::Revoked;
        }
        if !graph(doc) {
            return Lookup::NotHeld;
        }
        let Some(slot) = self.entries.get(&(doc.to_owned(), pin)) else {
            return Lookup::NotHeld;
        };
        if slot.conflict {
            return Lookup::Conflict;
        }
        let hint = &slot.signed.hint;
        if !hint.fresh(now_ms) {
            return Lookup::Stale;
        }
        let Some(live) = &hint.live else {
            return if observed.is_none() {
                Lookup::NoSession
            } else {
                Lookup::Stale
            };
        };
        if access == Access::NotMember {
            return Lookup::NotMember;
        }
        let Some((session, head)) = observed else {
            return Lookup::HostUnreachable;
        };
        if session != live.session || head != live.head {
            return Lookup::Stale;
        }
        Lookup::Found(Target {
            doc: hint.doc.clone(),
            carrier,
            host: pin,
            session: live.session.clone(),
            head: live.head.clone(),
            roster: live.roster.clone(),
        })
    }
}

/// An already scoped iroh-docs replica. The host opens this exact namespace
/// and pins its writer independently. Never expose the namespace ticket in
/// a hint or reuse a public tag namespace for restricted session metadata.
/// Serialize publication at the session host. Readers need read tickets only.
pub struct Replica<'a> {
    replica: &'a Doc,
    blobs: &'a Store,
    author: AuthorId,
}

impl fmt::Debug for Replica<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Replica").finish_non_exhaustive()
    }
}

fn slot(doc: &str, pin: [u8; 32]) -> Result<Vec<u8>> {
    ensure!(graph(doc), "expected a document ID");
    let name = format!("{SCHEMA}/{doc}/{}", key_hex(pin));
    Ok(iroh_blobs::Hash::new(name.as_bytes()).as_bytes().to_vec())
}

impl<'a> Replica<'a> {
    /// Bind to the host's existing iroh-docs and blob adapters.
    pub const fn new(replica: &'a Doc, blobs: &'a Store, author: AuthorId) -> Self {
        Self {
            replica,
            blobs,
            author,
        }
    }

    async fn load(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let query = Query::key_exact(key.to_vec());
        let Some(entry) = self.replica.get_one(query).await? else {
            return Ok(None);
        };
        let len = entry.content_len();
        ensure!(
            entry.key() == key
                && entry.author() == self.author
                && len > 0
                && usize::try_from(len)? <= MAX_HINT_BYTES,
            "wrong directory entry"
        );
        let hash = entry.content_hash();
        // The replica metadata can arrive before its blob, or lie about
        // its length. Consult the local blob store before allocating.
        let BlobStatus::Complete { size } = self.blobs.blobs().status(hash).await? else {
            bail!("directory content unavailable");
        };
        ensure!(size == len, "directory content size mismatch");
        let bytes = self.blobs.blobs().get_bytes(hash).await?;
        ensure!(
            bytes.len() == usize::try_from(size)? && iroh_blobs::Hash::new(&bytes) == hash,
            "directory content mismatch"
        );
        Ok(Some(bytes.to_vec()))
    }

    /// Publish a verified heartbeat or closure in the single latest-wins
    /// slot. Refuse rollback independent of the iroh-docs entry timestamp.
    pub async fn publish(
        &self,
        doc: &str,
        pin: [u8; 32],
        bytes: &[u8],
        now_ms: u64,
    ) -> Result<bool> {
        let next = SignedHint::parse(doc, pin, bytes)?;
        ensure!(next.hint.fresh(now_ms), "stale directory publication");
        let key = slot(doc, pin)?;
        timeout(IO_BOUND, async {
            if let Some(old) = self.load(&key).await? {
                if old == bytes {
                    return Ok(false);
                }
                let prior = SignedHint::parse(doc, pin, &old)?;
                ensure!(
                    prior.hint.serial < next.hint.serial
                        && prior.hint.issued_ms <= next.hint.issued_ms,
                    "directory conflict or rollback"
                );
            }
            self.replica
                .set_bytes(self.author, key, bytes.to_vec())
                .await?;
            Ok(true)
        })
        .await?
    }

    /// Read at most one local entry. A miss here is never global absence.
    /// Pass the returned bytes to [`Directory::ingest`] with a fresh trusted
    /// timestamp, just like a received WebSocket frame.
    pub async fn read(&self, doc: &str, pin: [u8; 32]) -> Result<Option<Vec<u8>>> {
        let key = slot(doc, pin)?;
        let wire = timeout(IO_BOUND, self.load(&key)).await??;
        if let Some(bytes) = &wire {
            SignedHint::parse(doc, pin, bytes)?;
        }
        Ok(wire)
    }
}

#[cfg(test)]
mod tests;
