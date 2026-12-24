//! Shape 2 LAN/P2P game tickets and bounded LAN discovery directory
//! (`#23029`, `IDEA-0455`).
//!
//! A [`Shape2Ticket`] binds a verifiable [`iroh_tickets::endpoint::EndpointTicket`]
//! together with game/world identity (`world_id`, `app_id`, `instance_id`),
//! hosting shape, validated self-hosted/community encrypted `home_relay_urls`,
//! direct LAN socket hints, content facts hash, path telemetry classification,
//! and an explicit TTL under a canonical Ed25519 signature with torsion-free
//! verifying-key enforcement.

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::{Signature, Signer as _, SigningKey};
use id_core::connectivity::{
    ConnectionPathKind, PathTelemetrySnapshot, PathTelemetryTracker, RelayUrlError,
    validate_relay_url,
};
use id_core::graph::journal_batch::validate_ed25519_public_key;
pub use iroh_tickets::endpoint::EndpointTicket;
use serde::{Deserialize, Serialize};

/// Encodes an [`iroh::EndpointAddr`] into its canonical
/// [`EndpointTicket`] string form.
#[must_use]
pub fn endpoint_ticket_for_addr(addr: iroh::EndpointAddr) -> String {
    EndpointTicket::new(addr).to_string()
}

/// Unique NUL-terminated signing domain tag for [`Shape2Ticket`].
pub const SHAPE2_TICKET_DOMAIN: &[u8] = b"developing-today/id/shape2-lan-ticket/v1\0";

/// Compact URI scheme prefix for serialized [`Shape2Ticket`] tokens.
pub const SHAPE2_TICKET_URI_PREFIX: &str = "id-ticket://v2/";

/// Default maximum number of live game advertisements retained by
/// [`LanGameDirectory`].
pub const DEFAULT_LAN_DIRECTORY_CAPACITY: usize = 256;

/// Fail-closed validation and decoding errors for [`Shape2Ticket`] and
/// [`LanGameDirectory`].
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LanTicketError {
    /// A required string field was empty or whitespace-only.
    #[error("ticket field `{field}` must not be empty")]
    EmptyField {
        /// Name of the missing field.
        field: &'static str,
    },
    /// The ticket TTL must be strictly positive.
    #[error("ticket ttl_ms must be greater than zero")]
    InvalidTtl,
    /// One of the custom relay URLs failed fail-closed validation.
    #[error(transparent)]
    InvalidRelayUrl(#[from] RelayUrlError),
    /// The embedded `iroh_tickets::endpoint::EndpointTicket` could not be parsed.
    #[error("invalid endpoint ticket: {0}")]
    InvalidEndpointTicket(String),
    /// The signer Ed25519 public key was non-canonical, weak, or had torsion.
    #[error("invalid or weak signer public key: {0}")]
    InvalidPublicKey(String),
    /// The Ed25519 signature failed strict verification.
    #[error("ticket Ed25519 signature verification failed")]
    InvalidSignature,
    /// The ticket expired at or before `now_ms`.
    #[error("ticket expired at {expires_at_ms} ms (now: {now_ms} ms)")]
    Expired {
        /// Caller-supplied current timestamp in milliseconds.
        now_ms: u64,
        /// Expiry timestamp (`issued_at_ms + ttl_ms`) in milliseconds.
        expires_at_ms: u64,
    },
    /// Compact URI did not start with [`SHAPE2_TICKET_URI_PREFIX`].
    #[error("ticket URI must start with `{SHAPE2_TICKET_URI_PREFIX}`")]
    InvalidUriPrefix,
    /// Base64url or binary postcard decoding failed.
    #[error("failed to decode ticket payload: {0}")]
    DecodeError(String),
    /// An unexpired entry already exists for `(world_id, instance_id)` under a
    /// different signer key.
    #[error("ticket signer mismatch for existing unexpired entry `{world_id}` / `{instance_id}`")]
    SignerMismatch {
        /// World identifier of the protected entry.
        world_id: String,
        /// Instance identifier of the protected entry.
        instance_id: String,
    },
    /// Presented ticket was issued earlier than an existing unexpired entry
    /// for the same `(world_id, instance_id)`.
    #[error(
        "stale ticket issued_at_ms {issued_at_ms} is older than existing {existing_issued_at_ms}"
    )]
    StaleTicket {
        /// Presented ticket issuance timestamp.
        issued_at_ms: u64,
        /// Existing unexpired entry issuance timestamp.
        existing_issued_at_ms: u64,
    },
}

