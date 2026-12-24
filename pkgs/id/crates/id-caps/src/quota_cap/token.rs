//! Signed, canonical-CBOR, monotonically attenuatable [`QuotaCapToken`] and
//! full chain verification (`IDEA-0639`, `#6487` sign-time validation).

use std::collections::BTreeMap;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::jini_lease::{
    LeaseError, LeaseFence, LeaseId, LeaseToken, LocalLeaseWindow, verify_ed25519_strict,
    verify_lease_public_key,
};

use crate::account_quota::AccountQuotas;

use super::{QuotaCapError, ResourceDimension, ResourceVector};

/// Current format version for [`QuotaCapToken`].
pub const QUOTA_CAP_VERSION: u32 = 1;

/// Disjoint NUL-terminated signing domain for [`QuotaCapToken`] Ed25519 signatures.
pub const QUOTA_CAP_SIGNING_DOMAIN: &[u8] = b"id.quota_cap.v1\0";

/// Disjoint NUL-terminated digest domain for [`QuotaCapToken::digest`] BLAKE3 hashes.
pub const QUOTA_CAP_DIGEST_DOMAIN: &[u8] = b"id.quota_cap.digest.v1\0";

/// Maximum zero-based attenuation chain depth (`0..=8`, i.e., `1..=9` tokens).
pub const MAX_QUOTA_CHAIN_DEPTH: u8 = 8;

/// Maximum UTF-8 byte length for `token_id`.
pub const MAX_QUOTA_TOKEN_ID_BYTES: usize = 128;

/// Maximum UTF-8 byte length for `scope`.
pub const MAX_QUOTA_SCOPE_BYTES: usize = 256;

const TOP_LEVEL_KEYS: &[&str] = &[
    "version",
    "token_id",
    "scope",
    "limits",
    "lease_id",
    "lease_digest",
    "lease_epoch",
    "granted_ttl_ms",
    "issuer_pk",
    "holder_pk",
    "parent_digest",
    "chain_depth",
    "signature",
];

const LIMITS_KEYS: &[&str] = &[
    "compute_fuel",
    "memory_bytes",
    "storage_bytes",
    "ingress_bandwidth_bps",
    "egress_bandwidth_bps",
    "concurrent_slots",
];

/// Validate a bounded, non-empty, non-whitespace-only, ASCII-control-free label.
pub(crate) fn validate_bounded_label(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), QuotaCapError> {
    if value.trim().is_empty() {
        return Err(QuotaCapError::InvalidField {
            field,
            detail: "must be non-empty and not whitespace-only".to_owned(),
        });
    }
    if value.len() > max_bytes {
        return Err(QuotaCapError::InvalidField {
            field,
            detail: format!("byte length {} exceeds limit {max_bytes}", value.len()),
        });
    }
    if value.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(QuotaCapError::InvalidField {
            field,
            detail: "must not contain NUL or ASCII control characters".to_owned(),
        });
    }
    Ok(())
}

/// Delimiter-guarded hierarchical sub-scope check.
///
/// Permits non-empty `child == parent` OR non-empty `child` extending non-empty
/// `parent` strictly across a `'/'` or `':'` delimiter with a non-empty suffix
/// (blocking empty scopes, prefix-collision escapes like `"tenant-a"` ->
/// `"tenant-admin"`, and cross-tenant jumps).
pub fn is_valid_subscope(parent: &str, child: &str) -> bool {
    if parent.is_empty() || child.is_empty() {
        return false;
    }
    if child == parent {
        return true;
    }
    child
        .strip_prefix(parent)
        .is_some_and(|rest| (rest.starts_with('/') || rest.starts_with(':')) && rest.len() > 1)
}

fn validate_pk(bytes: &[u8; 32], field: &'static str) -> Result<(), QuotaCapError> {
    verify_lease_public_key(bytes, field)
        .map(|_vk| ())
        .map_err(|err| match err {
            LeaseError::WeakKey { field } => QuotaCapError::WeakPublicKey { field },
            _ => QuotaCapError::InvalidPublicKey { field },
        })
}

