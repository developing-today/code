//! Zero-trust verification for shared memo entries (IDEA-0618, #22911).
//!
//! A host's own pure-call memo (`id_worlds::world_memo`) re-verifies every
//! hit against hashes it computed itself. A memo entry fetched from a hub or
//! a peer has no such anchor: the delivering party could return any output.
//! Reconstruction is admission (IDEA-0006), so this module decides, for each
//! shared entry, whether a node may serve it without recomputing, and what
//! happens when a recomputation disagrees.
//!
//! - **Receipts.** A builder that computed an entry signs a
//!   [`MemoReceipt`]: the memo key, the output hash and the next-snapshot
//!   hash, under a domain-separated Ed25519 signature checked with
//!   `verify_strict`.
//! - **Postures.** A [`VerificationPosture`] says what a node trusts:
//!   [`VerificationPosture::AlwaysReconstruct`] trusts no receipt;
//!   [`VerificationPosture::TrustedBuilder`] serves receipts from listed
//!   builders but recomputes a deterministic share of them;
//!   [`VerificationPosture::Quorum`] serves an entry only when `k` distinct
//!   listed builders signed the same result.
//! - **Fraud proofs.** When a recomputation disagrees with a signed receipt,
//!   [`FraudProof`] carries the receipt and the recomputed hashes. Anyone
//!   holding the proof can check the signature and, by recomputing, the
//!   disagreement. A [`TrustLedger`] quarantines the builder, and a
//!   quarantined builder counts for nothing under any posture.
//! - **Partitioned keys.** [`partition_key`] keys a memo key by a tenant or
//!   scope secret before it reaches a shared store, so a party without that
//!   secret cannot probe whether an entry for a known input exists.
//!
//! The module is pure: no store, network or clock. Spot-check selection is a
//! keyed hash of the memo key under the node's own audit seed, so a builder
//! cannot predict which of its entries a given node will recompute.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};

/// The version every receipt carries.
pub const MEMO_RECEIPT_VERSION: u8 = 1;

/// The most builders a posture may list.
pub const MAX_POSTURE_BUILDERS: usize = 64;

const SIGNING_DOMAIN: &[u8] = b"developing-today/id/memo-receipt/v1\0";
const PARTITION_CONTEXT: &str = "developing-today/id/memo-partition/v1";
const SPOT_CHECK_CONTEXT: &str = "developing-today/id/memo-spot-check/v1";

/// A 32-byte hash, as the memo cache records outputs and snapshots.
pub type Digest = [u8; 32];

/// An Ed25519 public key naming a builder.
pub type BuilderKey = [u8; 32];

/// What a builder claims it computed for one memo key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemoResult {
    /// The (partitioned) memo key.
    pub memo_key: Digest,
    /// BLAKE3 of the call's output.
    pub output_hash: Digest,
    /// BLAKE3 of the snapshot after the call.
    pub next_snapshot_hash: Digest,
}

/// A builder's signed claim about one memo entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoReceipt {
    /// The claimed result.
    pub result: MemoResult,
    /// The signing builder.
    pub builder: BuilderKey,
    /// The builder's Ed25519 signature over [`MemoReceipt::signing_bytes`].
    pub signature: [u8; 64],
}

/// Why a receipt, posture or fraud proof was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MemoTrustError {
    /// The builder key is not a valid Ed25519 point.
    #[error("memo receipt builder key is invalid")]
    BadKey,
    /// The signature does not verify.
    #[error("memo receipt signature does not verify")]
    BadSignature,
    /// The receipt is for another memo key than the one looked up.
    #[error("memo receipt is for another memo key")]
    WrongKey,
    /// A posture is malformed (no builders, too many, `k` out of range, or
    /// a spot-check rate over 1000 per mille).
    #[error("memo verification posture is invalid: {0}")]
    BadPosture(&'static str),
    /// A fraud proof's recomputation agrees with the receipt, so it proves
    /// nothing.
    #[error("fraud proof shows no disagreement")]
    NoDisagreement,
}

