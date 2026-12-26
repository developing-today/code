//! Cross-host world-admission trust and signed attestation contract (`#20629`).
//!
//! ABI scope: host-side native Rust module implementing cross-host
//! world-admission trust and Ed25519 attestation verification in-process.
//! Does not export or invoke Wasm32 guest `plaza_*` (`../../../../examples/roc-world/ABI.md`),
//! browser Wasm32 `web_*` (`../../../../examples/roc-web-wasm/ABI.md`), or native
//! `x64musl` stdio (`../../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ed25519_dalek::{Signature, Signer as _, SigningKey};
use id_core::graph::journal_batch::validate_ed25519_public_key;
use serde::{Deserialize, Serialize};

use crate::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};

/// Unique NUL-terminated signing domain tag for [`HostAttestation`].
pub const HOST_ATTESTATION_DOMAIN: &[u8] = b"developing-today/id/cross-host-attestation/v1\0";

/// Unique NUL-terminated signing domain tag for [`CrossWorldFrame`].
pub const CROSS_WORLD_FRAME_DOMAIN: &[u8] = b"developing-today/id/cross-world-frame/v1\0";

/// Default maximum attestation TTL (1 hour).
pub const DEFAULT_MAX_ATTESTATION_TTL_MS: u64 = 3_600_000;

/// Default maximum allowed forward clock skew on attestation `issued_at_ms` (30s).
pub const DEFAULT_MAX_CLOCK_SKEW_MS: u64 = 30_000;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn hex_decode_64(raw: &str) -> Option<[u8; 64]> {
    let trimmed = raw.trim();
    if trimmed.len() != 128 {
        return None;
    }
    let mut out = [0u8; 64];
    for (idx, slot) in out.iter_mut().enumerate() {
        let pair = trimmed.get(idx * 2..idx * 2 + 2)?;
        *slot = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}

mod sig_serde {
    use serde::{Deserializer, Serializer};

    pub(super) fn serialize<S>(bytes: &[u8; 64], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            serializer.serialize_str(&super::hex_encode(bytes))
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
            super::hex_decode_64(&encoded)
                .ok_or_else(|| serde::de::Error::custom("expected 128 hex chars for signature"))
        } else {
            let raw: Vec<u8> = serde::Deserialize::deserialize(deserializer)?;
            raw.try_into()
                .map_err(|_err| serde::de::Error::custom("expected 64 bytes for signature"))
        }
    }
}

fn push_len_prefixed(buf: &mut Vec<u8>, bytes: &[u8]) {
    let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(bytes);
}

/// Fail-closed errors from cross-host attestation and frame verification.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CrossHostTrustError {
    /// A required identifier field was empty.
    #[error("required field `{field}` must not be empty")]
    EmptyField {
        /// Field name.
        field: &'static str,
    },
    /// Attestation TTL was zero or exceeded policy maximum.
    #[error("attestation ttl_ms {ttl_ms} is outside 1..={max_ttl_ms}")]
    InvalidTtl {
        /// Presented TTL.
        ttl_ms: u64,
        /// Policy maximum TTL.
        max_ttl_ms: u64,
    },
    /// Attesting host key is not pinned in the local trust policy.
    #[error("host key is not pinned in cross-host trust policy")]
    UnpinnedHost,
    /// Ed25519 verifying key was non-canonical, weak, or had torsion.
    #[error("invalid or weak Ed25519 host key: {0}")]
    InvalidPublicKey(String),
    /// Ed25519 signature failed strict verification.
    #[error("Ed25519 signature verification failed")]
    InvalidSignature,
    /// Attestation expired at or before `now_ms`.
    #[error("attestation expired at {expires_at_ms} ms (now: {now_ms} ms)")]
    Expired {
        /// Current verification timestamp.
        now_ms: u64,
        /// Expiry timestamp.
        expires_at_ms: u64,
    },
    /// Attestation issuance timestamp is too far in the future.
    #[error(
        "attestation issued_at_ms {issued_at_ms} exceeds now_ms {now_ms} + max_skew_ms {max_skew_ms}"
    )]
    IssuedInFuture {
        /// Attestation issuance timestamp.
        issued_at_ms: u64,
        /// Current verification timestamp.
        now_ms: u64,
        /// Configured clock-skew tolerance.
        max_skew_ms: u64,
    },
    /// Attestation epoch regressed below a previously accepted epoch for the
    /// same `(host_key, world_id)`.
    #[error(
        "epoch regression for host {host_key} world `{world_id}`: observed {observed} < highest {min_expected}"
    )]
    EpochRegression {
        /// Hex-encoded host key.
        host_key: String,
        /// World identifier.
        world_id: String,
        /// Presented regressed epoch.
        observed: u64,
        /// Highest previously accepted epoch.
        min_expected: u64,
    },
    /// A cross-world frame targeted the same world as its source attestation.
    #[error("cross-world frame source and target world `{world_id}` must differ")]
    SameWorldCrossFrame {
        /// World identifier.
        world_id: String,
    },
    /// Either the source attestation or the target world forbids cross-world writes.
    #[error("cross-world write is forbidden for world `{world_id}`")]
    CrossWorldWriteForbidden {
        /// World identifier denying cross-world writes.
        world_id: String,
    },
    /// Frame nonce was zero or not strictly greater than the last accepted nonce.
    #[error("replayed or non-monotonic cross-world nonce {nonce} (last seen: {last_seen})")]
    ReplayNonce {
        /// Presented nonce.
        nonce: u64,
        /// Highest previously accepted nonce.
        last_seen: u64,
    },
    /// Carrier violated the minimum security tier or route policy.
    #[error(transparent)]
    RoutePolicyViolation(#[from] TransportError),
}