/// Signed, Jini-leased, monotonically attenuatable six-vector quota capability token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuotaCapToken {
    /// Format version; must equal [`QUOTA_CAP_VERSION`] (`1`).
    pub version: u32,
    /// Non-empty bounded token identifier (`1..=MAX_QUOTA_TOKEN_ID_BYTES`, no control chars).
    pub token_id: String,
    /// Non-empty bounded tenant / resource scope (`1..=MAX_QUOTA_SCOPE_BYTES`, no control chars).
    pub scope: String,
    /// Six-vector hard resource ceiling granted by this token (never all-zero).
    pub limits: ResourceVector,
    /// Bound distributed lease identifier ([`LeaseId`]).
    pub lease_id: LeaseId,
    /// Cryptographic digest of the bound [`LeaseToken`].
    pub lease_digest: [u8; 32],
    /// Monotonic lease epoch pinned at issuance.
    pub lease_epoch: u64,
    /// Relative TTL in milliseconds (`Lease.DURATION` invariant — zero wall-clock timestamps).
    pub granted_ttl_ms: u64,
    /// Ed25519 verifying key of this token's issuer.
    pub issuer_pk: [u8; 32],
    /// Ed25519 verifying key of this token's holder.
    pub holder_pk: [u8; 32],
    /// Digest of the immediate parent token (`None` iff `chain_depth == 0`).
    pub parent_digest: Option<[u8; 32]>,
    /// Zero-based delegation depth (`0` = root, `<= MAX_QUOTA_CHAIN_DEPTH`).
    pub chain_depth: u8,
    /// Strict Ed25519 signature by `issuer_pk` over
    /// `QUOTA_CAP_SIGNING_DOMAIN || canonical_payload_cbor()`.
    pub signature: [u8; 64],
}

impl QuotaCapToken {
    /// Issue a signed depth-0 root [`QuotaCapToken`] bound to a verified [`LeaseToken`].
    ///
    /// Enforces `#6487` sign-time validation: rejects invalid labels, zero limits,
    /// zero TTL, weak/invalid keys, unverified lease, or `granted_ttl_ms > lease_token.granted_ttl_ms()`.
    pub fn issue_root(
        token_id: impl Into<String>,
        scope: impl Into<String>,
        limits: ResourceVector,
        lease_token: &LeaseToken,
        lease_grantor_pk: &[u8; 32],
        granted_ttl_ms: u64,
        issuer_key: &SigningKey,
        holder_pk: [u8; 32],
    ) -> Result<Self, QuotaCapError> {
        let token_id = token_id.into();
        let scope = scope.into();
        validate_bounded_label(&token_id, "token_id", MAX_QUOTA_TOKEN_ID_BYTES)?;
        validate_bounded_label(&scope, "scope", MAX_QUOTA_SCOPE_BYTES)?;
        if limits.is_zero() {
            return Err(QuotaCapError::ZeroLimits);
        }
        if granted_ttl_ms == 0 {
            return Err(QuotaCapError::ZeroTtl);
        }

        validate_pk(lease_grantor_pk, "lease_grantor_pk")?;
        let issuer_pk = issuer_key.verifying_key().to_bytes();
        validate_pk(&issuer_pk, "issuer_pk")?;
        validate_pk(&holder_pk, "holder_pk")?;

        lease_token
            .verify_from_issuer(lease_grantor_pk)
            .map_err(QuotaCapError::InvalidLease)?;

        if granted_ttl_ms > lease_token.granted_ttl_ms() {
            return Err(QuotaCapError::TtlExceedsLease {
                token_ttl_ms: granted_ttl_ms,
                lease_ttl_ms: lease_token.granted_ttl_ms(),
            });
        }

        let lease_digest = lease_token
            .token_digest()
            .map_err(QuotaCapError::InvalidLease)?;

        let mut token = Self {
            version: QUOTA_CAP_VERSION,
            token_id,
            scope,
            limits,
            lease_id: lease_token.lease_id(),
            lease_digest,
            lease_epoch: lease_token.epoch(),
            granted_ttl_ms,
            issuer_pk,
            holder_pk,
            parent_digest: None,
            chain_depth: 0,
            signature: [0u8; 64],
        };
        let preimage = token.signing_preimage()?;
        token.signature = issuer_key.sign(&preimage).to_bytes();
        Ok(token)
    }