mod sig_serde {
    use serde::{Deserializer, Serializer};

    pub(super) fn serialize<S>(bytes: &[u8; 64], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            serializer.serialize_str(&crate::hex::hex_encode(bytes))
        } else {
            serializer.serialize_bytes(bytes)
        }
    }

    pub(super) fn deserialize<'de, D>(deserializer: D) -> Result<[u8; 64], D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            let encoded: String = serde::Deserialize::deserialize(deserializer)?;
            crate::hex::hex_to_array::<64>(&encoded).ok_or_else(|| {
                serde::de::Error::custom("expected 128 hex chars for Ed25519 signature")
            })
        } else {
            let raw: Vec<u8> = serde::Deserialize::deserialize(deserializer)?;
            raw.try_into()
                .map_err(|_err| serde::de::Error::custom("expected 64 bytes for Ed25519 signature"))
        }
    }
}

/// Unsigned input fields used to mint a signed [`Shape2Ticket`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shape2TicketPayload {
    /// Serialized `iroh_tickets::endpoint::EndpointTicket`.
    pub endpoint_ticket: String,
    /// World identifier bound by this ticket.
    pub world_id: String,
    /// Packaged game or utility application identifier.
    pub app_id: String,
    /// Concrete instance identifier within the pool.
    pub instance_id: String,
    /// Hosting shape descriptor (e.g. `solo_lan`, `friend_ticket`, `community_hub`, `hosted_backstop`).
    pub hosting_shape: String,
    /// Validated encrypted home/community relay URLs (`https://` or loopback `http://`).
    pub home_relay_urls: Vec<String>,
    /// Direct LAN socket hints for low-latency local play.
    pub lan_addrs: Vec<SocketAddr>,
    /// BLAKE3 digest of the world/game facts snapshot.
    pub facts_hash: [u8; 32],
    /// Path classification observed when the ticket was minted.
    pub path_status: ConnectionPathKind,
    /// Ticket issuance timestamp in milliseconds.
    pub issued_at_ms: u64,
    /// Ticket validity duration in milliseconds (must be > 0).
    pub ttl_ms: u64,
}

/// Signed Shape 2 LAN/P2P connection ticket for discovering and joining a
/// hosted game or world over LAN direct sockets or encrypted custom relays.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shape2Ticket {
    /// Canonical string form of `iroh_tickets::endpoint::EndpointTicket`.
    pub endpoint_ticket: String,
    /// World identifier bound by this ticket.
    pub world_id: String,
    /// Game or utility application identifier.
    pub app_id: String,
    /// Instance identifier within the host/pool.
    pub instance_id: String,
    /// Hosting shape name (`solo_lan`, `friend_ticket`, `community_hub`, `hosted_backstop`).
    pub hosting_shape: String,
    /// Validated custom encrypted home/community relay URLs.
    pub home_relay_urls: Vec<String>,
    /// Local LAN direct socket addresses advertised as hints.
    pub lan_addrs: Vec<SocketAddr>,
    /// Content-addressed digest of world/app facts.
    pub facts_hash: [u8; 32],
    /// Active path classification when minted.
    pub path_status: ConnectionPathKind,
    /// Issuance timestamp in milliseconds.
    pub issued_at_ms: u64,
    /// Validity window in milliseconds.
    pub ttl_ms: u64,
    /// Canonical Ed25519 verifying key bytes of the ticket issuer.
    pub signer_key: [u8; 32],
    /// Strict Ed25519 signature over [`Self::canonical_signing_bytes`].
    #[serde(with = "sig_serde")]
    pub signature: [u8; 64],
}

fn push_len_prefixed(buf: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(bytes);
}

const fn path_kind_tag(kind: ConnectionPathKind) -> u8 {
    match kind {
        ConnectionPathKind::LanDirect => 0,
        ConnectionPathKind::WanDirectHolePunched => 1,
        ConnectionPathKind::EncryptedRelay => 2,
    }
}

