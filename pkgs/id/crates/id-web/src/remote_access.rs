//! Credentialed remote access for the loopback-only routes (#21543,
//! IDEA-0588).
//!
//! Adapted from PR #26353 (`fb890068f12c6415523c630aa9875aad9a525441`,
//! Felix lane `1510-A`) and hardened for handler wiring:
//! - Rejects inverted or zero-duration windows (`expires_at <= issued_at`).
//! - Validates `key_id` against empty strings, oversize values, whitespace,
//!   and control characters (including `\n` and `\r`) so canonical message
//!   framing cannot be injected.
//! - Adds a bounded, thread-safe TTL `(key_id, nonce)` [`ReplayCache`]
//!   that fails closed on replay and on cache saturation after pruning
//!   expired entries; entries are recorded only after signature verification
//!   succeeds so unauthenticated callers cannot exhaust cache capacity.
//! - Defines the dedicated [`REMOTE_PROOF_HEADER`] (`x-id-remote-proof`)
//!   header and wire encoder/decoder so remote proofs never collide with
//!   `WebSecurity::token` (`Authorization: Bearer`).
//!
//! ## Security model (`v1` coarse-scope bearer proofs)
//!
//! `id/remote-access/v1` proofs are coarse-scope bearer credentials: their
//! signed [`RemoteProof::canonical_message`] does **not** bind the HTTP
//! method, URI path/query, request body digest, or `Host` header. Because
//! `id serve` speaks plain HTTP without native TLS, any non-loopback
//! production deployment **must** terminate TLS/mTLS in front of the server;
//! otherwise an on-path attacker could intercept a `Runs`-scoped proof sent
//! for `GET /v1/apps/*/manifest` and race it onto `POST /v1/runs`. Per-request
//! HTTP binding (`v2` proof format) is tracked on `#21543`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Mutex;

use base64::Engine as _;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Domain separator for the canonical proof message, versioned so a
/// future proof format cannot be confused with this one.
pub const PROOF_DOMAIN: &str = "id/remote-access/v1";

/// Dedicated HTTP request header carrying a base64url-encoded JSON
/// [`RemoteProof`]. Kept distinct from `Authorization: Bearer` so it never
/// collides with `WebSecurity::token`.
pub const REMOTE_PROOF_HEADER: &str = "x-id-remote-proof";

/// Maximum accepted length of the encoded [`REMOTE_PROOF_HEADER`] value.
pub const MAX_PROOF_HEADER_BYTES: usize = 4096;

/// Maximum accepted length of a [`RemoteProof::key_id`] in bytes.
pub const MAX_KEY_ID_BYTES: usize = 64;

/// Default capacity of the bounded `(key_id, nonce)` replay cache.
pub const DEFAULT_REPLAY_CAPACITY: usize = 4096;

/// How far ahead of the gate's clock a proof's issue time may be
/// before it counts as not yet valid.
pub const MAX_CLOCK_SKEW_SECS: u64 = 60;

/// Hard upper bound on accepted proof TTL (`expires_at - issued_at`, in
/// seconds) regardless of policy configuration, ensuring replay-cache entries
/// always expire in bounded time.
pub const MAX_ALLOWED_PROOF_TTL_SECS: u64 = 3_600;

/// One route family a remote credential can be scoped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RemoteScope {
    /// `POST /v1/runs` and app-manifest/presentation reads.
    Runs,
    /// `/v1/sessions/*` (create, events, input, socket).
    Sessions,
}

impl RemoteScope {
    /// The wire name of this scope, as it appears in proof messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Runs => "runs",
            Self::Sessions => "sessions",
        }
    }

    /// Parse a wire scope name; anything else is not a scope.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "runs" => Some(Self::Runs),
            "sessions" => Some(Self::Sessions),
            _ => None,
        }
    }
}

impl fmt::Display for RemoteScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Whether `key_id` is safe for canonical newline-delimited framing:
/// non-empty, at most [`MAX_KEY_ID_BYTES`], and printable non-whitespace ASCII.
#[must_use]
pub fn valid_key_id(key_id: &str) -> bool {
    !key_id.is_empty()
        && key_id.len() <= MAX_KEY_ID_BYTES
        && key_id.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// One key an operator trusts for remote access, and the most it may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyKey {
    /// The Ed25519 verifying key proofs under this entry must match.
    pub verifying_key: [u8; 32],
    /// The scopes proofs under this key may claim, at most.
    pub scopes: BTreeSet<RemoteScope>,
    /// Unix seconds after which this key stops working (`None` = no expiry).
    pub expires_at: Option<u64>,
}