    /// Monotonically attenuate this token into a child [`QuotaCapToken`].
    ///
    /// Enforces `#6487` sign-time validation:
    /// - Verifies `self.verify_self()`
    /// - Requires `holder_signing_key` matches `self.holder_pk`
    /// - Enforces delimiter-guarded sub-scope narrowing ([`is_valid_subscope`])
    /// - Enforces non-zero 6-vector limits dominated by `self.limits`
    /// - Enforces `1 <= child_ttl_ms <= self.granted_ttl_ms`
    /// - Enforces `self.chain_depth < MAX_QUOTA_CHAIN_DEPTH`
    /// - Pins `lease_id`, `lease_digest`, `lease_epoch` and `parent_digest = Some(self.digest()?)`
    pub fn attenuate(
        &self,
        child_token_id: impl Into<String>,
        child_scope: impl Into<String>,
        child_limits: ResourceVector,
        child_ttl_ms: u64,
        holder_signing_key: &SigningKey,
        child_holder_pk: [u8; 32],
    ) -> Result<Self, QuotaCapError> {
        self.verify_self()?;

        let signer_pk = holder_signing_key.verifying_key().to_bytes();
        validate_pk(&signer_pk, "issuer_pk")?;
        if signer_pk != self.holder_pk {
            return Err(QuotaCapError::SignerNotParentHolder);
        }
        validate_pk(&child_holder_pk, "holder_pk")?;

        let child_token_id = child_token_id.into();
        let child_scope = child_scope.into();
        validate_bounded_label(&child_token_id, "token_id", MAX_QUOTA_TOKEN_ID_BYTES)?;
        validate_bounded_label(&child_scope, "scope", MAX_QUOTA_SCOPE_BYTES)?;

        if !is_valid_subscope(&self.scope, &child_scope) {
            return Err(QuotaCapError::ScopeWidening {
                parent_scope: self.scope.clone(),
                child_scope,
            });
        }
        if child_limits.is_zero() {
            return Err(QuotaCapError::ZeroLimits);
        }
        if let Some((dimension, child, parent)) =
            child_limits.first_exceeding_dimension(&self.limits)
        {
            return Err(QuotaCapError::LimitWidening {
                dimension,
                parent,
                child,
            });
        }
        if child_ttl_ms == 0 {
            return Err(QuotaCapError::ZeroTtl);
        }
        if child_ttl_ms > self.granted_ttl_ms {
            return Err(QuotaCapError::TtlWidening {
                parent_ttl_ms: self.granted_ttl_ms,
                child_ttl_ms,
            });
        }
        if self.chain_depth >= MAX_QUOTA_CHAIN_DEPTH {
            return Err(QuotaCapError::ChainDepthExceeded {
                depth: self.chain_depth.saturating_add(1),
                max_depth: MAX_QUOTA_CHAIN_DEPTH,
            });
        }

        let parent_digest = self.digest()?;
        let mut child = Self {
            version: QUOTA_CAP_VERSION,
            token_id: child_token_id,
            scope: child_scope,
            limits: child_limits,
            lease_id: self.lease_id,
            lease_digest: self.lease_digest,
            lease_epoch: self.lease_epoch,
            granted_ttl_ms: child_ttl_ms,
            issuer_pk: self.holder_pk,
            holder_pk: child_holder_pk,
            parent_digest: Some(parent_digest),
            chain_depth: self.chain_depth + 1,
            signature: [0u8; 64],
        };
        let preimage = child.signing_preimage()?;
        child.signature = holder_signing_key.sign(&preimage).to_bytes();
        Ok(child)
    }