impl MemoReceipt {
    fn signing_bytes(result: &MemoResult, builder: &BuilderKey) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(SIGNING_DOMAIN.len() + 1 + 32 * 4);
        bytes.extend_from_slice(SIGNING_DOMAIN);
        bytes.push(MEMO_RECEIPT_VERSION);
        bytes.extend_from_slice(builder);
        bytes.extend_from_slice(&result.memo_key);
        bytes.extend_from_slice(&result.output_hash);
        bytes.extend_from_slice(&result.next_snapshot_hash);
        bytes
    }

    /// Sign `result` as the builder `key`.
    #[must_use]
    pub fn sign(key: &SigningKey, result: MemoResult) -> Self {
        let builder = key.verifying_key().to_bytes();
        let signature = key.sign(&Self::signing_bytes(&result, &builder)).to_bytes();
        Self {
            result,
            builder,
            signature,
        }
    }

    /// Check the signature.
    ///
    /// # Errors
    ///
    /// [`MemoTrustError::BadKey`] or [`MemoTrustError::BadSignature`].
    pub fn verify(&self) -> Result<(), MemoTrustError> {
        let key =
            VerifyingKey::from_bytes(&self.builder).map_err(|_error| MemoTrustError::BadKey)?;
        if key.is_weak() {
            return Err(MemoTrustError::BadKey);
        }
        key.verify_strict(
            &Self::signing_bytes(&self.result, &self.builder),
            &Signature::from_bytes(&self.signature),
        )
        .map_err(|_error| MemoTrustError::BadSignature)
    }
}

/// Key a memo key by a tenant or scope secret before it reaches a shared
/// store. Two scopes never share a stored key, and a party without the
/// secret cannot compute the key for an input it guesses.
#[must_use]
pub fn partition_key(scope_secret: &[u8; 32], scope: &str, memo_key: &Digest) -> Digest {
    let partition = blake3::derive_key(PARTITION_CONTEXT, scope_secret);
    let mut hasher = blake3::Hasher::new_keyed(&partition);
    hasher.update(&u64::try_from(scope.len()).unwrap_or(u64::MAX).to_le_bytes());
    hasher.update(scope.as_bytes());
    hasher.update(memo_key);
    *hasher.finalize().as_bytes()
}

/// What a node trusts about shared memo entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerificationPosture {
    /// Trust no receipt: recompute every entry.
    AlwaysReconstruct,
    /// Serve entries signed by any listed builder, but recompute
    /// `spot_check_per_mille` of them (0 to 1000), chosen by the node's
    /// audit seed.
    TrustedBuilder {
        /// The trusted builders.
        builders: BTreeSet<BuilderKey>,
        /// How many entries in a thousand to recompute anyway.
        spot_check_per_mille: u16,
    },
    /// Serve an entry only when at least `k` distinct listed builders signed
    /// the same result.
    Quorum {
        /// How many matching builders are needed.
        k: usize,
        /// The builders whose receipts count.
        builders: BTreeSet<BuilderKey>,
    },
}

impl VerificationPosture {
    /// Check the posture's own shape.
    ///
    /// # Errors
    ///
    /// [`MemoTrustError::BadPosture`] when it lists no builders or more than
    /// [`MAX_POSTURE_BUILDERS`], when `k` is 0 or over the builder count, or
    /// when the spot-check rate is over 1000.
    pub fn validate(&self) -> Result<(), MemoTrustError> {
        let builders = match self {
            Self::AlwaysReconstruct => return Ok(()),
            Self::TrustedBuilder {
                builders,
                spot_check_per_mille,
            } => {
                if *spot_check_per_mille > 1000 {
                    return Err(MemoTrustError::BadPosture("spot-check rate over 1000"));
                }
                builders
            }
            Self::Quorum { k, builders } => {
                if *k == 0 || *k > builders.len() {
                    return Err(MemoTrustError::BadPosture("k out of range"));
                }
                builders
            }
        };
        if builders.is_empty() {
            return Err(MemoTrustError::BadPosture("no builders"));
        }
        if builders.len() > MAX_POSTURE_BUILDERS {
            return Err(MemoTrustError::BadPosture("too many builders"));
        }
        Ok(())
    }
}