impl PolicyKey {
    /// Returns `true` when this key has an expiry timestamp and is expired at `now`.
    #[must_use]
    pub const fn is_expired_at(&self, now: u64) -> bool {
        match self.expires_at {
            Some(exp) => now >= exp,
            None => false,
        }
    }

    /// Returns `true` when this key grants `scope`.
    #[must_use]
    pub fn grants(&self, scope: RemoteScope) -> bool {
        self.scopes.contains(&scope)
    }
}

/// The operator-configured remote-access policy. Its absence (`None`) is
/// the fail-closed default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteAccessPolicy {
    /// Trusted keys by the id a proof names.
    pub keys: BTreeMap<String, PolicyKey>,
    /// Longest accepted proof window (`expires_at - issued_at`, in seconds).
    /// Values above [`MAX_ALLOWED_PROOF_TTL_SECS`] are clamped down to it; `0`
    /// rejects every remote proof.
    pub max_proof_ttl_secs: u64,
}

impl RemoteAccessPolicy {
    /// Effective maximum proof TTL in seconds, clamped to [`MAX_ALLOWED_PROOF_TTL_SECS`].
    #[must_use]
    pub const fn effective_max_ttl_secs(&self) -> u64 {
        if self.max_proof_ttl_secs > MAX_ALLOWED_PROOF_TTL_SECS {
            MAX_ALLOWED_PROOF_TTL_SECS
        } else {
            self.max_proof_ttl_secs
        }
    }

    /// Returns the number of configured trusted keys.
    #[must_use]
    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// Returns `true` when a key with `key_id` is configured in this policy.
    #[must_use]
    pub fn has_key(&self, key_id: &str) -> bool {
        self.keys.contains_key(key_id)
    }
}

/// A presented remote-access proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteProof {
    /// The policy key id this proof claims.
    pub key_id: String,
    /// The scopes this proof asks the gate to honour.
    pub scopes: BTreeSet<RemoteScope>,
    /// Caller-chosen nonce, bound into the signature and replay cache.
    pub nonce: [u8; 16],
    /// Unix seconds the proof was issued at.
    pub issued_at: u64,
    /// Unix seconds the proof stops being usable (must be > `issued_at`).
    pub expires_at: u64,
    /// Ed25519 signature over [`RemoteProof::canonical_message`].
    pub signature: [u8; 64],
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireProof {
    key_id: String,
    scopes: Vec<String>,
    nonce: String,
    issued_at: u64,
    expires_at: u64,
    signature: String,
}

impl RemoteProof {
    /// The exact bytes the signature covers: domain, key id, sorted scope
    /// names, lowercase hex nonce, issue time, and expiry time, one per line.
    #[must_use]
    pub fn canonical_message(&self) -> Vec<u8> {
        let scopes = self
            .scopes
            .iter()
            .map(|scope| scope.name())
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{PROOF_DOMAIN}\n{}\n{scopes}\n{}\n{}\n{}",
            self.key_id,
            hex_encode(&self.nonce),
            self.issued_at,
            self.expires_at
        )
        .into_bytes()
    }

    /// Mint a proof under `signing_key`.
    #[must_use]
    pub fn sign(
        signing_key: &SigningKey,
        key_id: String,
        scopes: BTreeSet<RemoteScope>,
        nonce: [u8; 16],
        issued_at: u64,
        expires_at: u64,
    ) -> Self {
        let mut proof = Self {
            key_id,
            scopes,
            nonce,
            issued_at,
            expires_at,
            signature: [0u8; 64],
        };
        proof.signature = signing_key.sign(&proof.canonical_message()).to_bytes();
        proof
    }

    /// Encode this proof for the [`REMOTE_PROOF_HEADER`] header value
    /// (base64url without padding over compact JSON).
    #[must_use]
    pub fn encode_header(&self) -> Option<String> {
        let wire = WireProof {
            key_id: self.key_id.clone(),
            scopes: self.scopes.iter().map(|s| s.name().to_owned()).collect(),
            nonce: hex_encode(&self.nonce),
            issued_at: self.issued_at,
            expires_at: self.expires_at,
            signature: hex_encode(&self.signature),
        };
        let json = serde_json::to_vec(&wire).ok()?;
        let encoded = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json);
        (encoded.len() <= MAX_PROOF_HEADER_BYTES).then_some(encoded)
    }

    /// Decode a [`REMOTE_PROOF_HEADER`] value strictly, rejecting oversize
    /// values, invalid base64, duplicate JSON keys, unknown fields, unknown
    /// or duplicate scopes, invalid `key_id`, and non-lowercase/wrong-length hex.
    #[must_use]
    pub fn decode_header(raw: &str) -> Option<Self> {
        if raw.is_empty() || raw.len() > MAX_PROOF_HEADER_BYTES {
            return None;
        }
        let json = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(raw)
            .ok()?;
        let wire: WireProof =
            id_core::json_unique::from_slice_without_duplicate_keys(&json).ok()?;
        if !valid_key_id(&wire.key_id) {
            return None;
        }
        let mut scopes = BTreeSet::new();
        for name in wire.scopes {
            let scope = RemoteScope::parse(&name)?;
            if !scopes.insert(scope) {
                return None;
            }
        }
        let nonce_vec = decode_hex_lower(&wire.nonce, 16)?;
        let sig_vec = decode_hex_lower(&wire.signature, 64)?;
        let nonce: [u8; 16] = nonce_vec.try_into().ok()?;
        let signature: [u8; 64] = sig_vec.try_into().ok()?;
        Some(Self {
            key_id: wire.key_id,
            scopes,
            nonce,
            issued_at: wire.issued_at,
            expires_at: wire.expires_at,
            signature,
        })
    }
}