/// Signed attestation issued by a host asserting authority and policy over one
/// world at a monotonic epoch (`#20629`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostAttestation {
    /// Canonical Ed25519 verifying key bytes of the attesting host.
    pub host_key: [u8; 32],
    /// Authoritative world identifier on `host_key`.
    pub world_id: String,
    /// Monotonic authority epoch for `(host_key, world_id)`.
    pub epoch: u64,
    /// BLAKE3 digest of the world's active admission/capability policy.
    pub policy_digest: [u8; 32],
    /// Whether this world permits explicit cross-world writes.
    pub cross_world_write_allowed: bool,
    /// Issuance timestamp in milliseconds.
    pub issued_at_ms: u64,
    /// Validity duration in milliseconds.
    pub ttl_ms: u64,
    /// Strict Ed25519 signature over [`Self::canonical_signing_bytes`].
    #[serde(with = "sig_serde")]
    pub signature: [u8; 64],
}

impl HostAttestation {
    /// Mints and signs a new [`HostAttestation`].
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError`] if `world_id` is empty, `ttl_ms` is zero,
    /// or the resulting signature fails strict verification.
    pub fn sign(
        signing_key: &SigningKey,
        world_id: impl Into<String>,
        epoch: u64,
        policy_digest: [u8; 32],
        cross_world_write_allowed: bool,
        issued_at_ms: u64,
        ttl_ms: u64,
    ) -> Result<Self, CrossHostTrustError> {
        let world_id = world_id.into();
        if world_id.trim().is_empty() {
            return Err(CrossHostTrustError::EmptyField { field: "world_id" });
        }
        if ttl_ms == 0 {
            return Err(CrossHostTrustError::InvalidTtl {
                ttl_ms,
                max_ttl_ms: DEFAULT_MAX_ATTESTATION_TTL_MS,
            });
        }
        let host_key = signing_key.verifying_key().to_bytes();
        let mut att = Self {
            host_key,
            world_id,
            epoch,
            policy_digest,
            cross_world_write_allowed,
            issued_at_ms,
            ttl_ms,
            signature: [0u8; 64],
        };
        let msg = att.canonical_signing_bytes();
        att.signature = signing_key.sign(&msg).to_bytes();
        att.verify_signature()?;
        Ok(att)
    }

    /// Expiry timestamp (`issued_at_ms + ttl_ms`, saturating).
    #[must_use]
    pub const fn expires_at_ms(&self) -> u64 {
        self.issued_at_ms.saturating_add(self.ttl_ms)
    }

    /// Canonical big-endian length-prefixed signing payload prefixed with
    /// [`HOST_ATTESTATION_DOMAIN`].
    #[must_use]
    pub fn canonical_signing_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128usize.saturating_add(self.world_id.len()));
        out.extend_from_slice(HOST_ATTESTATION_DOMAIN);
        out.extend_from_slice(&self.host_key);
        push_len_prefixed(&mut out, self.world_id.as_bytes());
        out.extend_from_slice(&self.epoch.to_be_bytes());
        out.extend_from_slice(&self.policy_digest);
        out.push(u8::from(self.cross_world_write_allowed));
        out.extend_from_slice(&self.issued_at_ms.to_be_bytes());
        out.extend_from_slice(&self.ttl_ms.to_be_bytes());
        out
    }

    /// Verifies torsion-free canonical host key and strict Ed25519 signature.
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError::InvalidPublicKey`] or
    /// [`CrossHostTrustError::InvalidSignature`].
    pub fn verify_signature(&self) -> Result<(), CrossHostTrustError> {
        let vk = validate_ed25519_public_key(&self.host_key, "host_key")
            .map_err(|err| CrossHostTrustError::InvalidPublicKey(err.to_string()))?;
        let sig = Signature::from_bytes(&self.signature);
        let msg = self.canonical_signing_bytes();
        vk.verify_strict(&msg, &sig)
            .map_err(|_err| CrossHostTrustError::InvalidSignature)
    }
}

