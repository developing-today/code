//! Weak-key-guarded multi-scalar batch Ed25519 verification for `id.journal/v1`
//! (`IDEA-0558`, Track H §1.2 Cliff 2).
//!
//! ## Why Weak-Key Filtering Is Mandatory Before Batching
//!
//! Standard Ed25519 batch verification omits small-order checks on public keys
//! and signature `R` components. If a forged signature under a small-order
//! (torsion) public key (`VerifyingKey::is_weak() == true`) enters two distinct
//! valid batches, there is a ~21% chance one batch passes while another fails,
//! breaking deterministic replay across peers.
//!
//! This module enforces strictness parity with [`VerifyingKey::verify_strict`]
//! while performing genuine Pippenger/Straus multi-scalar multiplication via
//! `curve25519_dalek::edwards::EdwardsPoint::optional_multiscalar_mul`:
//!
//! 1. **Pre-check every item BEFORE multi-scalar math:**
//!    - `VerifyingKey::from_bytes(pk)`, canonical encoding
//!      (`A.compress().to_bytes() == pk`), `!vk.is_weak()`, `!A.is_small_order()`,
//!      AND `A.is_torsion_free()` (cached per unique 32-byte key in each chunk;
//!      rejects all 8 `EIGHT_TORSION` weak keys and mixed-order `2L`/`4L`/`8L`
//!      keys immediately with [`JournalError::WeakKey`]).
//!    - `Scalar::from_canonical_bytes(s_bytes)` (rejects non-canonical `s >= L`).
//!    - `CompressedEdwardsY(r_bytes).decompress()`, canonical encoding
//!      (`R.compress().to_bytes() == r_bytes`), `!R.is_small_order()`, AND
//!      `R.is_torsion_free()`.
//!    - Because both `A_i` and `R_i` lie strictly in the prime-order subgroup
//!      `E[L] \ {O}`, every error residual `E_i = R_i + k_i * A_i - s_i * B`
//!      also lies strictly in `E[L]`, mathematically eliminating order-2/4/8
//!      torsion-pair cancellation across items in a chunk.
//! 2. **Transcript-bound non-zero 128-bit scalars `z_i`:**
//!    - Derived deterministically via `blake3::Hasher::new_derive_key("id/journal-ed25519-batch/v1")`
//!      absorbing chunk length, every `hram_i = SHA-512(R_i || A_i || M_i)`,
//!      AND every `s_i` (blocking the `s' = -z_1` batch malleability attack).
//!    - Mapped to non-zero 128-bit scalars (`0 -> 1`).
//! 3. **Single multi-scalar identity check per chunk (`1..=256`, default `128`):**
//!    `(-∑ z_i * s_i) * B + ∑ z_i * R_i + ∑ (z_i * k_i) * A_i == O`.
//! 4. **Deterministic bisected `verify_strict` fallback:**
//!    If the multi-scalar check fails, binary bisection locates the **exact
//!    first failing index** deterministically via `verify_strict`.

use std::collections::{BTreeMap, BTreeSet};
use std::iter::once;

use curve25519_dalek::constants::ED25519_BASEPOINT_POINT;
use curve25519_dalek::edwards::{CompressedEdwardsY, EdwardsPoint};
use curve25519_dalek::scalar::Scalar;
use curve25519_dalek::traits::{IsIdentity as _, VartimeMultiscalarMul as _};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest as _, Sha512};

use super::journal::{
    JOURNAL_CHECKPOINT_DOMAIN, JOURNAL_ENTRY_DOMAIN, JournalCheckpoint, JournalEntry, JournalError,
    OpenedJournalCheckpoint, OpenedJournalEntry, OpenedJournalGenesis, witness_preimage,
};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::HashProfile;
use crate::signed_envelope::{Envelope, EnvelopeError};

/// Default chunk size for multi-scalar Ed25519 batch verification (`IDEA-0558`).
pub const DEFAULT_ED25519_BATCH_SIZE: usize = 128;

/// Minimum chunk size for batch verification.
pub const MIN_ED25519_BATCH_SIZE: usize = 1;

/// Maximum chunk size for batch verification (`64..=256` target window).
pub const MAX_ED25519_BATCH_SIZE: usize = 256;

/// BLAKE3 derive-key context for deterministic batch transcript scalars.
const BATCH_TRANSCRIPT_CONTEXT: &str = "id/journal-ed25519-batch/v1";

/// One Ed25519 signature verification item `(message, signature_bytes, public_key_bytes)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ed25519BatchItem<'a> {
    /// Exact message preimage bytes signed by `public_key`.
    pub message: &'a [u8],
    /// Raw 64-byte Ed25519 signature `(R || s)`.
    pub signature: &'a [u8; 64],
    /// Raw 32-byte compressed Ed25519 public key `A`.
    pub public_key: &'a [u8; 32],
}

/// Reason a single item in [`verify_ed25519_batch`] failed verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchVerifyFailureKind {
    /// Public key bytes failed Ed25519 curve decompression.
    BadKey,
    /// Public key is a weak (small-order / torsion) Ed25519 point.
    WeakKey,
    /// Signature failed canonical `s`, non-small-order `R`, or strict Ed25519 check.
    BadSignature,
}

/// Deterministic batch verification error naming the exact first failing index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchVerifyFailure {
    /// Zero-based index of the first invalid item in the input slice.
    pub index: usize,
    /// Exact reason item `index` failed.
    pub kind: BatchVerifyFailureKind,
}

fn validate_public_key_point(
    bytes: &[u8; 32],
) -> Result<(VerifyingKey, EdwardsPoint), BatchVerifyFailureKind> {
    let vk = VerifyingKey::from_bytes(bytes).map_err(|_err| BatchVerifyFailureKind::BadKey)?;
    let a_point = CompressedEdwardsY(*bytes)
        .decompress()
        .ok_or(BatchVerifyFailureKind::BadKey)?;
    if a_point.compress().to_bytes() != *bytes {
        return Err(BatchVerifyFailureKind::BadKey);
    }
    if vk.is_weak() || a_point.is_small_order() || !a_point.is_torsion_free() {
        return Err(BatchVerifyFailureKind::WeakKey);
    }
    Ok((vk, a_point))
}

/// Validate a 32-byte Ed25519 public key for journal admission (`IDEA-0558`).
///
/// Rejects invalid or non-canonical curve encodings (`JournalError::InvalidField`),
/// all 8 small-order / torsion weak keys (`VerifyingKey::is_weak()`), and any
/// mixed-order point with a non-trivial torsion component (`!is_torsion_free()` ->
/// [`JournalError::WeakKey`]).
pub fn validate_ed25519_public_key(
    bytes: &[u8; 32],
    field: &'static str,
) -> Result<VerifyingKey, JournalError> {
    validate_public_key_point(bytes)
        .map(|(vk, _point)| vk)
        .map_err(|kind| match kind {
            BatchVerifyFailureKind::WeakKey => JournalError::WeakKey { field },
            BatchVerifyFailureKind::BadKey | BatchVerifyFailureKind::BadSignature => {
                JournalError::InvalidField {
                    field,
                    detail: "contains invalid or non-canonical Ed25519 public key".to_owned(),
                }
            }
        })
}