/// Bounded, thread-safe TTL cache of recently accepted `(key_id, nonce)` pairs.
///
/// Enforces both a global capacity and a per-`key_id` quota so one valid
/// low-privilege key cannot starve other keys. Fails closed both on replay and
/// when capacity remains full after pruning expired entries.
#[derive(Debug)]
pub struct ReplayCache {
    max_entries: usize,
    max_entries_per_key: usize,
    seen: Mutex<BTreeMap<(String, [u8; 16]), u64>>,
}

impl Default for ReplayCache {
    fn default() -> Self {
        Self::new(DEFAULT_REPLAY_CAPACITY)
    }
}

impl ReplayCache {
    /// Default per-`key_id` quota for a replay cache of `max_entries`.
    ///
    /// Keeps `max_entries <= 1` fail-closed at `max_entries`, and otherwise
    /// caps any single key at `max_entries / 4` (clamped to `1..=256`).
    #[must_use]
    pub const fn default_per_key_quota(max_entries: usize) -> usize {
        if max_entries <= 1 {
            max_entries
        } else {
            let q = max_entries / 4;
            let floor = if q == 0 { 1 } else { q };
            if floor > 256 { 256 } else { floor }
        }
    }

    /// Create a replay cache holding at most `max_entries` live nonces, with
    /// per-key quota [`Self::default_per_key_quota`].
    #[must_use]
    pub const fn new(max_entries: usize) -> Self {
        Self::with_per_key_limit(max_entries, Self::default_per_key_quota(max_entries))
    }

    /// Create a replay cache with an explicit per-`key_id` quota (clamped to
    /// `max_entries`).
    #[must_use]
    pub const fn with_per_key_limit(max_entries: usize, max_entries_per_key: usize) -> Self {
        let clamped = if max_entries_per_key > max_entries {
            max_entries
        } else {
            max_entries_per_key
        };
        Self {
            max_entries,
            max_entries_per_key: clamped,
            seen: Mutex::new(BTreeMap::new()),
        }
    }

    /// Prune expired entries, reject already-seen `(key_id, nonce)` pairs,
    /// enforce per-key and global capacity quotas, and record fresh entries
    /// until `expires_at`. Fails closed if the mutex is poisoned or a quota is
    /// reached after pruning.
    pub fn check_and_record(
        &self,
        key_id: &str,
        nonce: [u8; 16],
        expires_at: u64,
        now: u64,
    ) -> Result<(), RemoteDeny> {
        let Ok(mut seen) = self.seen.lock() else {
            return Err(RemoteDeny::ReplayCacheFull);
        };
        seen.retain(|_, expiry| *expiry > now);
        let key = (key_id.to_owned(), nonce);
        if seen.contains_key(&key) {
            return Err(RemoteDeny::ReplayedProof);
        }
        if seen.len() >= self.max_entries {
            return Err(RemoteDeny::ReplayCacheFull);
        }
        let key_start = (key_id.to_owned(), [0_u8; 16]);
        let key_end = (key_id.to_owned(), [0xff_u8; 16]);
        let key_count = seen.range(key_start..=key_end).count();
        if key_count >= self.max_entries_per_key {
            return Err(RemoteDeny::ReplayCacheFull);
        }
        seen.insert(key, expires_at);
        Ok(())
    }

    /// Returns the configured global maximum entry capacity.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.max_entries
    }

    /// Returns the configured per-`key_id` maximum entry quota.
    #[must_use]
    pub const fn per_key_limit(&self) -> usize {
        self.max_entries_per_key
    }

    /// Returns the count of currently live (non-expired at `now`) entries without mutating the cache.
    ///
    /// Returns `0` if the internal mutex is poisoned.
    #[must_use]
    pub fn live_count(&self, now: u64) -> usize {
        self.seen.lock().map_or(0, |seen| {
            seen.values().filter(|&&expiry| expiry > now).count()
        })
    }
}