/// Explicit signed cross-world effect frame transmitted from an attested
/// source host/world to an independent target world (`#20629`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrossWorldFrame {
    /// Signed attestation of the source host and source world.
    pub source_attestation: HostAttestation,
    /// Target world identifier (must differ from `source_attestation.world_id`).
    pub target_world_id: String,
    /// Participant identifier initiating the cross-world effect.
    pub source_participant_id: String,
    /// Strictly monotonic per-route nonce (`>= 1`) preventing replay.
    pub nonce: u64,
    /// Opaque effect payload bytes.
    pub payload: Vec<u8>,
    /// Strict Ed25519 signature by `source_attestation.host_key` over
    /// [`Self::canonical_signing_bytes`].
    #[serde(with = "sig_serde")]
    pub frame_signature: [u8; 64],
}

impl CrossWorldFrame {
    /// Signs a [`CrossWorldFrame`] using the source host's signing key.
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError::EmptyField`] if `target_world_id` or
    /// `source_participant_id` is empty.
    pub fn sign(
        source_signing_key: &SigningKey,
        source_attestation: HostAttestation,
        target_world_id: impl Into<String>,
        source_participant_id: impl Into<String>,
        nonce: u64,
        payload: Vec<u8>,
    ) -> Result<Self, CrossHostTrustError> {
        let target_world_id = target_world_id.into();
        let source_participant_id = source_participant_id.into();
        if target_world_id.trim().is_empty() {
            return Err(CrossHostTrustError::EmptyField {
                field: "target_world_id",
            });
        }
        if source_participant_id.trim().is_empty() {
            return Err(CrossHostTrustError::EmptyField {
                field: "source_participant_id",
            });
        }
        let mut frame = Self {
            source_attestation,
            target_world_id,
            source_participant_id,
            nonce,
            payload,
            frame_signature: [0u8; 64],
        };
        let msg = frame.canonical_signing_bytes();
        frame.frame_signature = source_signing_key.sign(&msg).to_bytes();
        Ok(frame)
    }

    /// Canonical big-endian length-prefixed signing payload prefixed with
    /// [`CROSS_WORLD_FRAME_DOMAIN`].
    #[must_use]
    pub fn canonical_signing_bytes(&self) -> Vec<u8> {
        let cap = 160usize
            .saturating_add(self.source_attestation.world_id.len())
            .saturating_add(self.target_world_id.len())
            .saturating_add(self.source_participant_id.len())
            .saturating_add(self.payload.len());
        let mut out = Vec::with_capacity(cap);
        out.extend_from_slice(CROSS_WORLD_FRAME_DOMAIN);
        out.extend_from_slice(&self.source_attestation.host_key);
        push_len_prefixed(&mut out, self.source_attestation.world_id.as_bytes());
        out.extend_from_slice(&self.source_attestation.epoch.to_be_bytes());
        out.extend_from_slice(&self.source_attestation.policy_digest);
        push_len_prefixed(&mut out, self.target_world_id.as_bytes());
        push_len_prefixed(&mut out, self.source_participant_id.as_bytes());
        out.extend_from_slice(&self.nonce.to_be_bytes());
        push_len_prefixed(&mut out, &self.payload);
        out
    }

    /// Verifies `frame_signature` strictly under `source_attestation.host_key`.
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError::InvalidPublicKey`] or
    /// [`CrossHostTrustError::InvalidSignature`].
    pub fn verify_frame_signature(&self) -> Result<(), CrossHostTrustError> {
        let vk = validate_ed25519_public_key(&self.source_attestation.host_key, "host_key")
            .map_err(|err| CrossHostTrustError::InvalidPublicKey(err.to_string()))?;
        let sig = Signature::from_bytes(&self.frame_signature);
        let msg = self.canonical_signing_bytes();
        vk.verify_strict(&msg, &sig)
            .map_err(|_err| CrossHostTrustError::InvalidSignature)
    }
}