/// Pre-validated item ready for multi-scalar batch verification.
struct PrecheckedItem<'a> {
    message: &'a [u8],
    signature: &'a [u8; 64],
    vk: VerifyingKey,
    a_point: EdwardsPoint,
    r_point: EdwardsPoint,
    s_bytes: [u8; 32],
    s_scalar: Scalar,
    hram: [u8; 64],
    k_scalar: Scalar,
}

/// Verify a batch of Ed25519 signatures using [`DEFAULT_ED25519_BATCH_SIZE`] (`128`).
///
/// Enforces mandatory weak-key pre-filtering, strict `R`/`s` checks, genuine
/// `VartimeMultiscalarMul` multi-scalar verification, and deterministic
/// bisected `verify_strict` fallback on failure.
pub fn verify_ed25519_batch(items: &[Ed25519BatchItem<'_>]) -> Result<(), BatchVerifyFailure> {
    verify_ed25519_batch_with_chunk_size(items, DEFAULT_ED25519_BATCH_SIZE)
}

/// Verify a batch of Ed25519 signatures with an explicit chunk size clamped to
/// the range from [`MIN_ED25519_BATCH_SIZE`] to [`MAX_ED25519_BATCH_SIZE`].
pub fn verify_ed25519_batch_with_chunk_size(
    items: &[Ed25519BatchItem<'_>],
    chunk_size: usize,
) -> Result<(), BatchVerifyFailure> {
    if items.is_empty() {
        return Ok(());
    }
    let effective_chunk = chunk_size.clamp(MIN_ED25519_BATCH_SIZE, MAX_ED25519_BATCH_SIZE);

    for (chunk_idx, chunk) in items.chunks(effective_chunk).enumerate() {
        let base_index = chunk_idx * effective_chunk;
        verify_chunk(chunk, base_index)?;
    }
    Ok(())
}

fn verify_chunk(
    chunk: &[Ed25519BatchItem<'_>],
    base_index: usize,
) -> Result<(), BatchVerifyFailure> {
    // Step 1: Mandatory pre-checks BEFORE any multi-scalar math.
    // Reject invalid/non-canonical keys, ALL weak/non-torsion-free keys,
    // non-canonical `s`, and invalid/non-canonical/small-order/non-torsion-free
    // `R` deterministically at the exact first failing index.
    let mut key_cache: BTreeMap<[u8; 32], (VerifyingKey, EdwardsPoint)> = BTreeMap::new();
    let mut prechecked = Vec::with_capacity(chunk.len());
    for (offset, item) in chunk.iter().enumerate() {
        let idx = base_index + offset;
        let (vk, a_point) = if let Some(cached) = key_cache.get(item.public_key) {
            *cached
        } else {
            let validated = validate_public_key_point(item.public_key)
                .map_err(|kind| BatchVerifyFailure { index: idx, kind })?;
            key_cache.insert(*item.public_key, validated);
            validated
        };

        let mut r_bytes = [0u8; 32];
        r_bytes.copy_from_slice(&item.signature[..32]);
        let mut s_bytes = [0u8; 32];
        s_bytes.copy_from_slice(&item.signature[32..]);

        let s_scalar = Option::<Scalar>::from(Scalar::from_canonical_bytes(s_bytes)).ok_or(
            BatchVerifyFailure {
                index: idx,
                kind: BatchVerifyFailureKind::BadSignature,
            },
        )?;
        let r_point = CompressedEdwardsY(r_bytes)
            .decompress()
            .ok_or(BatchVerifyFailure {
                index: idx,
                kind: BatchVerifyFailureKind::BadSignature,
            })?;
        if r_point.compress().to_bytes() != r_bytes {
            return Err(BatchVerifyFailure {
                index: idx,
                kind: BatchVerifyFailureKind::BadSignature,
            });
        }
        if r_point.is_small_order() {
            return Err(BatchVerifyFailure {
                index: idx,
                kind: BatchVerifyFailureKind::BadSignature,
            });
        }
        if !r_point.is_torsion_free() {
            return Err(BatchVerifyFailure {
                index: idx,
                kind: BatchVerifyFailureKind::BadSignature,
            });
        }

        // Fast-path single item directly to verify_strict after pre-checks.
        if chunk.len() == 1 {
            return vk
                .verify_strict(item.message, &Signature::from_bytes(item.signature))
                .map_err(|_err| BatchVerifyFailure {
                    index: idx,
                    kind: BatchVerifyFailureKind::BadSignature,
                });
        }

        let mut sha = Sha512::new();
        sha.update(r_bytes);
        sha.update(item.public_key);
        sha.update(item.message);
        let digest = sha.finalize();
        let mut hram = [0u8; 64];
        hram.copy_from_slice(&digest);
        let k_scalar = Scalar::from_bytes_mod_order_wide(&hram);

        prechecked.push(PrecheckedItem {
            message: item.message,
            signature: item.signature,
            vk,
            a_point,
            r_point,
            s_bytes,
            s_scalar,
            hram,
            k_scalar,
        });
    }

    // Step 2: Genuine Pippenger/Straus multi-scalar batch verification.
    if verify_prechecked_multiscalar(&prechecked) {
        return Ok(());
    }

    // Step 3: Deterministic bisected verify_strict fallback pinpointing the
    // exact first failing index in ascending order.
    let rel_idx = bisect_first_invalid(&prechecked);
    Err(BatchVerifyFailure {
        index: base_index + rel_idx,
        kind: BatchVerifyFailureKind::BadSignature,
    })
}

fn verify_prechecked_multiscalar(items: &[PrecheckedItem<'_>]) -> bool {
    if items.is_empty() {
        return true;
    }
    if items.len() == 1 {
        let item = &items[0];
        return item
            .vk
            .verify_strict(item.message, &Signature::from_bytes(item.signature))
            .is_ok();
    }

    // Derive deterministic non-zero 128-bit transcript scalars bound to chunk
    // length, every hram_i, AND every s_i (blocking s' = -z_1 malleability).
    let mut hasher = blake3::Hasher::new_derive_key(BATCH_TRANSCRIPT_CONTEXT);
    hasher.update(&(items.len() as u64).to_le_bytes());
    for item in items {
        hasher.update(&item.hram);
        hasher.update(&item.s_bytes);
    }
    let mut xof = hasher.finalize_xof();

    let mut zs = Vec::with_capacity(items.len());
    let mut z_ks = Vec::with_capacity(items.len());
    let mut b_coeff = Scalar::ZERO;

    for item in items {
        let mut buf = [0u8; 16];
        xof.fill(&mut buf);
        // Non-zero 128-bit transcript scalar; because both A_i and R_i lie
        // strictly in prime-order subgroup E[L], every residual lies in E[L]
        // and no order-2/4/8 torsion cancellation is possible.
        let raw = u128::from_le_bytes(buf);
        let z = Scalar::from(if raw == 0 { 1u128 } else { raw });
        b_coeff += z * item.s_scalar;
        z_ks.push(z * item.k_scalar);
        zs.push(z);
    }

    let scalars = once(-b_coeff).chain(zs).chain(z_ks);
    let points = once(Some(ED25519_BASEPOINT_POINT))
        .chain(items.iter().map(|item| Some(item.r_point)))
        .chain(items.iter().map(|item| Some(item.a_point)));

    EdwardsPoint::optional_multiscalar_mul(scalars, points).is_some_and(|pt| pt.is_identity())
}

fn bisect_first_invalid(items: &[PrecheckedItem<'_>]) -> usize {
    if items.len() <= 2 {
        for (idx, item) in items.iter().enumerate() {
            if item
                .vk
                .verify_strict(item.message, &Signature::from_bytes(item.signature))
                .is_err()
            {
                return idx;
            }
        }
        return 0;
    }

    let mid = items.len() / 2;
    if !verify_prechecked_multiscalar(&items[..mid]) {
        return bisect_first_invalid(&items[..mid]);
    }
    if !verify_prechecked_multiscalar(&items[mid..]) {
        return mid + bisect_first_invalid(&items[mid..]);
    }

    // Fail-closed linear verify_strict fallback if both sub-batches unexpectedly passed.
    for (idx, item) in items.iter().enumerate() {
        if item
            .vk
            .verify_strict(item.message, &Signature::from_bytes(item.signature))
            .is_err()
        {
            return idx;
        }
    }
    0
}

fn map_batch_failure_for_envelope(failure: BatchVerifyFailure) -> JournalError {
    let source = match failure.kind {
        BatchVerifyFailureKind::BadKey => JournalError::Envelope(EnvelopeError::BadKey),
        BatchVerifyFailureKind::WeakKey => JournalError::WeakKey { field: "body.key" },
        BatchVerifyFailureKind::BadSignature => JournalError::Envelope(EnvelopeError::BadSignature),
    };
    JournalError::BatchItemFailed {
        index: failure.index,
        source: Box::new(source),
    }
}

/// Batch-verify and open a slice of [`JournalEntry`] envelopes using
/// [`DEFAULT_ED25519_BATCH_SIZE`] (`128`), preserving exact per-item
/// deterministic failure semantics (`IDEA-0558`).
pub fn open_entries_batch(
    envelopes: Vec<Envelope>,
    dispatch: &ProfileDispatch,
) -> Result<Vec<OpenedJournalEntry>, JournalError> {
    open_entries_batch_with_chunk_size(envelopes, dispatch, DEFAULT_ED25519_BATCH_SIZE)
}

/// Batch-verify and open [`JournalEntry`] envelopes with an explicit batch
/// chunk size clamped to `1..=256`.
pub fn open_entries_batch_with_chunk_size(
    envelopes: Vec<Envelope>,
    dispatch: &ProfileDispatch,
    chunk_size: usize,
) -> Result<Vec<OpenedJournalEntry>, JournalError> {
    if envelopes.is_empty() {
        return Ok(Vec::new());
    }

    let mut preimages: Vec<Vec<u8>> = Vec::with_capacity(envelopes.len());
    for (index, envelope) in envelopes.iter().enumerate() {
        if envelope.body.domain != JOURNAL_ENTRY_DOMAIN {
            return Err(JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::WrongDomain(envelope.body.domain.clone())),
            });
        }
        validate_ed25519_public_key(&envelope.body.key, "body.key").map_err(|source| {
            JournalError::BatchItemFailed {
                index,
                source: Box::new(source),
            }
        })?;
        envelope
            .verify_metadata_and_payload(dispatch)
            .map_err(|err| JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::Envelope(err)),
            })?;
        let preimage =
            envelope
                .signature_preimage_bytes()
                .map_err(|err| JournalError::BatchItemFailed {
                    index,
                    source: Box::new(JournalError::Envelope(err)),
                })?;
        preimages.push(preimage);
    }

    let batch_items: Vec<Ed25519BatchItem<'_>> = envelopes
        .iter()
        .zip(preimages.iter())
        .map(|(env, msg)| Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &env.signature,
            public_key: &env.body.key,
        })
        .collect();
    verify_ed25519_batch_with_chunk_size(&batch_items, chunk_size)
        .map_err(map_batch_failure_for_envelope)?;

    let mut opened = Vec::with_capacity(envelopes.len());
    for (index, envelope) in envelopes.into_iter().enumerate() {
        let entry = JournalEntry::from_payload(&envelope.payload).map_err(|source| {
            JournalError::BatchItemFailed {
                index,
                source: Box::new(source),
            }
        })?;
        if envelope.body.subject != Some(*entry.journal_id.content_id()) {
            return Err(JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::InvalidField {
                    field: "body.subject",
                    detail: "envelope subject must match entry journal_id".to_owned(),
                }),
            });
        }
        let id = envelope.id(HashProfile::RawBlake3_256).map_err(|err| {
            JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::Envelope(err)),
            }
        })?;
        opened.push(OpenedJournalEntry {
            id,
            entry,
            envelope,
        });
    }
    Ok(opened)
}