/// What a node should do with a shared memo entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoDecision {
    /// Serve the entry without recomputing. `vouched_by` lists the builders
    /// whose receipts justified it.
    Serve {
        /// The result to serve.
        result: MemoResult,
        /// The builders behind it.
        vouched_by: Vec<BuilderKey>,
    },
    /// Recompute, then compare with [`TrustLedger::audit`]. `expected` is
    /// the result the receipts claim, when there is one to compare against.
    Reconstruct {
        /// Why the node must recompute.
        reason: ReconstructReason,
        /// The receipts' claimed result, if any.
        expected: Option<MemoResult>,
    },
}

/// Why [`decide`] asked for a recomputation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReconstructReason {
    /// The posture trusts no receipt.
    PostureRequiresIt,
    /// No usable receipt from a trusted, unquarantined builder.
    NoTrustedReceipt,
    /// The audit seed picked this entry for a spot check.
    SpotCheck,
    /// Fewer than `k` builders agreed on one result.
    NoQuorum,
}

/// The node's memory of builders caught signing wrong results.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrustLedger {
    quarantined: BTreeMap<BuilderKey, FraudProof>,
}

/// Evidence that a builder signed a result a recomputation contradicts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FraudProof {
    /// The builder's signed receipt.
    pub receipt: MemoReceipt,
    /// What recomputing the entry produced.
    pub recomputed: MemoResult,
}

impl FraudProof {
    /// Check that the receipt is genuinely signed and that the recomputed
    /// result, for the same memo key, differs from it. Whether the
    /// recomputation itself is right is for the checker to confirm by
    /// recomputing.
    ///
    /// # Errors
    ///
    /// A receipt error, [`MemoTrustError::WrongKey`] when the recomputation
    /// is for another key, or [`MemoTrustError::NoDisagreement`].
    pub fn verify(&self) -> Result<(), MemoTrustError> {
        self.receipt.verify()?;
        if self.recomputed.memo_key != self.receipt.result.memo_key {
            return Err(MemoTrustError::WrongKey);
        }
        if self.recomputed == self.receipt.result {
            return Err(MemoTrustError::NoDisagreement);
        }
        Ok(())
    }
}

/// What [`TrustLedger::audit`] concluded after a recomputation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuditOutcome {
    /// Builders whose receipts matched the recomputation.
    pub confirmed: Vec<BuilderKey>,
    /// Fraud proofs for builders whose receipts did not; each builder is
    /// now quarantined.
    pub quarantined: Vec<FraudProof>,
}

impl TrustLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether `builder` has been caught.
    #[must_use]
    pub fn is_quarantined(&self, builder: &BuilderKey) -> bool {
        self.quarantined.contains_key(builder)
    }

    /// The proof that quarantined `builder`, if any.
    #[must_use]
    pub fn proof(&self, builder: &BuilderKey) -> Option<&FraudProof> {
        self.quarantined.get(builder)
    }

    /// Accept a fraud proof from elsewhere (for example gossip), after
    /// checking it.
    ///
    /// # Errors
    ///
    /// The [`FraudProof::verify`] error.
    pub fn accept_proof(&mut self, proof: FraudProof) -> Result<(), MemoTrustError> {
        proof.verify()?;
        self.quarantined
            .entry(proof.receipt.builder)
            .or_insert(proof);
        Ok(())
    }

    /// Compare every valid receipt for `recomputed.memo_key` with the
    /// recomputed result, quarantining each builder that signed something
    /// else. Invalid and other-key receipts are ignored.
    pub fn audit(&mut self, recomputed: MemoResult, receipts: &[MemoReceipt]) -> AuditOutcome {
        let mut confirmed = BTreeSet::new();
        let mut quarantined = Vec::new();
        for receipt in receipts {
            if receipt.result.memo_key != recomputed.memo_key || receipt.verify().is_err() {
                continue;
            }
            if receipt.result == recomputed {
                confirmed.insert(receipt.builder);
            } else if !self.is_quarantined(&receipt.builder) {
                let proof = FraudProof {
                    receipt: receipt.clone(),
                    recomputed,
                };
                self.quarantined.insert(receipt.builder, proof.clone());
                quarantined.push(proof);
            }
        }
        AuditOutcome {
            confirmed: confirmed.into_iter().collect(),
            quarantined,
        }
    }
}