/// Trust policy governing which remote host keys, TTLs, clock skews, and
/// carrier tiers are accepted for cross-host admission (`#20629`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrossHostTrustPolicy {
    /// Pinned remote host verifying keys mapped to human-readable labels.
    pub pinned_hosts: BTreeMap<[u8; 32], String>,
    /// Maximum accepted attestation TTL in milliseconds.
    pub max_ttl_ms: u64,
    /// Maximum permitted forward clock skew on `issued_at_ms`.
    pub max_clock_skew_ms: u64,
    /// Minimum carrier security floor for cross-world frames.
    pub min_carrier: CarrierKind,
}

impl Default for CrossHostTrustPolicy {
    fn default() -> Self {
        Self {
            pinned_hosts: BTreeMap::new(),
            max_ttl_ms: DEFAULT_MAX_ATTESTATION_TTL_MS,
            max_clock_skew_ms: DEFAULT_MAX_CLOCK_SKEW_MS,
            min_carrier: CarrierKind::Https,
        }
    }
}

impl CrossHostTrustPolicy {
    /// Pins a canonical Ed25519 host key into the policy. Fails closed on
    /// weak/torsion/non-canonical keys.
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError::InvalidPublicKey`] if `host_key` is weak,
    /// non-canonical, or has torsion.
    pub fn pin_host(
        &mut self,
        host_key: [u8; 32],
        label: impl Into<String>,
    ) -> Result<(), CrossHostTrustError> {
        let _ = validate_ed25519_public_key(&host_key, "host_key")
            .map_err(|err| CrossHostTrustError::InvalidPublicKey(err.to_string()))?;
        self.pinned_hosts.insert(host_key, label.into());
        Ok(())
    }

    /// Returns `true` if `host_key` is pinned.
    #[must_use]
    pub fn is_pinned(&self, host_key: &[u8; 32]) -> bool {
        self.pinned_hosts.contains_key(host_key)
    }
}

/// Stateful verifier enforcing [`CrossHostTrustPolicy`], per-`(host_key,
/// world_id)` epoch monotonicity, and per-route nonce replay protection.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CrossHostTrustStore {
    policy: CrossHostTrustPolicy,
    highest_epochs: BTreeMap<([u8; 32], String), u64>,
    last_nonces: BTreeMap<([u8; 32], String, String), u64>,
}

impl CrossHostTrustStore {
    /// Creates a store governed by `policy`.
    #[must_use]
    pub const fn new(policy: CrossHostTrustPolicy) -> Self {
        Self {
            policy,
            highest_epochs: BTreeMap::new(),
            last_nonces: BTreeMap::new(),
        }
    }

    /// Read-only view of the active trust policy.
    #[must_use]
    pub const fn policy(&self) -> &CrossHostTrustPolicy {
        &self.policy
    }

    /// Mutable access to pin hosts or tune trust bounds.
    pub const fn policy_mut(&mut self) -> &mut CrossHostTrustPolicy {
        &mut self.policy
    }