/// Batch-verify and open [`JournalCheckpoint`] envelopes using
/// [`DEFAULT_ED25519_BATCH_SIZE`] (`128`).
pub fn open_checkpoints_batch(
    envelopes: Vec<Envelope>,
    dispatch: &ProfileDispatch,
) -> Result<Vec<OpenedJournalCheckpoint>, JournalError> {
    open_checkpoints_batch_with_chunk_size(envelopes, dispatch, DEFAULT_ED25519_BATCH_SIZE)
}

/// Batch-verify and open [`JournalCheckpoint`] envelopes with an explicit
/// chunk size clamped to `1..=256`.
pub fn open_checkpoints_batch_with_chunk_size(
    envelopes: Vec<Envelope>,
    dispatch: &ProfileDispatch,
    chunk_size: usize,
) -> Result<Vec<OpenedJournalCheckpoint>, JournalError> {
    if envelopes.is_empty() {
        return Ok(Vec::new());
    }

    let mut preimages: Vec<Vec<u8>> = Vec::with_capacity(envelopes.len());
    for (index, envelope) in envelopes.iter().enumerate() {
        if envelope.body.domain != JOURNAL_CHECKPOINT_DOMAIN {
            return Err(JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::WrongDomain(envelope.body.domain.clone())),
            });
        }
        validate_ed25519_public_key(&envelope.body.key, "body.key").map_err(|source| {
            JournalError::BatchItemFailed {
                index,
                source: Box::new(source),
            }
        })?;
        envelope
            .verify_metadata_and_payload(dispatch)
            .map_err(|err| JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::Envelope(err)),
            })?;
        let preimage =
            envelope
                .signature_preimage_bytes()
                .map_err(|err| JournalError::BatchItemFailed {
                    index,
                    source: Box::new(JournalError::Envelope(err)),
                })?;
        preimages.push(preimage);
    }

    let batch_items: Vec<Ed25519BatchItem<'_>> = envelopes
        .iter()
        .zip(preimages.iter())
        .map(|(env, msg)| Ed25519BatchItem {
            message: msg.as_slice(),
            signature: &env.signature,
            public_key: &env.body.key,
        })
        .collect();
    verify_ed25519_batch_with_chunk_size(&batch_items, chunk_size)
        .map_err(map_batch_failure_for_envelope)?;

    let mut opened = Vec::with_capacity(envelopes.len());
    for (index, envelope) in envelopes.into_iter().enumerate() {
        let checkpoint = JournalCheckpoint::from_payload(&envelope.payload).map_err(|source| {
            JournalError::BatchItemFailed {
                index,
                source: Box::new(source),
            }
        })?;
        if envelope.body.subject != Some(*checkpoint.journal_id.content_id()) {
            return Err(JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::InvalidField {
                    field: "body.subject",
                    detail: "envelope subject must match checkpoint journal_id".to_owned(),
                }),
            });
        }
        let id = envelope.id(HashProfile::RawBlake3_256).map_err(|err| {
            JournalError::BatchItemFailed {
                index,
                source: Box::new(JournalError::Envelope(err)),
            }
        })?;
        opened.push(OpenedJournalCheckpoint {
            id,
            checkpoint,
            envelope,
        });
    }
    Ok(opened)
}