impl Shape2Ticket {
    /// Signs a [`Shape2TicketPayload`] with `signing_key` after validating all
    /// fields fail-closed.
    pub fn sign(
        payload: Shape2TicketPayload,
        signing_key: &SigningKey,
    ) -> Result<Self, LanTicketError> {
        let signer_key = signing_key.verifying_key().to_bytes();
        let mut ticket = Self {
            endpoint_ticket: payload.endpoint_ticket,
            world_id: payload.world_id,
            app_id: payload.app_id,
            instance_id: payload.instance_id,
            hosting_shape: payload.hosting_shape,
            home_relay_urls: payload.home_relay_urls,
            lan_addrs: payload.lan_addrs,
            facts_hash: payload.facts_hash,
            path_status: payload.path_status,
            issued_at_ms: payload.issued_at_ms,
            ttl_ms: payload.ttl_ms,
            signer_key,
            signature: [0u8; 64],
        };
        ticket.validate_fields()?;
        let msg = ticket.canonical_signing_bytes();
        ticket.signature = signing_key.sign(&msg).to_bytes();
        // Verify our own output to guarantee canonical key and signature invariants.
        let _ = ticket.verify(None)?;
        Ok(ticket)
    }

    /// Expiry timestamp (`issued_at_ms + ttl_ms`, saturating on overflow).
    #[must_use]
    pub const fn expires_at_ms(&self) -> u64 {
        self.issued_at_ms.saturating_add(self.ttl_ms)
    }

    /// Returns `true` if `now_ms` is at or past [`Self::expires_at_ms`].
    #[must_use]
    pub const fn is_expired(&self, now_ms: u64) -> bool {
        now_ms >= self.expires_at_ms()
    }

    /// Deterministic big-endian length-prefixed signing payload prefixed with
    /// [`SHAPE2_TICKET_DOMAIN`].
    #[must_use]
    pub fn canonical_signing_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(SHAPE2_TICKET_DOMAIN);
        push_len_prefixed(&mut out, self.endpoint_ticket.as_bytes());
        push_len_prefixed(&mut out, self.world_id.as_bytes());
        push_len_prefixed(&mut out, self.app_id.as_bytes());
        push_len_prefixed(&mut out, self.instance_id.as_bytes());
        push_len_prefixed(&mut out, self.hosting_shape.as_bytes());

        let relay_count = u32::try_from(self.home_relay_urls.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&relay_count.to_be_bytes());
        for relay in &self.home_relay_urls {
            push_len_prefixed(&mut out, relay.as_bytes());
        }

        let lan_count = u32::try_from(self.lan_addrs.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&lan_count.to_be_bytes());
        for addr in &self.lan_addrs {
            match addr.ip() {
                IpAddr::V4(v4) => {
                    out.push(4);
                    out.extend_from_slice(&v4.octets());
                }
                IpAddr::V6(v6) => {
                    out.push(6);
                    out.extend_from_slice(&v6.octets());
                }
            }
            out.extend_from_slice(&addr.port().to_be_bytes());
        }