/// Why a remote request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteDeny {
    /// No policy is configured on this host (the shipped default).
    NoPolicyConfigured,
    /// A policy exists but the request presented no proof.
    NoProofPresented,
    /// The encoded proof header could not be parsed strictly.
    MalformedProof,
    /// The proof's `key_id` is empty, oversize, or contains disallowed characters.
    InvalidKeyId,
    /// The proof names a key the policy does not hold.
    UnknownKey,
    /// The policy key itself has expired.
    KeyExpired,
    /// The proof's window is inverted or zero-duration (`expires_at <= issued_at`).
    InvalidWindow,
    /// The proof's window is already over.
    ProofExpired,
    /// The proof's window has not started (beyond the skew allowance).
    ProofNotYetValid,
    /// The proof's window is longer than the policy accepts.
    ProofWindowTooLong,
    /// The proof claims a scope its key is not granted.
    ScopeNotGranted,
    /// The proof does not cover the scope this route requires.
    RequiredScopeMissing,
    /// The signature does not verify under the named key.
    BadSignature,
    /// A valid proof with the same `(key_id, nonce)` was already accepted.
    ReplayedProof,
    /// The replay cache is saturated after pruning expired entries (fail-closed).
    ReplayCacheFull,
}

impl RemoteDeny {
    /// Stable short machine-readable reason code.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoPolicyConfigured => "no_policy_configured",
            Self::NoProofPresented => "no_proof_presented",
            Self::MalformedProof => "malformed_proof",
            Self::InvalidKeyId => "invalid_key_id",
            Self::UnknownKey => "unknown_key",
            Self::KeyExpired => "key_expired",
            Self::InvalidWindow => "invalid_window",
            Self::ProofExpired => "proof_expired",
            Self::ProofNotYetValid => "proof_not_yet_valid",
            Self::ProofWindowTooLong => "proof_window_too_long",
            Self::ScopeNotGranted => "scope_not_granted",
            Self::RequiredScopeMissing => "required_scope_missing",
            Self::BadSignature => "bad_signature",
            Self::ReplayedProof => "replayed_proof",
            Self::ReplayCacheFull => "replay_cache_full",
        }
    }
}

impl fmt::Display for RemoteDeny {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for RemoteDeny {}

/// The gate's answer for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateDecision {
    /// A local request: loopback peer, no forwarding headers.
    Local,
    /// A remote request admitted under `key_id`'s proof.
    Remote {
        /// The policy key the proof verified under.
        key_id: String,
    },
    /// Refused, with the reason.
    Denied(RemoteDeny),
}

impl GateDecision {
    /// Returns `true` when the request is admitted (either locally or with a verified remote proof).
    #[must_use]
    pub const fn is_allowed(&self) -> bool {
        !matches!(self, Self::Denied(_))
    }

    /// Returns `true` when the request was admitted as a local loopback request.
    #[must_use]
    pub const fn is_local(&self) -> bool {
        matches!(self, Self::Local)
    }

    /// Returns the verified remote `key_id` when admitted via a remote proof.
    #[must_use]
    pub fn remote_key_id(&self) -> Option<&str> {
        match self {
            Self::Remote { key_id } => Some(key_id.as_str()),
            Self::Local | Self::Denied(_) => None,
        }
    }

    /// Returns the denial reason when this decision is [`Self::Denied`].
    #[must_use]
    pub const fn denied_reason(&self) -> Option<RemoteDeny> {
        match self {
            Self::Denied(reason) => Some(*reason),
            Self::Local | Self::Remote { .. } => None,
        }
    }
}

/// Pure decision helper without replay tracking (equivalent to
/// `gate_with_replay(..., None)`).
#[must_use]
pub fn gate(
    peer_is_loopback: bool,
    forwarded: bool,
    policy: Option<&RemoteAccessPolicy>,
    proof: Option<&RemoteProof>,
    required: RemoteScope,
    now: u64,
) -> GateDecision {
    gate_with_replay(
        peer_is_loopback,
        forwarded,
        policy,
        proof,
        required,
        now,
        None,
    )
}