    fn payload_entries(&self) -> Vec<(Value, Value)> {
        let limits_map = Value::Map(vec![
            (
                Value::Text(ResourceDimension::ComputeFuel.as_str().to_owned()),
                Value::UInt(self.limits.compute_fuel),
            ),
            (
                Value::Text(ResourceDimension::MemoryBytes.as_str().to_owned()),
                Value::UInt(self.limits.memory_bytes),
            ),
            (
                Value::Text(ResourceDimension::StorageBytes.as_str().to_owned()),
                Value::UInt(self.limits.storage_bytes),
            ),
            (
                Value::Text(ResourceDimension::IngressBandwidthBps.as_str().to_owned()),
                Value::UInt(self.limits.ingress_bandwidth_bps),
            ),
            (
                Value::Text(ResourceDimension::EgressBandwidthBps.as_str().to_owned()),
                Value::UInt(self.limits.egress_bandwidth_bps),
            ),
            (
                Value::Text(ResourceDimension::ConcurrentSlots.as_str().to_owned()),
                Value::UInt(self.limits.concurrent_slots),
            ),
        ]);

        let mut entries = vec![
            (
                Value::Text("version".to_owned()),
                Value::UInt(u64::from(self.version)),
            ),
            (
                Value::Text("token_id".to_owned()),
                Value::Text(self.token_id.clone()),
            ),
            (
                Value::Text("scope".to_owned()),
                Value::Text(self.scope.clone()),
            ),
            (Value::Text("limits".to_owned()), limits_map),
            (
                Value::Text("lease_id".to_owned()),
                Value::Bytes(self.lease_id.as_bytes().to_vec()),
            ),
            (
                Value::Text("lease_digest".to_owned()),
                Value::Bytes(self.lease_digest.to_vec()),
            ),
            (
                Value::Text("lease_epoch".to_owned()),
                Value::UInt(self.lease_epoch),
            ),
            (
                Value::Text("granted_ttl_ms".to_owned()),
                Value::UInt(self.granted_ttl_ms),
            ),
            (
                Value::Text("issuer_pk".to_owned()),
                Value::Bytes(self.issuer_pk.to_vec()),
            ),
            (
                Value::Text("holder_pk".to_owned()),
                Value::Bytes(self.holder_pk.to_vec()),
            ),
            (
                Value::Text("chain_depth".to_owned()),
                Value::UInt(u64::from(self.chain_depth)),
            ),
        ];
        // Optional `parent_digest` is OMITTED when None (never encoded as CBOR null).
        if let Some(parent) = &self.parent_digest {
            entries.push((
                Value::Text("parent_digest".to_owned()),
                Value::Bytes(parent.to_vec()),
            ));
        }
        entries
    }

    /// Encode the unsigned token payload in canonical CBOR.
    pub fn canonical_payload_cbor(&self) -> Result<Vec<u8>, QuotaCapError> {
        encode_canonical(&Value::Map(self.payload_entries())).map_err(QuotaCapError::Cbor)
    }

    /// Build `QUOTA_CAP_SIGNING_DOMAIN || canonical_payload_cbor()`.
    pub fn signing_preimage(&self) -> Result<Vec<u8>, QuotaCapError> {
        let payload = self.canonical_payload_cbor()?;
        let mut preimage = Vec::with_capacity(QUOTA_CAP_SIGNING_DOMAIN.len() + payload.len());
        preimage.extend_from_slice(QUOTA_CAP_SIGNING_DOMAIN);
        preimage.extend_from_slice(&payload);
        Ok(preimage)
    }

    /// Encode the full signed token (including `signature`) as a closed canonical CBOR map.
    pub fn encode_canonical_cbor(&self) -> Result<Vec<u8>, QuotaCapError> {
        let mut entries = self.payload_entries();
        entries.push((
            Value::Text("signature".to_owned()),
            Value::Bytes(self.signature.to_vec()),
        ));
        encode_canonical(&Value::Map(entries)).map_err(QuotaCapError::Cbor)
    }