fn spot_checked(audit_seed: &[u8; 32], memo_key: &Digest, per_mille: u16) -> bool {
    if per_mille == 0 {
        return false;
    }
    if per_mille >= 1000 {
        return true;
    }
    let key = blake3::derive_key(SPOT_CHECK_CONTEXT, audit_seed);
    let draw = blake3::keyed_hash(&key, memo_key);
    let mut first = [0_u8; 8];
    first.copy_from_slice(&draw.as_bytes()[..8]);
    u64::from_le_bytes(first) % 1000 < u64::from(per_mille)
}

/// Decide whether the shared entry for `memo_key` may be served from
/// `receipts` under `posture`, or must be recomputed.
///
/// Only receipts for `memo_key` that verify, come from a builder the
/// posture lists and that the ledger has not quarantined count. Each
/// builder counts once.
///
/// # Errors
///
/// The [`VerificationPosture::validate`] error for a malformed posture.
pub fn decide(
    posture: &VerificationPosture,
    ledger: &TrustLedger,
    audit_seed: &[u8; 32],
    memo_key: &Digest,
    receipts: &[MemoReceipt],
) -> Result<MemoDecision, MemoTrustError> {
    posture.validate()?;
    let listed = match posture {
        VerificationPosture::AlwaysReconstruct => {
            return Ok(MemoDecision::Reconstruct {
                reason: ReconstructReason::PostureRequiresIt,
                expected: None,
            });
        }
        VerificationPosture::TrustedBuilder { builders, .. }
        | VerificationPosture::Quorum { builders, .. } => builders,
    };

    let mut by_result: BTreeMap<MemoResult, BTreeSet<BuilderKey>> = BTreeMap::new();
    let mut counted = BTreeSet::new();
    for receipt in receipts {
        if &receipt.result.memo_key != memo_key
            || !listed.contains(&receipt.builder)
            || ledger.is_quarantined(&receipt.builder)
            || counted.contains(&receipt.builder)
            || receipt.verify().is_err()
        {
            continue;
        }
        counted.insert(receipt.builder);
        by_result
            .entry(receipt.result)
            .or_default()
            .insert(receipt.builder);
    }

    // The best-supported result; ties go to the smallest result so every
    // node decides the same way.
    let best = by_result
        .iter()
        .max_by(|a, b| a.1.len().cmp(&b.1.len()).then_with(|| b.0.cmp(a.0)))
        .map(|(result, builders)| (*result, builders.iter().copied().collect::<Vec<_>>()));

    let Some((result, vouched_by)) = best else {
        return Ok(MemoDecision::Reconstruct {
            reason: ReconstructReason::NoTrustedReceipt,
            expected: None,
        });
    };

    match posture {
        VerificationPosture::TrustedBuilder {
            spot_check_per_mille,
            ..
        } => {
            if by_result.len() > 1 || spot_checked(audit_seed, memo_key, *spot_check_per_mille) {
                // Trusted builders disagreeing is as good a reason to check
                // as a random draw.
                Ok(MemoDecision::Reconstruct {
                    reason: ReconstructReason::SpotCheck,
                    expected: Some(result),
                })
            } else {
                Ok(MemoDecision::Serve { result, vouched_by })
            }
        }
        VerificationPosture::Quorum { k, .. } => {
            if vouched_by.len() >= *k {
                Ok(MemoDecision::Serve { result, vouched_by })
            } else {
                Ok(MemoDecision::Reconstruct {
                    reason: ReconstructReason::NoQuorum,
                    expected: Some(result),
                })
            }
        }
        VerificationPosture::AlwaysReconstruct => Ok(MemoDecision::Reconstruct {
            reason: ReconstructReason::PostureRequiresIt,
            expected: None,
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn builder(seed: u8) -> BuilderKey {
        key(seed).verifying_key().to_bytes()
    }

    fn result(memo: u8, output: u8) -> MemoResult {
        MemoResult {
            memo_key: [memo; 32],
            output_hash: [output; 32],
            next_snapshot_hash: [output.wrapping_add(1); 32],
        }
    }

    fn trusted(seeds: &[u8], per_mille: u16) -> VerificationPosture {
        VerificationPosture::TrustedBuilder {
            builders: seeds.iter().map(|seed| builder(*seed)).collect(),
            spot_check_per_mille: per_mille,
        }
    }

    const SEED: [u8; 32] = [5; 32];

    #[test]
    fn receipts_verify_and_bind_every_field() {
        let receipt = MemoReceipt::sign(&key(1), result(1, 2));
        receipt.verify().unwrap();
        for tamper in 0..4 {
            let mut bad = receipt.clone();
            match tamper {
                0 => bad.result.memo_key[0] ^= 1,
                1 => bad.result.output_hash[0] ^= 1,
                2 => bad.result.next_snapshot_hash[0] ^= 1,
                _ => bad.builder = builder(2),
            }
            assert_eq!(bad.verify(), Err(MemoTrustError::BadSignature));
        }
        let mut weak = receipt;
        weak.builder = [0; 32];
        weak.builder[0] = 1;
        assert_eq!(weak.verify(), Err(MemoTrustError::BadKey));
    }

    #[test]
    fn partition_keys_separate_scopes_and_secrets() {
        let memo = [9; 32];
        let a = partition_key(&[1; 32], "tenant-a", &memo);
        assert_eq!(a, partition_key(&[1; 32], "tenant-a", &memo));
        assert_ne!(a, partition_key(&[1; 32], "tenant-b", &memo));
        assert_ne!(a, partition_key(&[2; 32], "tenant-a", &memo));
        assert_ne!(a, memo);
        // Length-prefixed scope: "ab"+key never collides with "a"+"b..."
        assert_ne!(
            partition_key(&[1; 32], "ab", &memo),
            partition_key(&[1; 32], "a", &memo)
        );
    }

    #[test]
    fn always_reconstruct_trusts_nothing() {
        let receipt = MemoReceipt::sign(&key(1), result(1, 2));
        let decision = decide(
            &VerificationPosture::AlwaysReconstruct,
            &TrustLedger::new(),
            &SEED,
            &[1; 32],
            &[receipt],
        )
        .unwrap();
        assert_eq!(
            decision,
            MemoDecision::Reconstruct {
                reason: ReconstructReason::PostureRequiresIt,
                expected: None
            }
        );
    }

    #[test]
    fn trusted_builder_serves_listed_builders_and_ignores_strangers() {
        let ledger = TrustLedger::new();
        let good = MemoReceipt::sign(&key(1), result(1, 2));
        let decision = decide(
            &trusted(&[1], 0),
            &ledger,
            &SEED,
            &[1; 32],
            std::slice::from_ref(&good),
        )
        .unwrap();
        assert_eq!(
            decision,
            MemoDecision::Serve {
                result: result(1, 2),
                vouched_by: vec![builder(1)]
            }
        );

        let stranger = MemoReceipt::sign(&key(3), result(1, 2));
        let mut forged = good.clone();
        forged.result.output_hash = [7; 32];
        let wrong_key = MemoReceipt::sign(&key(1), result(4, 2));
        for receipts in [vec![stranger], vec![forged], vec![wrong_key]] {
            assert_eq!(
                decide(&trusted(&[1], 0), &ledger, &SEED, &[1; 32], &receipts).unwrap(),
                MemoDecision::Reconstruct {
                    reason: ReconstructReason::NoTrustedReceipt,
                    expected: None
                }
            );
        }

        assert_eq!(
            decide(&trusted(&[1], 1000), &ledger, &SEED, &[1; 32], &[good]).unwrap(),
            MemoDecision::Reconstruct {
                reason: ReconstructReason::SpotCheck,
                expected: Some(result(1, 2))
            }
        );
    }

    #[test]
    fn spot_checks_hit_about_the_configured_share_and_are_deterministic() {
        let hits = (0..=255_u8)
            .flat_map(|a| (0..8_u8).map(move |b| [a, b]))
            .filter(|prefix| {
                let mut memo = [0_u8; 32];
                memo[..2].copy_from_slice(prefix);
                spot_checked(&SEED, &memo, 100)
            })
            .count();
        // 2048 draws at 10%: expect about 205.
        assert!((140..=270).contains(&hits), "{hits}");
        assert_eq!(
            spot_checked(&SEED, &[3; 32], 500),
            spot_checked(&SEED, &[3; 32], 500)
        );
        assert!(!spot_checked(&SEED, &[3; 32], 0));
    }

    #[test]
    fn quorum_needs_k_distinct_matching_builders() {
        let posture = VerificationPosture::Quorum {
            k: 2,
            builders: [1, 2, 3].iter().map(|seed| builder(*seed)).collect(),
        };
        let ledger = TrustLedger::new();
        let one = MemoReceipt::sign(&key(1), result(1, 2));
        let twice = vec![one.clone(), one.clone()];
        assert_eq!(
            decide(&posture, &ledger, &SEED, &[1; 32], &twice).unwrap(),
            MemoDecision::Reconstruct {
                reason: ReconstructReason::NoQuorum,
                expected: Some(result(1, 2))
            }
        );
        let split = vec![one.clone(), MemoReceipt::sign(&key(2), result(1, 9))];
        assert!(matches!(
            decide(&posture, &ledger, &SEED, &[1; 32], &split).unwrap(),
            MemoDecision::Reconstruct {
                reason: ReconstructReason::NoQuorum,
                ..
            }
        ));
        let agree = vec![one, MemoReceipt::sign(&key(3), result(1, 2))];
        assert_eq!(
            decide(&posture, &ledger, &SEED, &[1; 32], &agree).unwrap(),
            MemoDecision::Serve {
                result: result(1, 2),
                vouched_by: [builder(1), builder(3)]
                    .into_iter()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect()
            }
        );
    }

    #[test]
    fn audits_quarantine_liars_and_quarantined_builders_count_for_nothing() {
        let mut ledger = TrustLedger::new();
        let honest = MemoReceipt::sign(&key(1), result(1, 2));
        let liar = MemoReceipt::sign(&key(2), result(1, 9));
        let outcome = ledger.audit(result(1, 2), &[honest.clone(), liar.clone()]);
        assert_eq!(outcome.confirmed, vec![builder(1)]);
        assert_eq!(outcome.quarantined.len(), 1);
        assert!(ledger.is_quarantined(&builder(2)));
        ledger.proof(&builder(2)).unwrap().verify().unwrap();

        let decision = decide(
            &trusted(&[2], 0),
            &ledger,
            &SEED,
            &[1; 32],
            std::slice::from_ref(&liar),
        )
        .unwrap();
        assert_eq!(
            decision,
            MemoDecision::Reconstruct {
                reason: ReconstructReason::NoTrustedReceipt,
                expected: None
            }
        );

        let mut elsewhere = TrustLedger::new();
        elsewhere
            .accept_proof(outcome.quarantined.into_iter().next().unwrap())
            .unwrap();
        assert!(elsewhere.is_quarantined(&builder(2)));
        let empty = FraudProof {
            receipt: honest,
            recomputed: result(1, 2),
        };
        assert_eq!(
            elsewhere.accept_proof(empty),
            Err(MemoTrustError::NoDisagreement)
        );
        let moved = FraudProof {
            receipt: liar,
            recomputed: result(3, 2),
        };
        assert_eq!(elsewhere.accept_proof(moved), Err(MemoTrustError::WrongKey));
    }

    #[test]
    fn malformed_postures_are_refused() {
        let none = VerificationPosture::Quorum {
            k: 1,
            builders: BTreeSet::new(),
        };
        let zero = VerificationPosture::Quorum {
            k: 0,
            builders: std::iter::once(builder(1)).collect(),
        };
        for posture in [none, zero, trusted(&[1], 1001)] {
            assert!(matches!(
                decide(&posture, &TrustLedger::new(), &SEED, &[1; 32], &[]),
                Err(MemoTrustError::BadPosture(_))
            ));
        }
    }
}