    /// Validates a [`HostAttestation`] fail-closed without mutating store state.
    fn validate_attestation(
        &self,
        att: &HostAttestation,
        now_ms: u64,
    ) -> Result<(), CrossHostTrustError> {
        if att.world_id.trim().is_empty() {
            return Err(CrossHostTrustError::EmptyField { field: "world_id" });
        }
        if att.ttl_ms == 0 || att.ttl_ms > self.policy.max_ttl_ms {
            return Err(CrossHostTrustError::InvalidTtl {
                ttl_ms: att.ttl_ms,
                max_ttl_ms: self.policy.max_ttl_ms,
            });
        }
        if !self.policy.is_pinned(&att.host_key) {
            return Err(CrossHostTrustError::UnpinnedHost);
        }
        att.verify_signature()?;

        let max_issued = now_ms.saturating_add(self.policy.max_clock_skew_ms);
        if att.issued_at_ms > max_issued {
            return Err(CrossHostTrustError::IssuedInFuture {
                issued_at_ms: att.issued_at_ms,
                now_ms,
                max_skew_ms: self.policy.max_clock_skew_ms,
            });
        }
        let expires_at_ms = att.expires_at_ms();
        if now_ms >= expires_at_ms {
            return Err(CrossHostTrustError::Expired {
                now_ms,
                expires_at_ms,
            });
        }

        let epoch_key = (att.host_key, att.world_id.clone());
        if let Some(&highest) = self.highest_epochs.get(&epoch_key)
            && att.epoch < highest
        {
            return Err(CrossHostTrustError::EpochRegression {
                host_key: hex_encode(&att.host_key),
                world_id: att.world_id.clone(),
                observed: att.epoch,
                min_expected: highest,
            });
        }
        Ok(())
    }