    /// Strictly decode a canonical CBOR [`QuotaCapToken`], rejecting non-shortest
    /// forms, trailing bytes, unknown keys, missing keys, explicit `null`, and
    /// wrong field types/lengths.
    pub fn decode_canonical_cbor(bytes: &[u8]) -> Result<Self, QuotaCapError> {
        let value = decode_canonical(bytes).map_err(QuotaCapError::Cbor)?;
        let Value::Map(pairs) = value else {
            return Err(QuotaCapError::InvalidField {
                field: "root",
                detail: "expected canonical CBOR map".to_owned(),
            });
        };

        let mut map = BTreeMap::new();
        for (k, v) in pairs {
            let Value::Text(name) = k else {
                return Err(QuotaCapError::InvalidField {
                    field: "map_key",
                    detail: "map keys must be UTF-8 text strings".to_owned(),
                });
            };
            if !TOP_LEVEL_KEYS.contains(&name.as_str()) {
                return Err(QuotaCapError::UnknownField { field: name });
            }
            if map.insert(name.clone(), v).is_some() {
                return Err(QuotaCapError::InvalidField {
                    field: "map_key",
                    detail: format!("duplicate key `{name}`"),
                });
            }
        }

        let version_u64 = take_u64(&mut map, "version")?;
        let version = u32::try_from(version_u64).map_err(|_err| QuotaCapError::InvalidField {
            field: "version",
            detail: format!("version {version_u64} exceeds u32::MAX"),
        })?;
        let token_id = take_text(&mut map, "token_id")?;
        let scope = take_text(&mut map, "scope")?;
        let limits = take_limits(&mut map)?;
        let lease_id_bytes = take_bytes::<16>(&mut map, "lease_id")?;
        let lease_id = LeaseId::new(lease_id_bytes);
        let lease_digest = take_bytes::<32>(&mut map, "lease_digest")?;
        let lease_epoch = take_u64(&mut map, "lease_epoch")?;
        let granted_ttl_ms = take_u64(&mut map, "granted_ttl_ms")?;
        let issuer_pk = take_bytes::<32>(&mut map, "issuer_pk")?;
        let holder_pk = take_bytes::<32>(&mut map, "holder_pk")?;
        let parent_digest = take_opt_bytes::<32>(&mut map, "parent_digest")?;
        let chain_depth_u64 = take_u64(&mut map, "chain_depth")?;
        let chain_depth =
            u8::try_from(chain_depth_u64).map_err(|_err| QuotaCapError::InvalidField {
                field: "chain_depth",
                detail: format!("chain_depth {chain_depth_u64} exceeds u8::MAX"),
            })?;
        let signature = take_bytes::<64>(&mut map, "signature")?;

        if let Some((extra, _)) = map.into_iter().next() {
            return Err(QuotaCapError::UnknownField { field: extra });
        }

        let token = Self {
            version,
            token_id,
            scope,
            limits,
            lease_id,
            lease_digest,
            lease_epoch,
            granted_ttl_ms,
            issuer_pk,
            holder_pk,
            parent_digest,
            chain_depth,
            signature,
        };
        Ok(token)
    }

    /// Deterministic domain-separated BLAKE3 digest covering the complete signed token.
    pub fn digest(&self) -> Result<[u8; 32], QuotaCapError> {
        let encoded = self.encode_canonical_cbor()?;
        let mut hasher = blake3::Hasher::new();
        hasher.update(QUOTA_CAP_DIGEST_DOMAIN);
        hasher.update(&encoded);
        Ok(*hasher.finalize().as_bytes())
    }

    /// Verify this single token's intrinsic fields, weak-key guards, and strict Ed25519 signature.
    pub fn verify_self(&self) -> Result<(), QuotaCapError> {
        if self.version != QUOTA_CAP_VERSION {
            return Err(QuotaCapError::UnsupportedVersion {
                found: self.version,
            });
        }
        validate_bounded_label(&self.token_id, "token_id", MAX_QUOTA_TOKEN_ID_BYTES)?;
        validate_bounded_label(&self.scope, "scope", MAX_QUOTA_SCOPE_BYTES)?;
        if self.limits.is_zero() {
            return Err(QuotaCapError::ZeroLimits);
        }
        if self.granted_ttl_ms == 0 {
            return Err(QuotaCapError::ZeroTtl);
        }
        if self.lease_id.is_zero() {
            return Err(QuotaCapError::InvalidField {
                field: "lease_id",
                detail: "lease_id cannot be all-zero".to_owned(),
            });
        }
        if self.lease_epoch == 0 {
            return Err(QuotaCapError::InvalidField {
                field: "lease_epoch",
                detail: "lease_epoch must be >= 1".to_owned(),
            });
        }
        if self.chain_depth > MAX_QUOTA_CHAIN_DEPTH {
            return Err(QuotaCapError::ChainDepthExceeded {
                depth: self.chain_depth,
                max_depth: MAX_QUOTA_CHAIN_DEPTH,
            });
        }
        if self.chain_depth == 0 && self.parent_digest.is_some() {
            return Err(QuotaCapError::RootHasParentDigest);
        }
        if self.chain_depth > 0 && self.parent_digest.is_none() {
            return Err(QuotaCapError::ParentDigestMismatch {
                depth: self.chain_depth,
            });
        }
        validate_pk(&self.issuer_pk, "issuer_pk")?;
        validate_pk(&self.holder_pk, "holder_pk")?;

        let preimage = self.signing_preimage()?;
        verify_ed25519_strict(&self.issuer_pk, "issuer_pk", &preimage, &self.signature).map_err(
            |err| match err {
                LeaseError::WeakKey { field } => QuotaCapError::WeakPublicKey { field },
                LeaseError::InvalidPublicKey { field } => QuotaCapError::InvalidPublicKey { field },
                _ => QuotaCapError::InvalidSignature {
                    depth: self.chain_depth,
                },
            },
        )
    }