        out.extend_from_slice(&self.facts_hash);
        out.push(path_kind_tag(self.path_status));
        out.extend_from_slice(&self.issued_at_ms.to_be_bytes());
        out.extend_from_slice(&self.ttl_ms.to_be_bytes());
        out.extend_from_slice(&self.signer_key);
        out
    }

    fn validate_fields(&self) -> Result<EndpointTicket, LanTicketError> {
        for (field, value) in [
            ("endpoint_ticket", self.endpoint_ticket.as_str()),
            ("world_id", self.world_id.as_str()),
            ("app_id", self.app_id.as_str()),
            ("instance_id", self.instance_id.as_str()),
            ("hosting_shape", self.hosting_shape.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(LanTicketError::EmptyField { field });
            }
        }
        if self.ttl_ms == 0 {
            return Err(LanTicketError::InvalidTtl);
        }
        let parsed_endpoint = EndpointTicket::from_str(&self.endpoint_ticket)
            .map_err(|err| LanTicketError::InvalidEndpointTicket(err.to_string()))?;
        for relay in &self.home_relay_urls {
            let _ = validate_relay_url(relay)?;
        }
        Ok(parsed_endpoint)
    }

    /// Verifies ticket fields, relay URLs, torsion-free canonical Ed25519
    /// public key, strict signature, and optional `now_ms` expiry check.
    pub fn verify(&self, now_ms: Option<u64>) -> Result<EndpointTicket, LanTicketError> {
        let parsed_endpoint = self.validate_fields()?;
        let vk = validate_ed25519_public_key(&self.signer_key, "signer_key")
            .map_err(|err| LanTicketError::InvalidPublicKey(err.to_string()))?;
        let sig = Signature::from_bytes(&self.signature);
        let msg = self.canonical_signing_bytes();
        vk.verify_strict(&msg, &sig)
            .map_err(|_err| LanTicketError::InvalidSignature)?;
        if let Some(now) = now_ms
            && self.is_expired(now)
        {
            return Err(LanTicketError::Expired {
                now_ms: now,
                expires_at_ms: self.expires_at_ms(),
            });
        }
        Ok(parsed_endpoint)
    }

    /// Encodes this ticket as a compact `id-ticket://v2/<base64url-nopad>` URI.
    pub fn to_uri(&self) -> Result<String, LanTicketError> {
        let _ = self.verify(None)?;
        let bytes = postcard::to_allocvec(self)
            .map_err(|err| LanTicketError::DecodeError(err.to_string()))?;
        Ok(format!(
            "{SHAPE2_TICKET_URI_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(bytes)
        ))
    }

    /// Decodes a compact `id-ticket://v2/...` URI and verifies its signature,
    /// relay URLs, embedded endpoint ticket, and optional TTL fail-closed.
    pub fn from_uri(uri: &str, now_ms: Option<u64>) -> Result<Self, LanTicketError> {
        let encoded = uri
            .trim()
            .strip_prefix(SHAPE2_TICKET_URI_PREFIX)
            .ok_or(LanTicketError::InvalidUriPrefix)?;
        let raw = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|err| LanTicketError::DecodeError(err.to_string()))?;
        let (ticket, trailing): (Self, &[u8]) = postcard::take_from_bytes(&raw)
            .map_err(|err| LanTicketError::DecodeError(err.to_string()))?;
        if !trailing.is_empty() {
            return Err(LanTicketError::DecodeError(format!(
                "unexpected {} trailing byte(s) in ticket URI",
                trailing.len()
            )));
        }
        let _ = ticket.verify(now_ms)?;
        Ok(ticket)
    }
}

/// One verified LAN game advertisement stored in [`LanGameDirectory`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanGameEntry {
    /// Verified signed Shape 2 ticket (never mutated in place).
    pub ticket: Shape2Ticket,
    /// Human-readable game or world title.
    pub title: String,
    /// Current player occupancy.
    pub occupancy: u32,
    /// Maximum players supported by this instance.
    pub max_players: u32,
    /// Timestamp when this entry was last observed/refreshed in milliseconds.
    pub last_seen_ms: u64,
    /// Most recently observed live connection path classification.
    pub observed_path: ConnectionPathKind,
    /// Live path upgrade/fallback telemetry snapshot for this instance.
    pub telemetry: PathTelemetrySnapshot,
}

/// Bounded, TTL-evicting LAN game advertisement directory fed by mDNS beacons
/// or direct Shape 2 ticket exchanges.
///
/// Every inserted ticket is cryptographically verified fail-closed before
/// admission.
#[derive(Clone, Debug)]
pub struct LanGameDirectory {
    max_entries: usize,
    entries: BTreeMap<(String, String), LanGameEntry>,
    trackers: BTreeMap<(String, String), PathTelemetryTracker>,
}

impl Default for LanGameDirectory {
    fn default() -> Self {
        Self::new(DEFAULT_LAN_DIRECTORY_CAPACITY)
    }
}