    /// Verifies a [`HostAttestation`] fail-closed and advances the recorded
    /// epoch watermark for `(host_key, world_id)`.
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError`] on unpinned host, invalid TTL/signature,
    /// clock-skew/expiry violation, or epoch regression.
    pub fn verify_attestation(
        &mut self,
        att: &HostAttestation,
        now_ms: u64,
    ) -> Result<(), CrossHostTrustError> {
        self.validate_attestation(att, now_ms)?;
        self.highest_epochs
            .insert((att.host_key, att.world_id.clone()), att.epoch);
        Ok(())
    }

    /// Verifies a [`CrossWorldFrame`] fail-closed against attestation trust,
    /// target world cross-world write policy, carrier non-downgrade, strict
    /// frame signature, and strictly monotonic replay-protection nonce.
    ///
    /// Mutates `highest_epochs` and `last_nonces` atomically ONLY after every
    /// predicate succeeds.
    ///
    /// # Errors
    ///
    /// Returns [`CrossHostTrustError`] if any field, route/carrier, attestation,
    /// cross-world write policy, signature, or monotonic nonce check fails.
    pub fn verify_cross_world_frame(
        &mut self,
        frame: &CrossWorldFrame,
        target_cross_world_write_allowed: bool,
        carrier: CarrierKind,
        route_policy: &AsymmetricRoutePolicy,
        now_ms: u64,
    ) -> Result<(), CrossHostTrustError> {
        if frame.target_world_id.trim().is_empty() {
            return Err(CrossHostTrustError::EmptyField {
                field: "target_world_id",
            });
        }
        if frame.source_participant_id.trim().is_empty() {
            return Err(CrossHostTrustError::EmptyField {
                field: "source_participant_id",
            });
        }
        if frame.source_attestation.world_id == frame.target_world_id {
            return Err(CrossHostTrustError::SameWorldCrossFrame {
                world_id: frame.target_world_id.clone(),
            });
        }

        // Enforce transport non-downgrade against both policy floor and target world route policy.
        if carrier.security_tier() < self.policy.min_carrier.security_tier() {
            return Err(CrossHostTrustError::RoutePolicyViolation(
                TransportError::CarrierDowngrade {
                    required: self.policy.min_carrier,
                    required_tier: self.policy.min_carrier.security_tier(),
                    proposed: carrier,
                    proposed_tier: carrier.security_tier(),
                },
            ));
        }
        route_policy.authorize_write(carrier)?;

        // Validate source attestation read-only first (no watermark mutation until all checks pass).
        self.validate_attestation(&frame.source_attestation, now_ms)?;

        // Both source attestation and target world must allow cross-world writes.
        if !frame.source_attestation.cross_world_write_allowed {
            return Err(CrossHostTrustError::CrossWorldWriteForbidden {
                world_id: frame.source_attestation.world_id.clone(),
            });
        }
        if !target_cross_world_write_allowed {
            return Err(CrossHostTrustError::CrossWorldWriteForbidden {
                world_id: frame.target_world_id.clone(),
            });
        }

        // Verify strict Ed25519 frame signature under the attested source host key.
        frame.verify_frame_signature()?;

        // Strictly monotonic nonce replay protection.
        let nonce_key = (
            frame.source_attestation.host_key,
            frame.source_attestation.world_id.clone(),
            frame.target_world_id.clone(),
        );
        let last_seen = self.last_nonces.get(&nonce_key).copied().unwrap_or(0);
        if frame.nonce == 0 || frame.nonce <= last_seen {
            return Err(CrossHostTrustError::ReplayNonce {
                nonce: frame.nonce,
                last_seen,
            });
        }

        // All predicates passed: commit epoch watermark and replay nonce atomically.
        self.highest_epochs.insert(
            (
                frame.source_attestation.host_key,
                frame.source_attestation.world_id.clone(),
            ),
            frame.source_attestation.epoch,
        );
        self.last_nonces.insert(nonce_key, frame.nonce);
        Ok(())
    }

    /// Returns the highest verified epoch recorded for `(host_key, world_id)`.
    #[must_use]
    pub fn highest_epoch(&self, host_key: &[u8; 32], world_id: &str) -> Option<u64> {
        self.highest_epochs
            .get(&(*host_key, world_id.to_owned()))
            .copied()
    }

    /// Returns the highest verified cross-world frame nonce recorded for the
    /// given `(source_host_key, source_world_id, target_world_id)` route.
    #[must_use]
    pub fn last_nonce(
        &self,
        source_host_key: &[u8; 32],
        source_world_id: &str,
        target_world_id: &str,
    ) -> Option<u64> {
        self.last_nonces
            .get(&(
                *source_host_key,
                source_world_id.to_owned(),
                target_world_id.to_owned(),
            ))
            .copied()
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;

    use super::*;

    fn https_route_policy() -> AsymmetricRoutePolicy {
        AsymmetricRoutePolicy {
            min_carrier: CarrierKind::Https,
            read_carrier: CarrierKind::Https,
            write_carrier: CarrierKind::Https,
        }
    }

    proptest! {
        #[test]
        fn host_attestation_sign_json_round_trip_and_tamper_rejection(
            seed in any::<[u8; 32]>(),
            world_id in "[a-z][a-z0-9_-]{0,18}",
            epoch in any::<u64>(),
            policy_digest in any::<[u8; 32]>(),
            allow in any::<bool>(),
            issued_at_ms in any::<u64>(),
            ttl_ms in 1u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
            flip_idx in 0usize..64usize,
        ) {
            let key = SigningKey::from_bytes(&seed);
            let att = HostAttestation::sign(
                &key,
                &world_id,
                epoch,
                policy_digest,
                allow,
                issued_at_ms,
                ttl_ms,
            )
            .unwrap();

            prop_assert_eq!(att.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));
            prop_assert_eq!(att.verify_signature(), Ok(()));

            let json = serde_json::to_string(&att).unwrap();
            let decoded: HostAttestation = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, &att);
            prop_assert_eq!(decoded.verify_signature(), Ok(()));

            let mut tampered_sig = att.clone();
            if let Some(byte) = tampered_sig.signature.get_mut(flip_idx) {
                *byte ^= 0x01;
            }
            prop_assert_eq!(
                tampered_sig.verify_signature(),
                Err(CrossHostTrustError::InvalidSignature)
            );

            let mut tampered_epoch = att;
            tampered_epoch.epoch = tampered_epoch.epoch.wrapping_add(1);
            prop_assert_eq!(
                tampered_epoch.verify_signature(),
                Err(CrossHostTrustError::InvalidSignature)
            );
        }

        #[test]
        fn cross_world_frame_sign_json_round_trip_and_tamper_rejection(
            seed in any::<[u8; 32]>(),
            src_world in "[a-z][a-z0-9_-]{0,12}",
            dst_world in "[a-z][a-z0-9_-]{0,12}",
            participant in "[a-z][a-z0-9_-]{0,12}",
            nonce in 1u64..=u64::MAX,
            payload in prop::collection::vec(any::<u8>(), 0..64),
            flip_idx in 0usize..64usize,
        ) {
            prop_assume!(src_world != dst_world);
            let key = SigningKey::from_bytes(&seed);
            let att = HostAttestation::sign(
                &key,
                &src_world,
                1,
                [0xAB; 32],
                true,
                1_000,
                60_000,
            )
            .unwrap();
            let frame = CrossWorldFrame::sign(
                &key,
                att,
                &dst_world,
                &participant,
                nonce,
                payload,
            )
            .unwrap();
            prop_assert_eq!(frame.verify_frame_signature(), Ok(()));

            let json = serde_json::to_string(&frame).unwrap();
            let decoded: CrossWorldFrame = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(&decoded, &frame);
            prop_assert_eq!(decoded.verify_frame_signature(), Ok(()));

            let mut tampered = frame;
            if let Some(byte) = tampered.frame_signature.get_mut(flip_idx) {
                *byte ^= 0x80;
            }
            prop_assert_eq!(
                tampered.verify_frame_signature(),
                Err(CrossHostTrustError::InvalidSignature)
            );
        }

        #[test]
        fn trust_store_enforces_pinning_epoch_monotonicity_and_time_bounds(
            seed in any::<[u8; 32]>(),
            world_id in "[a-z][a-z0-9_-]{0,14}",
            epoch_low in 0u64..1_000_000u64,
            epoch_delta in 1u64..1_000u64,
            now_ms in 100_000u64..10_000_000u64,
            ttl_ms in 1_000u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
        ) {
            let key = SigningKey::from_bytes(&seed);
            let vk_bytes = key.verifying_key().to_bytes();
            let epoch_high = epoch_low.saturating_add(epoch_delta);

            let att_high = HostAttestation::sign(
                &key,
                &world_id,
                epoch_high,
                [1u8; 32],
                true,
                now_ms,
                ttl_ms,
            )
            .unwrap();

            // Unpinned host fails closed without mutating watermark.
            let mut store = CrossHostTrustStore::new(CrossHostTrustPolicy::default());
            prop_assert_eq!(
                store.verify_attestation(&att_high, now_ms),
                Err(CrossHostTrustError::UnpinnedHost)
            );
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &world_id), None);

            // Pin host and accept high epoch.
            store.policy_mut().pin_host(vk_bytes, "peer-a").unwrap();
            prop_assert_eq!(store.verify_attestation(&att_high, now_ms), Ok(()));
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &world_id), Some(epoch_high));

            // Regressed epoch fails closed without lowering watermark.
            let att_low = HostAttestation::sign(
                &key,
                &world_id,
                epoch_low,
                [1u8; 32],
                true,
                now_ms,
                ttl_ms,
            )
            .unwrap();
            prop_assert!(matches!(
                store.verify_attestation(&att_low, now_ms),
                Err(CrossHostTrustError::EpochRegression { .. })
            ), "expected EpochRegression");
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &world_id), Some(epoch_high));

            // Expired at or past expires_at_ms fails closed.
            prop_assert!(matches!(
                store.verify_attestation(&att_high, att_high.expires_at_ms()),
                Err(CrossHostTrustError::Expired { .. })
            ), "expected Expired");

            // Future issued_at_ms beyond skew fails closed.
            let too_future = now_ms
                .saturating_add(store.policy().max_clock_skew_ms)
                .saturating_add(1);
            let att_future = HostAttestation::sign(
                &key,
                &world_id,
                epoch_high,
                [1u8; 32],
                true,
                too_future,
                ttl_ms,
            )
            .unwrap();
            prop_assert!(matches!(
                store.verify_attestation(&att_future, now_ms),
                Err(CrossHostTrustError::IssuedInFuture { .. })
            ), "expected IssuedInFuture");
        }

        #[test]
        fn trust_store_cross_world_frame_atomicity_and_replay_protection(
            seed in any::<[u8; 32]>(),
            src_world in "[a-z][a-z0-9_-]{0,10}",
            dst_world in "[a-z][a-z0-9_-]{0,10}",
            n1 in 1u64..10_000u64,
            delta in 1u64..10_000u64,
        ) {
            prop_assume!(src_world != dst_world);
            let n2 = n1.saturating_add(delta);
            let key = SigningKey::from_bytes(&seed);
            let vk_bytes = key.verifying_key().to_bytes();
            let now_ms = 50_000u64;
            let route_policy = https_route_policy();

            let mut policy = CrossHostTrustPolicy::default();
            policy.pin_host(vk_bytes, "peer-src").unwrap();
            let mut store = CrossHostTrustStore::new(policy);

            let att = HostAttestation::sign(
                &key,
                &src_world,
                5,
                [2u8; 32],
                true,
                now_ms,
                60_000,
            )
            .unwrap();

            // Zero nonce fails closed without advancing epoch or nonce.
            let zero_frame = CrossWorldFrame::sign(
                &key,
                att.clone(),
                &dst_world,
                "alice",
                0,
                vec![1, 2],
            )
            .unwrap();
            prop_assert!(matches!(
                store.verify_cross_world_frame(&zero_frame, true, CarrierKind::Https, &route_policy, now_ms),
                Err(CrossHostTrustError::ReplayNonce { nonce: 0, last_seen: 0 })
            ), "expected ReplayNonce");
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &src_world), None);
            prop_assert_eq!(store.last_nonce(&vk_bytes, &src_world, &dst_world), None);

            // Carrier downgrade fails closed without advancing epoch or nonce.
            let frame1 = CrossWorldFrame::sign(
                &key,
                att.clone(),
                &dst_world,
                "alice",
                n1,
                vec![1, 2],
            )
            .unwrap();
            prop_assert!(matches!(
                store.verify_cross_world_frame(&frame1, true, CarrierKind::Telnet, &route_policy, now_ms),
                Err(CrossHostTrustError::RoutePolicyViolation(_))
            ));
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &src_world), None);

            // Target forbidding cross-world writes fails closed without advancing state.
            prop_assert!(matches!(
                store.verify_cross_world_frame(&frame1, false, CarrierKind::Https, &route_policy, now_ms),
                Err(CrossHostTrustError::CrossWorldWriteForbidden { .. })
            ), "expected CrossWorldWriteForbidden");
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &src_world), None);

            // Valid frame1 commits both epoch and nonce atomically.
            prop_assert_eq!(
                store.verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms),
                Ok(())
            );
            prop_assert_eq!(store.highest_epoch(&vk_bytes, &src_world), Some(5));
            prop_assert_eq!(store.last_nonce(&vk_bytes, &src_world, &dst_world), Some(n1));

            // Replaying frame1 fails with ReplayNonce.
            prop_assert!(matches!(
                store.verify_cross_world_frame(&frame1, true, CarrierKind::Https, &route_policy, now_ms),
                Err(CrossHostTrustError::ReplayNonce { .. })
            ), "expected ReplayNonce");

            // Strictly higher nonce n2 succeeds and updates watermark.
            let frame2 = CrossWorldFrame::sign(
                &key,
                att,
                &dst_world,
                "alice",
                n2,
                vec![3, 4],
            )
            .unwrap();
            prop_assert_eq!(
                store.verify_cross_world_frame(&frame2, true, CarrierKind::Https, &route_policy, now_ms),
                Ok(())
            );
            prop_assert_eq!(store.last_nonce(&vk_bytes, &src_world, &dst_world), Some(n2));
        }
    }

    #[test]
    fn multi_node_trust_structs_reject_unknown_fields() {
        let key = SigningKey::from_bytes(&[9; 32]);
        let att = HostAttestation::sign(
            &key,
            "world-a",
            1,
            [0x11; 32],
            true,
            1_700_000_000_000,
            60_000,
        )
        .unwrap();
        let mut val = serde_json::to_value(&att).unwrap();
        assert_eq!(
            serde_json::from_value::<HostAttestation>(val.clone()).unwrap(),
            att
        );
        val.as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<HostAttestation>(val).is_err());

        let frame = CrossWorldFrame::sign(
            &key,
            att,
            "world-b",
            "alice",
            1,
            vec![1, 2, 3],
        )
        .unwrap();
        let mut val = serde_json::to_value(&frame).unwrap();
        assert_eq!(
            serde_json::from_value::<CrossWorldFrame>(val.clone()).unwrap(),
            frame
        );
        val.as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<CrossWorldFrame>(val).is_err());

        let policy = CrossHostTrustPolicy::default();
        let mut val = serde_json::to_value(&policy).unwrap();
        assert_eq!(
            serde_json::from_value::<CrossHostTrustPolicy>(val.clone()).unwrap(),
            policy
        );
        val.as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<CrossHostTrustPolicy>(val).is_err());

        let store = CrossHostTrustStore::default();
        let mut val = serde_json::to_value(&store).unwrap();
        assert_eq!(
            serde_json::from_value::<CrossHostTrustStore>(val.clone()).unwrap(),
            store
        );
        val.as_object_mut()
            .unwrap()
            .insert("extra_field".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<CrossHostTrustStore>(val).is_err());
    }
}