    /// Additive bridge checking whether this token's `compute_fuel`, `storage_bytes`,
    /// and `concurrent_slots` ceilings fit within an [`AccountQuotas`] policy.
    pub const fn fits_account_quotas(&self, quotas: &AccountQuotas) -> bool {
        self.limits.compute_fuel <= quotas.max_fuel_per_second
            && self.limits.storage_bytes <= quotas.max_storage_bytes
            && self.limits.concurrent_slots <= quotas.max_worlds as u64
    }
}

/// Verify an entire root-to-leaf [`QuotaCapToken`] attenuation chain against a
/// trusted root key, bound [`LeaseToken`], local [`LocalLeaseWindow`],
/// [`LeaseFence`], revocation predicate, and caller-supplied `now_mono_ms`.
///
/// Enforces the effective leaf deadline:
/// `min(lease_window.deadline_mono_ms(), lease_window.granted_at_mono_ms().saturating_add(leaf.granted_ttl_ms))`
/// so an attenuated child token with a shorter TTL never rides a longer parent lease window.
pub fn verify_chain<'a, F>(
    chain: &'a [QuotaCapToken],
    trusted_root_pk: &[u8; 32],
    lease_token: &LeaseToken,
    lease_grantor_pk: &[u8; 32],
    lease_window: &LocalLeaseWindow,
    lease_fence: &LeaseFence,
    is_revoked: F,
    now_mono_ms: u64,
) -> Result<&'a QuotaCapToken, QuotaCapError>
where
    F: Fn(&LeaseId) -> bool,
{
    if chain.is_empty() {
        return Err(QuotaCapError::EmptyChain);
    }
    let max_chain_len = usize::from(MAX_QUOTA_CHAIN_DEPTH) + 1;
    if chain.len() > max_chain_len {
        return Err(QuotaCapError::ChainDepthExceeded {
            depth: u8::try_from(chain.len() - 1).unwrap_or(u8::MAX),
            max_depth: MAX_QUOTA_CHAIN_DEPTH,
        });
    }

    validate_pk(trusted_root_pk, "trusted_root_pk")?;
    validate_pk(lease_grantor_pk, "lease_grantor_pk")?;

    lease_token
        .verify_from_issuer(lease_grantor_pk)
        .map_err(QuotaCapError::InvalidLease)?;

    let expected_lease_id = lease_token.lease_id();
    if is_revoked(&expected_lease_id) {
        return Err(QuotaCapError::LeaseRevoked {
            lease_id: expected_lease_id,
        });
    }

    if let Err(err) = lease_fence.check_epoch(lease_token.epoch()) {
        return Err(match err {
            LeaseError::StaleEpoch { presented, active } => {
                QuotaCapError::StaleLeaseEpoch { presented, active }
            }
            other => QuotaCapError::InvalidLease(other),
        });
    }

    if lease_window.validate().is_err()
        || lease_window.granted_ttl_ms() > lease_token.granted_ttl_ms()
    {
        return Err(QuotaCapError::LeaseMismatch {
            field: "lease_window",
            depth: 0,
        });
    }

    let expected_lease_digest = lease_token
        .token_digest()
        .map_err(QuotaCapError::InvalidLease)?;
    let expected_lease_epoch = lease_token.epoch();
    let lease_ttl_ms = lease_token.granted_ttl_ms();

    let mut prev_digest: Option<[u8; 32]> = None;

    for (idx, token) in chain.iter().enumerate() {
        let expected_depth = u8::try_from(idx).unwrap_or(u8::MAX);
        if token.version != QUOTA_CAP_VERSION {
            return Err(QuotaCapError::UnsupportedVersion {
                found: token.version,
            });
        }
        validate_bounded_label(&token.token_id, "token_id", MAX_QUOTA_TOKEN_ID_BYTES)?;
        validate_bounded_label(&token.scope, "scope", MAX_QUOTA_SCOPE_BYTES)?;
        if token.limits.is_zero() {
            return Err(QuotaCapError::ZeroLimits);
        }
        if token.granted_ttl_ms == 0 {
            return Err(QuotaCapError::ZeroTtl);
        }
        if token.chain_depth != expected_depth {
            return Err(QuotaCapError::ChainDepthMismatch {
                expected: expected_depth,
                actual: token.chain_depth,
            });
        }
        validate_pk(&token.issuer_pk, "issuer_pk")?;
        validate_pk(&token.holder_pk, "holder_pk")?;

        let preimage = token.signing_preimage()?;
        verify_ed25519_strict(&token.issuer_pk, "issuer_pk", &preimage, &token.signature).map_err(
            |err| match err {
                LeaseError::WeakKey { field } => QuotaCapError::WeakPublicKey { field },
                LeaseError::InvalidPublicKey { field } => QuotaCapError::InvalidPublicKey { field },
                _ => QuotaCapError::InvalidSignature {
                    depth: expected_depth,
                },
            },
        )?;

        if token.lease_id != expected_lease_id {
            return Err(QuotaCapError::LeaseMismatch {
                field: "lease_id",
                depth: expected_depth,
            });
        }
        if token.lease_digest != expected_lease_digest {
            return Err(QuotaCapError::LeaseMismatch {
                field: "lease_digest",
                depth: expected_depth,
            });
        }
        if token.lease_epoch != expected_lease_epoch {
            return Err(QuotaCapError::LeaseMismatch {
                field: "lease_epoch",
                depth: expected_depth,
            });
        }
        if token.granted_ttl_ms > lease_ttl_ms {
            return Err(QuotaCapError::TtlExceedsLease {
                token_ttl_ms: token.granted_ttl_ms,
                lease_ttl_ms,
            });
        }

        if idx == 0 {
            if token.parent_digest.is_some() {
                return Err(QuotaCapError::RootHasParentDigest);
            }
            if token.issuer_pk != *trusted_root_pk {
                return Err(QuotaCapError::UntrustedRootIssuer);
            }
        } else {
            let prev = &chain[idx - 1];
            if token.parent_digest != prev_digest {
                return Err(QuotaCapError::ParentDigestMismatch {
                    depth: expected_depth,
                });
            }
            if token.issuer_pk != prev.holder_pk {
                return Err(QuotaCapError::IssuerChainMismatch {
                    depth: expected_depth,
                });
            }
            if !is_valid_subscope(&prev.scope, &token.scope) {
                return Err(QuotaCapError::ScopeWidening {
                    parent_scope: prev.scope.clone(),
                    child_scope: token.scope.clone(),
                });
            }
            if let Some((dimension, child, parent)) =
                token.limits.first_exceeding_dimension(&prev.limits)
            {
                return Err(QuotaCapError::LimitWidening {
                    dimension,
                    parent,
                    child,
                });
            }
            if token.granted_ttl_ms > prev.granted_ttl_ms {
                return Err(QuotaCapError::TtlWidening {
                    parent_ttl_ms: prev.granted_ttl_ms,
                    child_ttl_ms: token.granted_ttl_ms,
                });
            }
        }

        prev_digest = Some(token.digest()?);
    }

    let leaf = chain.last().ok_or(QuotaCapError::EmptyChain)?;

    if now_mono_ms < lease_window.granted_at_mono_ms() {
        return Err(QuotaCapError::ClockBeforeWindowAnchor {
            anchor_mono_ms: lease_window.granted_at_mono_ms(),
            now_mono_ms,
        });
    }

    // Effective leaf deadline: never rides a parent lease longer than leaf.granted_ttl_ms!
    let leaf_deadline = lease_window
        .granted_at_mono_ms()
        .saturating_add(leaf.granted_ttl_ms);
    let effective_deadline = lease_window.deadline_mono_ms().min(leaf_deadline);

    if lease_window.is_expired(now_mono_ms) || now_mono_ms >= effective_deadline {
        return Err(QuotaCapError::LeaseExpired {
            now_mono_ms,
            deadline_mono_ms: effective_deadline,
        });
    }

    Ok(leaf)
}