impl LanGameDirectory {
    /// Creates an empty directory bounded to at most `max_entries` (clamped >= 1).
    #[must_use]
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            entries: BTreeMap::new(),
            trackers: BTreeMap::new(),
        }
    }

    /// Configured entry capacity.
    #[must_use]
    pub const fn max_entries(&self) -> usize {
        self.max_entries
    }

    /// Number of currently stored entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when the directory has no entries.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Removes all entries whose ticket has expired at or before `now_ms`.
    pub fn evict_expired(&mut self, now_ms: u64) -> usize {
        let expired_keys: Vec<(String, String)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.ticket.is_expired(now_ms))
            .map(|(key, _)| key.clone())
            .collect();
        for key in &expired_keys {
            self.entries.remove(key);
            self.trackers.remove(key);
        }
        expired_keys.len()
    }

    /// Verifies and inserts or updates a LAN game entry keyed by
    /// `(world_id, instance_id)`.
    pub fn upsert_ticket(
        &mut self,
        ticket: Shape2Ticket,
        title: impl Into<String>,
        occupancy: u32,
        max_players: u32,
        now_ms: u64,
    ) -> Result<(), LanTicketError> {
        let _ = ticket.verify(Some(now_ms))?;
        let _ = self.evict_expired(now_ms);

        let key = (ticket.world_id.clone(), ticket.instance_id.clone());
        if let Some(existing) = self.entries.get(&key) {
            if existing.ticket.signer_key != ticket.signer_key {
                return Err(LanTicketError::SignerMismatch {
                    world_id: key.0,
                    instance_id: key.1,
                });
            }
            if ticket.issued_at_ms < existing.ticket.issued_at_ms {
                return Err(LanTicketError::StaleTicket {
                    issued_at_ms: ticket.issued_at_ms,
                    existing_issued_at_ms: existing.ticket.issued_at_ms,
                });
            }
        }
        if !self.entries.contains_key(&key)
            && self.entries.len() >= self.max_entries
            && let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_seen_ms)
                .map(|(k, _)| k.clone())
        {
            self.entries.remove(&oldest_key);
            self.trackers.remove(&oldest_key);
        }

        let tracker = self.trackers.entry(key.clone()).or_default();
        let remote_hint = ticket
            .lan_addrs
            .first()
            .map(ToString::to_string)
            .or_else(|| ticket.home_relay_urls.first().cloned());
        let _ = tracker.observe_path(ticket.path_status, None, remote_hint, now_ms);
        let observed_path = tracker.current_path().unwrap_or(ticket.path_status);
        let telemetry = tracker.snapshot();

        self.entries.insert(
            key,
            LanGameEntry {
                ticket,
                title: title.into(),
                occupancy,
                max_players,
                last_seen_ms: now_ms,
                observed_path,
                telemetry,
            },
        );
        Ok(())
    }

    /// Looks up a single entry by `(world_id, instance_id)`.
    #[must_use]
    pub fn get(&self, world_id: &str, instance_id: &str) -> Option<&LanGameEntry> {
        self.entries
            .get(&(world_id.to_owned(), instance_id.to_owned()))
    }

    /// Returns all entries matching `world_id`.
    #[must_use]
    pub fn find_by_world(&self, world_id: &str) -> Vec<&LanGameEntry> {
        self.entries
            .values()
            .filter(|entry| entry.ticket.world_id == world_id)
            .collect()
    }

    /// Returns all entries matching `app_id`.
    #[must_use]
    pub fn find_by_app(&self, app_id: &str) -> Vec<&LanGameEntry> {
        self.entries
            .values()
            .filter(|entry| entry.ticket.app_id == app_id)
            .collect()
    }

    /// Returns all entries currently in the directory.
    #[must_use]
    pub fn list(&self) -> Vec<&LanGameEntry> {
        self.entries.values().collect()
    }

    /// Removes an entry by `(world_id, instance_id)`.
    pub fn remove(&mut self, world_id: &str, instance_id: &str) -> Option<LanGameEntry> {
        let key = (world_id.to_owned(), instance_id.to_owned());
        self.trackers.remove(&key);
        self.entries.remove(&key)
    }

    /// Records a live path upgrade or fallback for an existing entry without
    /// mutating the entry's signed [`Shape2Ticket`].
    ///
    /// Expired ticket entries fail closed: both the entry and its path tracker
    /// are evicted and `false` is returned so path-upgrade telemetry cannot
    /// refresh `last_seen_ms` or keep an expired ticket alive in the directory.
    pub fn record_path_upgrade(
        &mut self,
        world_id: &str,
        instance_id: &str,
        new_path: ConnectionPathKind,
        rtt_ms: Option<u64>,
        remote_addr: Option<String>,
        now_ms: u64,
    ) -> bool {
        let key = (world_id.to_owned(), instance_id.to_owned());
        if self
            .entries
            .get(&key)
            .is_some_and(|entry| entry.ticket.is_expired(now_ms))
        {
            self.trackers.remove(&key);
            self.entries.remove(&key);
            return false;
        }
        let Some(entry) = self.entries.get_mut(&key) else {
            return false;
        };
        let tracker = self.trackers.entry(key).or_default();
        let _ = tracker.observe_path(new_path, rtt_ms, remote_addr, now_ms);
        entry.observed_path = new_path;
        entry.last_seen_ms = now_ms;
        entry.telemetry = tracker.snapshot();
        true
    }
}

#[cfg(test)]
mod tests;