/// Decide one request against the loopback rule and, for non-local requests,
/// the remote-access policy and optional [`ReplayCache`].
///
/// The replay cache is checked and updated only *after* Ed25519 signature
/// verification succeeds so unauthenticated traffic cannot pollute it.
#[must_use]
pub fn gate_with_replay(
    peer_is_loopback: bool,
    forwarded: bool,
    policy: Option<&RemoteAccessPolicy>,
    proof: Option<&RemoteProof>,
    required: RemoteScope,
    now: u64,
    replay_cache: Option<&ReplayCache>,
) -> GateDecision {
    if peer_is_loopback && !forwarded {
        return GateDecision::Local;
    }
    let Some(policy) = policy else {
        return GateDecision::Denied(RemoteDeny::NoPolicyConfigured);
    };
    let Some(proof) = proof else {
        return GateDecision::Denied(RemoteDeny::NoProofPresented);
    };
    if !valid_key_id(&proof.key_id) {
        return GateDecision::Denied(RemoteDeny::InvalidKeyId);
    }
    let Some(key) = policy.keys.get(&proof.key_id) else {
        return GateDecision::Denied(RemoteDeny::UnknownKey);
    };
    if key.expires_at.is_some_and(|expiry| now >= expiry) {
        return GateDecision::Denied(RemoteDeny::KeyExpired);
    }
    if proof.expires_at <= proof.issued_at {
        return GateDecision::Denied(RemoteDeny::InvalidWindow);
    }
    if now >= proof.expires_at {
        return GateDecision::Denied(RemoteDeny::ProofExpired);
    }
    if proof.issued_at > now.saturating_add(MAX_CLOCK_SKEW_SECS) {
        return GateDecision::Denied(RemoteDeny::ProofNotYetValid);
    }
    let max_ttl = policy.max_proof_ttl_secs.min(MAX_ALLOWED_PROOF_TTL_SECS);
    if max_ttl == 0 || proof.expires_at.saturating_sub(proof.issued_at) > max_ttl {
        return GateDecision::Denied(RemoteDeny::ProofWindowTooLong);
    }
    if !proof.scopes.is_subset(&key.scopes) {
        return GateDecision::Denied(RemoteDeny::ScopeNotGranted);
    }
    if !proof.scopes.contains(&required) {
        return GateDecision::Denied(RemoteDeny::RequiredScopeMissing);
    }
    let Ok(verifying_key) = VerifyingKey::from_bytes(&key.verifying_key) else {
        return GateDecision::Denied(RemoteDeny::BadSignature);
    };
    let signature = Signature::from_bytes(&proof.signature);
    if verifying_key
        .verify_strict(&proof.canonical_message(), &signature)
        .is_err()
    {
        return GateDecision::Denied(RemoteDeny::BadSignature);
    }
    if let Some(cache) = replay_cache
        && let Err(deny) = cache.check_and_record(&proof.key_id, proof.nonce, proof.expires_at, now)
    {
        return GateDecision::Denied(deny);
    }
    GateDecision::Remote {
        key_id: proof.key_id.clone(),
    }
}

/// Lowercase hex encoding for nonce/signature fields.
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Strict lowercase hex decoder checking exact byte length.
fn decode_hex_lower(text: &str, expected_bytes: usize) -> Option<Vec<u8>> {
    if text.len() != expected_bytes * 2 {
        return None;
    }
    let mut out = Vec::with_capacity(expected_bytes);
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = from_lower_hex(bytes[i])?;
        let lo = from_lower_hex(bytes[i + 1])?;
        out.push((hi << 4) | lo);
        i += 2;
    }
    Some(out)
}