fn take_u64(map: &mut BTreeMap<String, Value>, field: &'static str) -> Result<u64, QuotaCapError> {
    match map.remove(field) {
        Some(Value::UInt(v)) => Ok(v),
        Some(_) => Err(QuotaCapError::InvalidField {
            field,
            detail: "expected unsigned integer".to_owned(),
        }),
        None => Err(QuotaCapError::MissingField { field }),
    }
}

fn take_text(
    map: &mut BTreeMap<String, Value>,
    field: &'static str,
) -> Result<String, QuotaCapError> {
    match map.remove(field) {
        Some(Value::Text(s)) => Ok(s),
        Some(_) => Err(QuotaCapError::InvalidField {
            field,
            detail: "expected UTF-8 text string".to_owned(),
        }),
        None => Err(QuotaCapError::MissingField { field }),
    }
}

fn take_bytes<const N: usize>(
    map: &mut BTreeMap<String, Value>,
    field: &'static str,
) -> Result<[u8; N], QuotaCapError> {
    match map.remove(field) {
        Some(Value::Bytes(bytes)) => {
            let len = bytes.len();
            bytes
                .try_into()
                .map_err(|_err| QuotaCapError::InvalidField {
                    field,
                    detail: format!("expected {N} bytes, got {len}"),
                })
        }
        Some(_) => Err(QuotaCapError::InvalidField {
            field,
            detail: format!("expected {N}-byte CBOR byte string"),
        }),
        None => Err(QuotaCapError::MissingField { field }),
    }
}