/// Batch-verify witness quorum attestations across one or more
/// [`OpenedJournalCheckpoint`] records against `genesis` (`IDEA-0558`).
pub fn verify_checkpoint_attestations_batch(
    checkpoints: &[OpenedJournalCheckpoint],
    genesis: &OpenedJournalGenesis,
) -> Result<(), JournalError> {
    if checkpoints.is_empty() {
        return Ok(());
    }

    let policy = &genesis.genesis.checkpoint_policy;
    if policy.quorum_m == 0 {
        return Err(JournalError::InsufficientQuorum {
            required: 1,
            verified: 0,
        });
    }

    let mut preimages: Vec<Vec<u8>> = Vec::new();
    let mut sig_refs: Vec<(&[u8; 64], &[u8; 32])> = Vec::new();

    for cp in checkpoints {
        if cp.checkpoint.journal_id != genesis.id {
            return Err(JournalError::JournalMismatch {
                expected: genesis.id,
                found: cp.checkpoint.journal_id,
            });
        }
        cp.checkpoint.validate()?;

        let digest = cp.checkpoint.attestation_digest();
        let preimage = witness_preimage(&digest);
        let mut seen_keys = BTreeSet::new();

        for att in &cp.checkpoint.witness_sigs {
            if !policy.witness_keys.contains(&att.key) {
                return Err(JournalError::BadWitnessKey);
            }
            if !seen_keys.insert(att.key) {
                return Err(JournalError::DuplicateWitness);
            }
            validate_ed25519_public_key(&att.key, "witness_attestation.key").map_err(|err| {
                match err {
                    JournalError::WeakKey { field } => JournalError::WeakKey { field },
                    _ => JournalError::BadWitnessKey,
                }
            })?;
            preimages.push(preimage.clone());
            sig_refs.push((&att.signature, &att.key));
        }

        if seen_keys.len() < usize::from(policy.quorum_m) {
            return Err(JournalError::InsufficientQuorum {
                required: policy.quorum_m,
                verified: seen_keys.len(),
            });
        }
    }

    let batch_items: Vec<Ed25519BatchItem<'_>> = preimages
        .iter()
        .zip(sig_refs.iter())
        .map(|(msg, (sig, key))| Ed25519BatchItem {
            message: msg.as_slice(),
            signature: sig,
            public_key: key,
        })
        .collect();

    verify_ed25519_batch(&batch_items).map_err(|failure| match failure.kind {
        BatchVerifyFailureKind::BadKey => JournalError::BadWitnessKey,
        BatchVerifyFailureKind::WeakKey => JournalError::WeakKey {
            field: "witness_attestation.key",
        },
        BatchVerifyFailureKind::BadSignature => JournalError::BadWitnessSignature,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::canonical_cbor::{Value, encode_canonical};
    use crate::graph::journal::{
        CheckpointTrustPolicy, JournalCheckpointPolicy, JournalGenesis, JournalMode,
        JournalPayload, JournalScope, JournalStatus, WitnessAttestation, WriterSetSpec,
        fold_strict_chain, open_checkpoint, open_entry, open_genesis,
    };
    use crate::id_shape::ContentId;
    use crate::signed_envelope::{Body, LogicalGraphId, PayloadId, SUITE_ED25519};
    use curve25519_dalek::constants::EIGHT_TORSION;
    use ed25519_dalek::{Signer as _, SigningKey};

    fn test_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn inline_cbor(n: u64) -> JournalPayload {
        JournalPayload::InlineCbor(encode_canonical(&Value::UInt(n)).unwrap())
    }

    fn app_hash() -> ContentId {
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"test-app-module").unwrap()
    }

    /// Construct a real Ed25519 weak-key forgery under `EIGHT_TORSION[4]` (order 2)
    /// that PASSES non-strict `VerifyingKey::verify(msg, &sig)`!
    fn forge_order2_weak_signature(msg: &[u8]) -> ([u8; 32], [u8; 64]) {
        let a_point = EIGHT_TORSION[4];
        let pk_bytes = a_point.compress().to_bytes();
        let vk = VerifyingKey::from_bytes(&pk_bytes).unwrap();
        assert!(vk.is_weak());

        for ctr in 1u64..100 {
            let s = Scalar::from(ctr);
            let r_point = s * ED25519_BASEPOINT_POINT - a_point;
            let r_bytes = r_point.compress().to_bytes();

            let mut sha = Sha512::new();
            sha.update(r_bytes);
            sha.update(pk_bytes);
            sha.update(msg);
            let digest = sha.finalize();
            let mut hram = [0u8; 64];
            hram.copy_from_slice(&digest);
            let k = Scalar::from_bytes_mod_order_wide(&hram);

            // Check s*B == R + k*A, which holds whenever k is odd (k*A == A).
            if k * a_point == a_point {
                let mut sig_bytes = [0u8; 64];
                sig_bytes[..32].copy_from_slice(&r_bytes);
                sig_bytes[32..].copy_from_slice(&s.to_bytes());
                let sig = Signature::from_bytes(&sig_bytes);
                assert!(
                    vk.verify_strict(msg, &sig).is_err(),
                    "verify_strict must reject order-2 key"
                );
                assert!(
                    ed25519_dalek::Verifier::verify(&vk, msg, &sig).is_ok(),
                    "constructed order-2 signature must pass non-strict verify"
                );
                return (pk_bytes, sig_bytes);
            }
        }
        panic!("failed to find odd k for order-2 weak-key forgery");
    }

    fn forged_envelope_for_domain(
        domain: &str,
        payload: Vec<u8>,
        subject: Option<ContentId>,
    ) -> Envelope {
        let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
        let mut body = Body {
            domain: domain.to_owned(),
            context: "ctx".to_owned(),
            subject,
            graph: Some(LogicalGraphId::new([1u8; 32])),
            predecessor: None,
            signer_id: "forger".to_owned(),
            key: EIGHT_TORSION[4].compress().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        };
        let dummy_env = Envelope {
            body: body.clone(),
            payload: payload.clone(),
            signature: [0u8; 64],
        };
        let preimage = dummy_env.signature_preimage_bytes().unwrap();
        let (pk_bytes, sig_bytes) = forge_order2_weak_signature(&preimage);
        body.key = pk_bytes;
        Envelope {
            body,
            payload,
            signature: sig_bytes,
        }
    }

    #[test]
    fn all_eight_torsion_weak_keys_rejected_across_every_admission_and_verify_path() {
        let dispatch = ProfileDispatch::default();
        let good_writer = test_key(1);
        let good_witness = test_key(2);
        let graph = LogicalGraphId::new([1u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "world-1".to_owned(),
                run_id: "run-1".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: app_hash(),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([good_writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 1,
                witness_keys: BTreeSet::from([good_witness.verifying_key().to_bytes()]),
            },
        };
        let opened_genesis = genesis.sign(graph, "ctx", "w", &good_writer).unwrap();

        for (i, torsion_point) in EIGHT_TORSION.iter().enumerate() {
            let weak_bytes = torsion_point.compress().to_bytes();
            let vk = VerifyingKey::from_bytes(&weak_bytes)
                .expect("every EIGHT_TORSION point is a valid compressed Edwards point");
            assert!(vk.is_weak(), "EIGHT_TORSION[{i}] must report is_weak()");

            // 1. WriterSetSpec::validate
            let bad_ws = WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([weak_bytes]),
            };
            assert_eq!(
                bad_ws.validate(JournalMode::StrictChain),
                Err(JournalError::WeakKey {
                    field: "writer_set.writers"
                }),
                "WriterSetSpec must reject EIGHT_TORSION[{i}]"
            );

            // 2. JournalCheckpointPolicy::validate
            let bad_policy = JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 1,
                witness_keys: BTreeSet::from([weak_bytes]),
            };
            assert_eq!(
                bad_policy.validate(),
                Err(JournalError::WeakKey {
                    field: "checkpoint_policy.witness_keys"
                }),
                "JournalCheckpointPolicy must reject EIGHT_TORSION[{i}]"
            );

            // 3. JournalCheckpoint::validate
            let bad_cp = JournalCheckpoint {
                journal_id: opened_genesis.id,
                checkpoint_seq: 1,
                entry_id: opened_genesis.id,
                prev_checkpoint_id: None,
                chain_acc_hash: [0u8; 32],
                state_snapshot: None,
                witness_sigs: vec![WitnessAttestation {
                    key: weak_bytes,
                    signature: [0u8; 64],
                }],
            };
            assert_eq!(
                bad_cp.validate(),
                Err(JournalError::WeakKey {
                    field: "witness_sigs.key"
                }),
                "JournalCheckpoint::validate must reject EIGHT_TORSION[{i}]"
            );

            // 4. WitnessAttestation::verify
            let bad_att = WitnessAttestation {
                key: weak_bytes,
                signature: [0u8; 64],
            };
            assert_eq!(
                bad_att.verify(&[7u8; 32]),
                Err(JournalError::WeakKey {
                    field: "witness_attestation.key"
                }),
                "WitnessAttestation::verify must reject EIGHT_TORSION[{i}]"
            );

            // 5. verify_ed25519_batch
            let batch_res = verify_ed25519_batch(&[Ed25519BatchItem {
                message: b"msg",
                signature: &[0u8; 64],
                public_key: &weak_bytes,
            }]);
            assert_eq!(
                batch_res,
                Err(BatchVerifyFailure {
                    index: 0,
                    kind: BatchVerifyFailureKind::WeakKey
                }),
                "verify_ed25519_batch must reject EIGHT_TORSION[{i}]"
            );
        }

        // Real order-2 weak-key forgery that passes non-strict VerifyingKey::verify!
        let genesis_payload = genesis.payload_bytes().unwrap();
        let forged_gen_env = forged_envelope_for_domain(
            crate::graph::journal::JOURNAL_GENESIS_DOMAIN,
            genesis_payload,
            None,
        );
        assert_eq!(forged_gen_env.verify(&dispatch), Err(EnvelopeError::BadKey));
        assert_eq!(
            open_genesis(forged_gen_env, &dispatch),
            Err(JournalError::WeakKey { field: "body.key" })
        );

        let entry = JournalEntry {
            journal_id: opened_genesis.id,
            seq: 1,
            prev: vec![opened_genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        };
        let entry_payload = entry.payload_bytes().unwrap();
        let forged_entry_env = forged_envelope_for_domain(
            JOURNAL_ENTRY_DOMAIN,
            entry_payload,
            Some(*opened_genesis.id.content_id()),
        );
        assert_eq!(
            open_entry(forged_entry_env.clone(), &dispatch),
            Err(JournalError::WeakKey { field: "body.key" })
        );
        assert_eq!(
            open_entries_batch(vec![forged_entry_env], &dispatch),
            Err(JournalError::BatchItemFailed {
                index: 0,
                source: Box::new(JournalError::WeakKey { field: "body.key" })
            })
        );

        let cp = JournalCheckpoint {
            journal_id: opened_genesis.id,
            checkpoint_seq: 1,
            entry_id: opened_genesis.id,
            prev_checkpoint_id: None,
            chain_acc_hash: [0u8; 32],
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let cp_payload = cp.payload_bytes().unwrap();
        let forged_cp_env = forged_envelope_for_domain(
            JOURNAL_CHECKPOINT_DOMAIN,
            cp_payload,
            Some(*opened_genesis.id.content_id()),
        );
        assert_eq!(
            open_checkpoint(forged_cp_env.clone(), &dispatch),
            Err(JournalError::WeakKey { field: "body.key" })
        );
        assert_eq!(
            open_checkpoints_batch(vec![forged_cp_env], &dispatch),
            Err(JournalError::BatchItemFailed {
                index: 0,
                source: Box::new(JournalError::WeakKey { field: "body.key" })
            })
        );
    }

    #[test]
    fn non_canonical_s_and_small_order_r_rejected_deterministically() {
        let sk = test_key(11);
        let pk = sk.verifying_key().to_bytes();
        let msg = b"strict-check";
        let valid_sig = sk.sign(msg).to_bytes();

        // Non-canonical S (all 0xff bytes >= L).
        let mut bad_s = valid_sig;
        bad_s[32..].copy_from_slice(&[0xffu8; 32]);
        assert_eq!(
            verify_ed25519_batch(&[
                Ed25519BatchItem {
                    message: msg,
                    signature: &valid_sig,
                    public_key: &pk,
                },
                Ed25519BatchItem {
                    message: msg,
                    signature: &bad_s,
                    public_key: &pk,
                },
            ]),
            Err(BatchVerifyFailure {
                index: 1,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );

        // Small-order R (EIGHT_TORSION[0] = identity).
        let mut small_r = valid_sig;
        small_r[..32].copy_from_slice(&EIGHT_TORSION[0].compress().to_bytes());
        assert_eq!(
            verify_ed25519_batch(&[
                Ed25519BatchItem {
                    message: msg,
                    signature: &valid_sig,
                    public_key: &pk,
                },
                Ed25519BatchItem {
                    message: msg,
                    signature: &small_r,
                    public_key: &pk,
                },
            ]),
            Err(BatchVerifyFailure {
                index: 1,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );
    }

    #[test]
    fn multi_chunk_260_entries_batch_matches_serial_and_pinpoints_exact_index_100_of_100() {
        let dispatch = ProfileDispatch::default();
        let writer = test_key(21);
        let witness = test_key(22);
        let graph = LogicalGraphId::new([7u8; 32]);

        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "batch-bench".to_owned(),
                run_id: "run-260".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: app_hash(),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([writer.verifying_key().to_bytes()]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 1,
                witness_keys: BTreeSet::from([witness.verifying_key().to_bytes()]),
            },
        };
        let opened_genesis = genesis.sign(graph, "ctx", "w", &writer).unwrap();

        let total = 260usize;
        let mut envelopes = Vec::with_capacity(total);
        let mut prev_id = opened_genesis.id;

        for seq in 1..=(total as u64) {
            let entry = JournalEntry {
                journal_id: opened_genesis.id,
                seq,
                prev: vec![prev_id],
                skip_prev: None,
                writer_set_epoch: 0,
                payload: inline_cbor(seq),
            };
            let signed = entry.sign(graph, "ctx", "w", &writer).unwrap();
            prev_id = signed.id;
            envelopes.push(signed.envelope);
        }

        // Batch open across 3 chunks (128 + 128 + 4) matches serial open_entry byte-for-byte!
        let batch_opened = open_entries_batch(envelopes.clone(), &dispatch).unwrap();
        let serial_opened: Vec<OpenedJournalEntry> = envelopes
            .iter()
            .cloned()
            .map(|env| open_entry(env, &dispatch).unwrap())
            .collect();
        assert_eq!(batch_opened, serial_opened);

        let batch_fold = fold_strict_chain(
            &opened_genesis,
            &batch_opened,
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        )
        .unwrap();
        let serial_fold = fold_strict_chain(
            &opened_genesis,
            &serial_opened,
            None,
            None,
            None,
            CheckpointTrustPolicy::FullChainOnly,
        )
        .unwrap();
        assert!(matches!(
            batch_fold.status,
            JournalStatus::Clean { head_seq: 260, .. }
        ));
        assert_eq!(batch_fold, serial_fold);

        // Pinpoint exact failing index at chunk boundaries 0, 127, 128, 259 across 100/100 runs!
        for bad_idx in [0usize, 127, 128, 259] {
            let mut tampered = envelopes.clone();
            // Swap a valid signature from a neighboring entry so it passes R/S pre-checks
            // and MUST be caught by multi-scalar math + bisected verify_strict fallback!
            let donor_idx = if bad_idx == 0 { 1 } else { bad_idx - 1 };
            tampered[bad_idx].signature = envelopes[donor_idx].signature;

            for _run in 0..100 {
                let err = open_entries_batch(tampered.clone(), &dispatch).unwrap_err();
                assert_eq!(
                    err,
                    JournalError::BatchItemFailed {
                        index: bad_idx,
                        source: Box::new(JournalError::Envelope(EnvelopeError::BadSignature)),
                    },
                    "must pinpoint exact forged signature at index {bad_idx}"
                );
            }

            // Weak-key injection at exact index.
            let mut weak_batch = envelopes.clone();
            weak_batch[bad_idx].body.key = EIGHT_TORSION[4].compress().to_bytes();
            let err_weak = open_entries_batch(weak_batch, &dispatch).unwrap_err();
            assert_eq!(
                err_weak,
                JournalError::BatchItemFailed {
                    index: bad_idx,
                    source: Box::new(JournalError::WeakKey { field: "body.key" }),
                }
            );
        }
    }

    /// Construct a torsion-perturbed signature `R' = r*B + torsion` under a
    /// valid non-weak signing key `sk` (`s = r + k*a mod L`) whose single-item
    /// residual `R' + k*A - s*B == torsion != O`.
    fn forge_torsion_perturbed_r_signature(
        sk: &SigningKey,
        msg: &[u8],
        nonce_seed: u64,
        torsion: EdwardsPoint,
    ) -> [u8; 64] {
        let pk_bytes = sk.verifying_key().to_bytes();
        let a = sk.to_scalar();
        let r = Scalar::from(nonce_seed);
        let r_prime = r * ED25519_BASEPOINT_POINT + torsion;
        assert!(
            !r_prime.is_small_order(),
            "mixed-order R' = r*B + T must not be small-order"
        );
        assert!(
            !r_prime.is_torsion_free(),
            "mixed-order R' = r*B + T must carry a non-zero torsion component"
        );
        let r_bytes = r_prime.compress().to_bytes();

        let mut sha = Sha512::new();
        sha.update(r_bytes);
        sha.update(pk_bytes);
        sha.update(msg);
        let digest = sha.finalize();
        let mut hram = [0u8; 64];
        hram.copy_from_slice(&digest);
        let k = Scalar::from_bytes_mod_order_wide(&hram);
        let s = r + k * a;

        let mut sig_bytes = [0u8; 64];
        sig_bytes[..32].copy_from_slice(&r_bytes);
        sig_bytes[32..].copy_from_slice(&s.to_bytes());
        sig_bytes
    }

    /// Find a valid non-small-order curve point with canonical `y < 19` and
    /// return its non-canonical compressed encoding `y + p < 2^255` (`p = 2^255 - 19`).
    fn find_non_canonical_point_bytes() -> [u8; 32] {
        for y in 2u8..19u8 {
            let mut canon = [0u8; 32];
            canon[0] = y;
            if let Some(pt) = CompressedEdwardsY(canon).decompress()
                && !pt.is_small_order()
                && pt.compress().to_bytes() == canon
            {
                // p = 2^255 - 19 = [0xed, 0xff, ..., 0xff, 0x7f]; y + p = [0xed + y, 0xff, ..., 0x7f].
                let mut non_canon = [0xffu8; 32];
                non_canon[0] = 0xed_u8.wrapping_add(y);
                non_canon[31] = 0x7f;
                let roundtrip = CompressedEdwardsY(non_canon)
                    .decompress()
                    .expect("y + p < 2^255 decompresses via mod p reduction");
                assert_eq!(roundtrip, pt);
                assert_ne!(roundtrip.compress().to_bytes(), non_canon);
                return non_canon;
            }
        }
        panic!("expected at least one non-small-order Edwards25519 point with y in 2..19");
    }

    #[test]
    fn torsion_pair_signatures_rejected_identically_in_strict_batch_entries_and_witnesses() {
        let dispatch = ProfileDispatch::default();
        let writer = test_key(31);
        let w1 = test_key(32);
        let w2 = test_key(33);
        let vk = writer.verifying_key();
        let pk = vk.to_bytes();
        let graph = LogicalGraphId::new([0x21; 32]);

        // Test order-2 (EIGHT_TORSION[4]), order-4 (EIGHT_TORSION[2]), and order-8 (EIGHT_TORSION[1])
        // across multiple pairs so neither deterministic nor probabilistic cancellation can occur.
        for torsion in [EIGHT_TORSION[4], EIGHT_TORSION[2], EIGHT_TORSION[1]] {
            for round in 0u64..16 {
                let m1 = format!("torsion-pair-{round}-a");
                let m2 = format!("torsion-pair-{round}-b");
                let sig1 = forge_torsion_perturbed_r_signature(
                    &writer,
                    m1.as_bytes(),
                    100 + round * 2,
                    torsion,
                );
                let sig2 = forge_torsion_perturbed_r_signature(
                    &writer,
                    m2.as_bytes(),
                    101 + round * 2,
                    torsion,
                );

                assert!(
                    vk.verify_strict(m1.as_bytes(), &Signature::from_bytes(&sig1))
                        .is_err()
                );
                assert!(
                    vk.verify_strict(m2.as_bytes(), &Signature::from_bytes(&sig2))
                        .is_err()
                );

                let item1 = Ed25519BatchItem {
                    message: m1.as_bytes(),
                    signature: &sig1,
                    public_key: &pk,
                };
                let item2 = Ed25519BatchItem {
                    message: m2.as_bytes(),
                    signature: &sig2,
                    public_key: &pk,
                };
                assert_eq!(
                    verify_ed25519_batch(&[item1]),
                    Err(BatchVerifyFailure {
                        index: 0,
                        kind: BatchVerifyFailureKind::BadSignature,
                    })
                );
                assert_eq!(
                    verify_ed25519_batch(&[item1, item2]),
                    Err(BatchVerifyFailure {
                        index: 0,
                        kind: BatchVerifyFailureKind::BadSignature,
                    })
                );
            }
        }

        // Open-entries batch & checkpoint witness attestations batch parity for EIGHT_TORSION[4].
        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "torsion-world".to_owned(),
                run_id: "run-1".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: app_hash(),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([pk]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 2,
                witness_keys: BTreeSet::from([
                    w1.verifying_key().to_bytes(),
                    w2.verifying_key().to_bytes(),
                ]),
            },
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap();

        let make_torsion_entry_env =
            |seq: u64, prev: crate::signed_envelope::EnvelopeId, seed: u64| {
                let entry = JournalEntry {
                    journal_id: genesis.id,
                    seq,
                    prev: vec![prev],
                    skip_prev: None,
                    writer_set_epoch: 0,
                    payload: inline_cbor(seq),
                };
                let mut env = entry.sign(graph, "ctx", "w", &writer).unwrap().envelope;
                let preimage = env.signature_preimage_bytes().unwrap();
                env.signature =
                    forge_torsion_perturbed_r_signature(&writer, &preimage, seed, EIGHT_TORSION[4]);
                env
            };

        let env1 = make_torsion_entry_env(1, genesis.id, 501);
        let env1_id = env1.id(HashProfile::RawBlake3_256).unwrap();
        let env2 = make_torsion_entry_env(2, env1_id, 502);

        assert_eq!(env1.verify(&dispatch), Err(EnvelopeError::BadSignature));
        assert_eq!(env2.verify(&dispatch), Err(EnvelopeError::BadSignature));
        assert_eq!(
            open_entry(env1.clone(), &dispatch),
            Err(JournalError::Envelope(EnvelopeError::BadSignature))
        );
        assert_eq!(
            open_entries_batch(vec![env1, env2], &dispatch),
            Err(JournalError::BatchItemFailed {
                index: 0,
                source: Box::new(JournalError::Envelope(EnvelopeError::BadSignature)),
            })
        );

        // 2-witness quorum checkpoint with both witnesses perturbed by EIGHT_TORSION[4].
        let mut cp = JournalCheckpoint {
            journal_id: genesis.id,
            checkpoint_seq: 1,
            entry_id: genesis.id,
            prev_checkpoint_id: None,
            chain_acc_hash: [0x11; 32],
            state_snapshot: None,
            witness_sigs: vec![],
        };
        let digest = cp.attestation_digest();
        let preimage = witness_preimage(&digest);
        let att1 = WitnessAttestation {
            key: w1.verifying_key().to_bytes(),
            signature: forge_torsion_perturbed_r_signature(&w1, &preimage, 701, EIGHT_TORSION[4]),
        };
        let att2 = WitnessAttestation {
            key: w2.verifying_key().to_bytes(),
            signature: forge_torsion_perturbed_r_signature(&w2, &preimage, 702, EIGHT_TORSION[4]),
        };
        assert_eq!(att1.verify(&digest), Err(JournalError::BadWitnessSignature));
        assert_eq!(att2.verify(&digest), Err(JournalError::BadWitnessSignature));
        cp.witness_sigs = vec![att1, att2];
        let opened_cp = cp.sign(graph, "ctx", "w", &writer).unwrap();
        assert_eq!(
            verify_checkpoint_attestations_batch(&[opened_cp], &genesis),
            Err(JournalError::BadWitnessSignature)
        );

        // Mixed-order public key A' = a*B + EIGHT_TORSION[4] (not small-order, not torsion-free)
        // is rejected consistently across validate_ed25519_public_key, Envelope::verify, and batch!
        let mixed_a = (writer.to_scalar() * ED25519_BASEPOINT_POINT + EIGHT_TORSION[4])
            .compress()
            .to_bytes();
        assert_eq!(
            validate_ed25519_public_key(&mixed_a, "body.key"),
            Err(JournalError::WeakKey { field: "body.key" })
        );
        assert_eq!(
            verify_ed25519_batch(&[Ed25519BatchItem {
                message: b"msg",
                signature: &[0u8; 64],
                public_key: &mixed_a,
            }]),
            Err(BatchVerifyFailure {
                index: 0,
                kind: BatchVerifyFailureKind::WeakKey,
            })
        );
        let mut mixed_env = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload: inline_cbor(1),
        }
        .sign(graph, "ctx", "w", &writer)
        .unwrap()
        .envelope;
        mixed_env.body.key = mixed_a;
        assert_eq!(mixed_env.verify(&dispatch), Err(EnvelopeError::BadKey));
    }

    #[test]
    fn non_canonical_r_and_a_rejected_in_single_and_multi_item_batches() {
        let dispatch = ProfileDispatch::default();
        let sk = test_key(41);
        let vk = sk.verifying_key();
        let pk = vk.to_bytes();
        let msg = b"canonical-r-check";
        let valid_sig = sk.sign(msg).to_bytes();
        let donor_sig = sk.sign(b"different-message").to_bytes();

        let non_canon_point = find_non_canonical_point_bytes();
        let mut non_canon_r_sig = valid_sig;
        non_canon_r_sig[..32].copy_from_slice(&non_canon_point);

        // Single verify_strict rejects non-canonical R.
        assert!(
            vk.verify_strict(msg, &Signature::from_bytes(&non_canon_r_sig))
                .is_err()
        );

        let valid_item = Ed25519BatchItem {
            message: msg,
            signature: &valid_sig,
            public_key: &pk,
        };
        let non_canon_item = Ed25519BatchItem {
            message: msg,
            signature: &non_canon_r_sig,
            public_key: &pk,
        };
        let donor_bad_item = Ed25519BatchItem {
            message: msg,
            signature: &donor_sig,
            public_key: &pk,
        };

        // Single-item batch rejects non-canonical R identically to verify_strict.
        assert_eq!(
            verify_ed25519_batch(&[non_canon_item]),
            Err(BatchVerifyFailure {
                index: 0,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );
        // Multi-item batch (>= 2) rejects non-canonical R at exact index.
        assert_eq!(
            verify_ed25519_batch(&[valid_item, non_canon_item]),
            Err(BatchVerifyFailure {
                index: 1,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );
        // With a well-formed wrong signature at index 0 and non-canonical R at index 1,
        // Step 1's canonical-R pre-check must fire at index 1 BEFORE multi-scalar fallback!
        assert_eq!(
            verify_ed25519_batch(&[donor_bad_item, non_canon_item]),
            Err(BatchVerifyFailure {
                index: 1,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );

        // Non-canonical public key A (y + p < 2^255) rejected as BadKey / InvalidField.
        assert!(matches!(
            validate_ed25519_public_key(&non_canon_point, "body.key"),
            Err(JournalError::InvalidField {
                field: "body.key",
                ..
            })
        ));
        assert_eq!(
            verify_ed25519_batch(&[Ed25519BatchItem {
                message: msg,
                signature: &valid_sig,
                public_key: &non_canon_point,
            }]),
            Err(BatchVerifyFailure {
                index: 0,
                kind: BatchVerifyFailureKind::BadKey,
            })
        );
        assert_eq!(
            verify_ed25519_batch(&[
                valid_item,
                Ed25519BatchItem {
                    message: msg,
                    signature: &valid_sig,
                    public_key: &non_canon_point,
                },
            ]),
            Err(BatchVerifyFailure {
                index: 1,
                kind: BatchVerifyFailureKind::BadKey,
            })
        );
        let payload = inline_cbor(1);
        let graph = LogicalGraphId::new([0x22; 32]);
        let genesis = JournalGenesis {
            scope: JournalScope::WorldRun {
                world_id: "nc".to_owned(),
                run_id: "r".to_owned(),
            },
            mode: JournalMode::StrictChain,
            app_module_hash: app_hash(),
            initial_writer_set: WriterSetSpec {
                epoch: 0,
                writers: BTreeSet::from([pk]),
            },
            checkpoint_policy: JournalCheckpointPolicy {
                max_entries: 64,
                quorum_m: 0,
                witness_keys: BTreeSet::new(),
            },
        }
        .sign(graph, "ctx", "w", &sk)
        .unwrap();
        let mut nc_env = JournalEntry {
            journal_id: genesis.id,
            seq: 1,
            prev: vec![genesis.id],
            skip_prev: None,
            writer_set_epoch: 0,
            payload,
        }
        .sign(graph, "ctx", "w", &sk)
        .unwrap()
        .envelope;
        nc_env.body.key = non_canon_point;
        assert_eq!(nc_env.verify(&dispatch), Err(EnvelopeError::BadKey));
    }

    #[test]
    fn valid_equation_small_order_r_in_multi_item_batch_rejected_kills_m9a() {
        // Construct a signature where s*B == R + k*A holds algebraically with
        // R = EIGHT_TORSION[0] (identity O, which is_torsion_free() == true AND
        // is_small_order() == true!) inside a batch of >= 2 items so it enters
        // verify_prechecked_multiscalar. Disabling `r_point.is_small_order()`
        // causes this test to fail deterministically (kills mutant M9a).
        let sk = test_key(51);
        let vk = sk.verifying_key();
        let pk = vk.to_bytes();
        let a = sk.to_scalar();

        let msg_valid = b"honest-entry-0";
        let sig_valid = sk.sign(msg_valid).to_bytes();

        let msg_forged = b"small-order-r-valid-equation";
        let r_zero = EIGHT_TORSION[0];
        assert!(r_zero.is_small_order());
        assert!(r_zero.is_torsion_free());
        let r_bytes = r_zero.compress().to_bytes();

        let mut sha = Sha512::new();
        sha.update(r_bytes);
        sha.update(pk);
        sha.update(msg_forged);
        let digest = sha.finalize();
        let mut hram = [0u8; 64];
        hram.copy_from_slice(&digest);
        let k = Scalar::from_bytes_mod_order_wide(&hram);
        let s = k * a;

        // Sanity-check algebraic identity: s*B == O + k*A.
        assert_eq!(
            s * ED25519_BASEPOINT_POINT,
            r_zero + k * (a * ED25519_BASEPOINT_POINT)
        );

        let mut sig_small_r = [0u8; 64];
        sig_small_r[..32].copy_from_slice(&r_bytes);
        sig_small_r[32..].copy_from_slice(&s.to_bytes());

        // Single verify_strict rejects small-order R.
        assert!(
            vk.verify_strict(msg_forged, &Signature::from_bytes(&sig_small_r))
                .is_err()
        );

        // Multi-item batch (>= 2 items) must reject at index 1.
        let res = verify_ed25519_batch(&[
            Ed25519BatchItem {
                message: msg_valid,
                signature: &sig_valid,
                public_key: &pk,
            },
            Ed25519BatchItem {
                message: msg_forged,
                signature: &sig_small_r,
                public_key: &pk,
            },
        ]);
        assert_eq!(
            res,
            Err(BatchVerifyFailure {
                index: 1,
                kind: BatchVerifyFailureKind::BadSignature,
            })
        );
    }
}