const fn from_lower_hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn key_pair(seed: u8) -> (SigningKey, [u8; 32]) {
        let signing = SigningKey::from_bytes(&[seed; 32]);
        let verifying = signing.verifying_key().to_bytes();
        (signing, verifying)
    }

    fn policy(verifying: [u8; 32], scopes: BTreeSet<RemoteScope>) -> RemoteAccessPolicy {
        RemoteAccessPolicy {
            keys: BTreeMap::from([(
                "ops".to_string(),
                PolicyKey {
                    verifying_key: verifying,
                    scopes,
                    expires_at: None,
                },
            )]),
            max_proof_ttl_secs: 300,
        }
    }

    fn both_scopes() -> BTreeSet<RemoteScope> {
        BTreeSet::from([RemoteScope::Runs, RemoteScope::Sessions])
    }

    fn fresh_proof(signing: &SigningKey, scopes: BTreeSet<RemoteScope>) -> RemoteProof {
        RemoteProof::sign(
            signing,
            "ops".to_string(),
            scopes,
            [7u8; 16],
            NOW,
            NOW + 120,
        )
    }

    // Oracle: loopback-only fail-closed defaults when no policy is configured.
    #[test]
    fn no_policy_keeps_todays_loopback_only_behaviour() {
        assert_eq!(
            gate(true, false, None, None, RemoteScope::Runs, NOW),
            GateDecision::Local
        );
        for (loopback, forwarded) in [(false, false), (true, true), (false, true)] {
            assert_eq!(
                gate(loopback, forwarded, None, None, RemoteScope::Runs, NOW),
                GateDecision::Denied(RemoteDeny::NoPolicyConfigured),
                "peer loopback={loopback} forwarded={forwarded} must stay refused"
            );
        }
    }

    #[test]
    fn local_requests_need_no_proof_even_with_a_policy() {
        let (_, verifying) = key_pair(1);
        let policy = policy(verifying, both_scopes());
        assert_eq!(
            gate(true, false, Some(&policy), None, RemoteScope::Sessions, NOW),
            GateDecision::Local
        );
    }

    #[test]
    fn valid_proof_admits_a_remote_request() {
        let (signing, verifying) = key_pair(2);
        let policy = policy(verifying, both_scopes());
        let proof = fresh_proof(&signing, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
        assert_eq!(
            gate(
                true,
                true,
                Some(&policy),
                Some(&proof),
                RemoteScope::Sessions,
                NOW
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
    }

    #[test]
    fn remote_without_proof_or_with_unknown_key_is_refused() {
        let (signing, verifying) = key_pair(3);
        let policy = policy(verifying, both_scopes());
        assert_eq!(
            gate(false, false, Some(&policy), None, RemoteScope::Runs, NOW),
            GateDecision::Denied(RemoteDeny::NoProofPresented)
        );
        let mut proof = fresh_proof(&signing, both_scopes());
        proof.key_id = "intruder".to_string();
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::UnknownKey)
        );
    }

    #[test]
    fn tampered_proof_fails_signature_verification() {
        let (signing, verifying) = key_pair(4);
        let policy = policy(verifying, both_scopes());
        let mut proof = fresh_proof(&signing, both_scopes());
        proof.expires_at += 60;
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::BadSignature)
        );
        let (other, _) = key_pair(5);
        let forged = fresh_proof(&other, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&forged),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::BadSignature)
        );
    }

    #[test]
    fn inverted_and_zero_duration_windows_are_refused() {
        // Oracle: PR #26353 bug — issued_at = now+30, expires_at = now+10
        // previously slipped through because saturating_sub yielded 0.
        let (signing, verifying) = key_pair(9);
        let policy = policy(verifying, both_scopes());
        let inverted = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [11u8; 16],
            NOW + 30,
            NOW + 10,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&inverted),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::InvalidWindow)
        );
        let zero = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [12u8; 16],
            NOW + 10,
            NOW + 10,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&zero),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::InvalidWindow)
        );
    }

    #[test]
    fn invalid_key_id_with_newline_or_control_chars_is_refused() {
        let (signing, verifying) = key_pair(10);
        let mut policy = policy(verifying, both_scopes());
        for bad_id in ["", "ops\ninjected", "ops\rinjected", "ops key", "ops\0"] {
            policy.keys.insert(
                bad_id.to_owned(),
                PolicyKey {
                    verifying_key: verifying,
                    scopes: both_scopes(),
                    expires_at: None,
                },
            );
            let proof = RemoteProof::sign(
                &signing,
                bad_id.to_owned(),
                both_scopes(),
                [13u8; 16],
                NOW,
                NOW + 60,
            );
            assert_eq!(
                gate(
                    false,
                    false,
                    Some(&policy),
                    Some(&proof),
                    RemoteScope::Runs,
                    NOW
                ),
                GateDecision::Denied(RemoteDeny::InvalidKeyId),
                "key_id={bad_id:?} must be refused"
            );
            assert!(
                proof
                    .encode_header()
                    .and_then(|h| RemoteProof::decode_header(&h))
                    .is_none()
            );
        }
    }

    #[test]
    fn replay_cache_rejects_replay_and_saturation_and_expires_old_entries() {
        // Oracle: valid proof succeeds once, replay fails closed, full cache
        // fails closed until entries expire, and bad signatures never consume
        // cache capacity.
        let (signing, verifying) = key_pair(11);
        let (forger, _) = key_pair(12);
        let policy = policy(verifying, both_scopes());
        let cache = ReplayCache::new(1);

        let forged = RemoteProof::sign(
            &forger,
            "ops".to_string(),
            both_scopes(),
            [99u8; 16],
            NOW,
            NOW + 60,
        );
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&forged),
                RemoteScope::Runs,
                NOW,
                Some(&cache)
            ),
            GateDecision::Denied(RemoteDeny::BadSignature)
        );

        let first = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [1u8; 16],
            NOW,
            NOW + 60,
        );
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&first),
                RemoteScope::Runs,
                NOW,
                Some(&cache)
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&first),
                RemoteScope::Runs,
                NOW + 1,
                Some(&cache)
            ),
            GateDecision::Denied(RemoteDeny::ReplayedProof)
        );

        let second = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [2u8; 16],
            NOW,
            NOW + 120,
        );
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&second),
                RemoteScope::Runs,
                NOW + 1,
                Some(&cache)
            ),
            GateDecision::Denied(RemoteDeny::ReplayCacheFull)
        );
        // Once the first proof expires, pruning frees capacity for the second.
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&second),
                RemoteScope::Runs,
                NOW + 61,
                Some(&cache)
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
    }

    #[test]
    fn expired_and_unborn_proofs_are_refused() {
        let (signing, verifying) = key_pair(6);
        let policy = policy(verifying, both_scopes());
        let stale = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [1u8; 16],
            NOW - 600,
            NOW - 60,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&stale),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofExpired)
        );
        let future = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [2u8; 16],
            NOW + 3600,
            NOW + 3720,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&future),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofNotYetValid)
        );
    }

    #[test]
    fn over_long_windows_and_expired_keys_are_refused() {
        let (signing, verifying) = key_pair(7);
        let mut policy = policy(verifying, both_scopes());
        let long = RemoteProof::sign(
            &signing,
            "ops".to_string(),
            both_scopes(),
            [3u8; 16],
            NOW,
            NOW + 3600,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&long),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofWindowTooLong)
        );
        policy.keys.get_mut("ops").unwrap().expires_at = Some(NOW);
        let proof = fresh_proof(&signing, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&proof),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::KeyExpired)
        );
    }

    #[test]
    fn a_proof_cannot_exceed_its_keys_scopes() {
        let (signing, verifying) = key_pair(8);
        let policy = policy(verifying, BTreeSet::from([RemoteScope::Sessions]));
        let greedy = fresh_proof(&signing, both_scopes());
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&greedy),
                RemoteScope::Sessions,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ScopeNotGranted)
        );
        let sessions_only = fresh_proof(&signing, BTreeSet::from([RemoteScope::Sessions]));
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&sessions_only),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::RequiredScopeMissing)
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&sessions_only),
                RemoteScope::Sessions,
                NOW
            ),
            GateDecision::Remote {
                key_id: "ops".to_string()
            }
        );
    }

    #[test]
    fn header_codec_round_trips_and_rejects_duplicate_json_keys() {
        let (signing, _) = key_pair(14);
        let proof = fresh_proof(&signing, both_scopes());
        let encoded = proof.encode_header().unwrap();
        assert_eq!(RemoteProof::decode_header(&encoded), Some(proof));

        let dup = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(
            r#"{"key_id":"ops","key_id":"ops","scopes":["runs"],"nonce":"00000000000000000000000000000000","issued_at":1,"expires_at":2,"signature":"00000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000"}"#,
        );
        assert!(RemoteProof::decode_header(&dup).is_none());
    }

    #[test]
    fn scope_names_round_trip() {
        for scope in [RemoteScope::Runs, RemoteScope::Sessions] {
            assert_eq!(RemoteScope::parse(scope.name()), Some(scope));
        }
        assert_eq!(RemoteScope::parse("admin"), None);
    }

    #[test]
    fn replay_cache_per_key_quota_isolates_noisy_key_and_ttl_is_clamped() {
        // Oracle (MED-2): one key filling its per-key quota must get
        // ReplayCacheFull without starving another key; max_proof_ttl_secs is
        // clamped to MAX_ALLOWED_PROOF_TTL_SECS and 0 denies all proofs.
        let (sk_a, vk_a) = key_pair(21);
        let (sk_b, vk_b) = key_pair(22);
        let cache = ReplayCache::new(8); // per-key quota = 2
        assert_eq!(
            ReplayCache::default_per_key_quota(DEFAULT_REPLAY_CAPACITY),
            256
        );

        let policy = RemoteAccessPolicy {
            keys: BTreeMap::from([
                (
                    "key-a".to_owned(),
                    PolicyKey {
                        verifying_key: vk_a,
                        scopes: BTreeSet::from([RemoteScope::Sessions]),
                        expires_at: None,
                    },
                ),
                (
                    "key-b".to_owned(),
                    PolicyKey {
                        verifying_key: vk_b,
                        scopes: both_scopes(),
                        expires_at: None,
                    },
                ),
            ]),
            max_proof_ttl_secs: u64::MAX,
        };

        for nonce_byte in [1_u8, 2_u8] {
            let p = RemoteProof::sign(
                &sk_a,
                "key-a".to_owned(),
                BTreeSet::from([RemoteScope::Sessions]),
                [nonce_byte; 16],
                NOW,
                NOW + 60,
            );
            assert_eq!(
                gate_with_replay(
                    false,
                    false,
                    Some(&policy),
                    Some(&p),
                    RemoteScope::Sessions,
                    NOW,
                    Some(&cache)
                ),
                GateDecision::Remote {
                    key_id: "key-a".to_owned()
                }
            );
        }
        let a_overflow = RemoteProof::sign(
            &sk_a,
            "key-a".to_owned(),
            BTreeSet::from([RemoteScope::Sessions]),
            [3_u8; 16],
            NOW,
            NOW + 60,
        );
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&a_overflow),
                RemoteScope::Sessions,
                NOW,
                Some(&cache)
            ),
            GateDecision::Denied(RemoteDeny::ReplayCacheFull)
        );
        let b_ok = RemoteProof::sign(
            &sk_b,
            "key-b".to_owned(),
            both_scopes(),
            [1_u8; 16],
            NOW,
            NOW + MAX_ALLOWED_PROOF_TTL_SECS,
        );
        assert_eq!(
            gate_with_replay(
                false,
                false,
                Some(&policy),
                Some(&b_ok),
                RemoteScope::Runs,
                NOW,
                Some(&cache)
            ),
            GateDecision::Remote {
                key_id: "key-b".to_owned()
            }
        );

        // Even with max_proof_ttl_secs = u64::MAX, TTL > MAX_ALLOWED_PROOF_TTL_SECS is refused.
        let too_long = RemoteProof::sign(
            &sk_b,
            "key-b".to_owned(),
            both_scopes(),
            [9_u8; 16],
            NOW,
            NOW + MAX_ALLOWED_PROOF_TTL_SECS + 1,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&policy),
                Some(&too_long),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofWindowTooLong)
        );

        let zero_ttl = RemoteAccessPolicy {
            max_proof_ttl_secs: 0,
            ..policy
        };
        let short = RemoteProof::sign(
            &sk_b,
            "key-b".to_owned(),
            both_scopes(),
            [10_u8; 16],
            NOW,
            NOW + 1,
        );
        assert_eq!(
            gate(
                false,
                false,
                Some(&zero_ttl),
                Some(&short),
                RemoteScope::Runs,
                NOW
            ),
            GateDecision::Denied(RemoteDeny::ProofWindowTooLong)
        );
    }

    #[test]
    fn remote_access_ergonomics_and_display_helpers() {
        assert_eq!(RemoteScope::Runs.to_string(), "runs");
        assert_eq!(RemoteScope::Sessions.to_string(), "sessions");
        assert_eq!(RemoteDeny::ReplayedProof.to_string(), "replayed_proof");
        let err_ref: &dyn std::error::Error = &RemoteDeny::BadSignature;
        assert_eq!(err_ref.to_string(), "bad_signature");

        let local = GateDecision::Local;
        assert!(local.is_allowed());
        assert!(local.is_local());
        assert_eq!(local.remote_key_id(), None);
        assert_eq!(local.denied_reason(), None);

        let remote = GateDecision::Remote {
            key_id: "key-a".to_owned(),
        };
        assert!(remote.is_allowed());
        assert!(!remote.is_local());
        assert_eq!(remote.remote_key_id(), Some("key-a"));
        assert_eq!(remote.denied_reason(), None);

        let denied = GateDecision::Denied(RemoteDeny::UnknownKey);
        assert!(!denied.is_allowed());
        assert!(!denied.is_local());
        assert_eq!(denied.remote_key_id(), None);
        assert_eq!(denied.denied_reason(), Some(RemoteDeny::UnknownKey));

        let mut scopes = BTreeSet::new();
        scopes.insert(RemoteScope::Runs);
        let key = PolicyKey {
            verifying_key: [0_u8; 32],
            scopes,
            expires_at: Some(1_000),
        };
        assert!(key.grants(RemoteScope::Runs));
        assert!(!key.grants(RemoteScope::Sessions));
        assert!(!key.is_expired_at(999));
        assert_eq!(key.is_expired_at(1_000), true);
        assert!(key.is_expired_at(1_001));

        let mut keys = BTreeMap::new();
        keys.insert("key-a".to_owned(), key);
        let policy = RemoteAccessPolicy {
            keys,
            max_proof_ttl_secs: MAX_ALLOWED_PROOF_TTL_SECS + 500,
        };
        assert_eq!(policy.effective_max_ttl_secs(), MAX_ALLOWED_PROOF_TTL_SECS);
        assert_eq!(policy.key_count(), 1);
        assert!(policy.has_key("key-a"));
        assert!(!policy.has_key("missing"));

        let cache = ReplayCache::with_per_key_limit(16, 4);
        assert_eq!(cache.capacity(), 16);
        assert_eq!(cache.per_key_limit(), 4);
        assert_eq!(cache.live_count(100), 0);
        assert_eq!(
            cache.check_and_record("key-a", [1_u8; 16], 200, 100),
            Ok(())
        );
        assert_eq!(cache.live_count(100), 1);
        assert_eq!(cache.live_count(200), 0);
    }
}