fn take_opt_bytes<const N: usize>(
    map: &mut BTreeMap<String, Value>,
    field: &'static str,
) -> Result<Option<[u8; N]>, QuotaCapError> {
    match map.remove(field) {
        None => Ok(None),
        Some(Value::Bytes(bytes)) => {
            let len = bytes.len();
            let arr: [u8; N] = bytes
                .try_into()
                .map_err(|_err| QuotaCapError::InvalidField {
                    field,
                    detail: format!("expected {N} bytes, got {len}"),
                })?;
            Ok(Some(arr))
        }
        Some(_) => Err(QuotaCapError::InvalidField {
            field,
            detail: format!("expected {N}-byte CBOR byte string when present (null is forbidden)"),
        }),
    }
}

fn take_limits(map: &mut BTreeMap<String, Value>) -> Result<ResourceVector, QuotaCapError> {
    let entries = match map.remove("limits") {
        Some(Value::Map(entries)) => entries,
        Some(_) => {
            return Err(QuotaCapError::InvalidField {
                field: "limits",
                detail: "expected canonical CBOR map of 6 resource dimensions".to_owned(),
            });
        }
        None => return Err(QuotaCapError::MissingField { field: "limits" }),
    };
    let mut sub = BTreeMap::new();
    for (k, v) in entries {
        let Value::Text(name) = k else {
            return Err(QuotaCapError::InvalidField {
                field: "limits",
                detail: "limits keys must be UTF-8 text strings".to_owned(),
            });
        };
        if !LIMITS_KEYS.contains(&name.as_str()) {
            return Err(QuotaCapError::UnknownField { field: name });
        }
        if sub.insert(name.clone(), v).is_some() {
            return Err(QuotaCapError::InvalidField {
                field: "limits",
                detail: format!("duplicate limits key `{name}`"),
            });
        }
    }
    let vector = ResourceVector {
        compute_fuel: take_u64(&mut sub, "compute_fuel")?,
        memory_bytes: take_u64(&mut sub, "memory_bytes")?,
        storage_bytes: take_u64(&mut sub, "storage_bytes")?,
        ingress_bandwidth_bps: take_u64(&mut sub, "ingress_bandwidth_bps")?,
        egress_bandwidth_bps: take_u64(&mut sub, "egress_bandwidth_bps")?,
        concurrent_slots: take_u64(&mut sub, "concurrent_slots")?,
    };
    if let Some((extra, _)) = sub.into_iter().next() {
        return Err(QuotaCapError::UnknownField { field: extra });
    }
    Ok(vector)
}
