//! Admitting pure-call memo values that come from a hub or a peer
//! (#22911, IDEA-0618).
//!
//! [`crate::world_memo::PureCallMemo`] trusts only values this host stored
//! and re-verifies them against hashes it computed itself. A value offered
//! by someone else needs a reason to skip recomputation. This module applies
//! [`id_core::memo_trust`] to memo values:
//!
//! - [`sign_value`] is what a builder publishes with a value it computed: a
//!   receipt over the memo key and the BLAKE3 hashes of the output and the
//!   next snapshot.
//! - [`admit_offer`] hashes the offered bytes itself, keeps only receipts
//!   for exactly those bytes, and asks the node's
//!   [`VerificationPosture`] whether to serve them or recompute.
//! - After a recomputation, [`audit_offer`] compares the result with every
//!   receipt and quarantines builders that signed something else.
//! - [`shared_key`] partitions the memo key by a scope secret before it is
//!   used to look anything up in a shared store, so a party without the
//!   secret cannot probe for an entry by guessing a call's inputs.
//!
//! Eligibility still applies first: only a certified-pure, zero-grant
//! function's values may be admitted at all, exactly as for the local memo.

use id_core::memo_trust::{
    AuditOutcome, MemoDecision, MemoReceipt, MemoResult, ReconstructReason, TrustLedger,
    VerificationPosture, decide, partition_key,
};

use ed25519_dalek::SigningKey;

use crate::world_memo::{MemoEligibility, MemoValue};

/// A value someone else offers for a memo key, with the receipts they
/// forwarded for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedMemoOffer {
    /// The offered output and next snapshot.
    pub value: MemoValue,
    /// Builder receipts forwarded with it.
    pub receipts: Vec<MemoReceipt>,
}

/// What [`admit_offer`] decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SharedAdmission {
    /// Serve the offered value without recomputing.
    Serve {
        /// The builders whose receipts justified it.
        vouched_by: Vec<[u8; 32]>,
    },
    /// Recompute the call, then pass the result to [`audit_offer`].
    Reconstruct(ReconstructReason),
    /// The offer cannot be used at all.
    Refuse(RefuseReason),
}

/// Why an offer was refused outright.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefuseReason {
    /// The function is not certified pure, or holds a grant.
    Ineligible,
    /// The memo key is not a 64-character lowercase hex BLAKE3 digest.
    BadKey,
    /// The node's posture is malformed.
    BadPosture,
}

fn parse_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut key = [0_u8; 32];
    for (index, pair) in hex.as_bytes().chunks(2).enumerate() {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            _ => None,
        };
        key[index] = (digit(pair[0])? << 4) | digit(pair[1])?;
    }
    Some(key)
}

fn to_hex(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

/// The result a value stands for under `memo_key`, with hashes computed
/// from its bytes. `None` when the key is not a hex digest.
#[must_use]
pub fn value_result(memo_key: &str, value: &MemoValue) -> Option<MemoResult> {
    Some(MemoResult {
        memo_key: parse_key(memo_key)?,
        output_hash: *blake3::hash(&value.output).as_bytes(),
        next_snapshot_hash: *blake3::hash(&value.next_snapshot).as_bytes(),
    })
}

/// The memo key to use against a shared store for `scope`, partitioned by
/// that scope's secret. `None` when `memo_key` is not a hex digest.
#[must_use]
pub fn shared_key(scope_secret: &[u8; 32], scope: &str, memo_key: &str) -> Option<String> {
    Some(to_hex(&partition_key(
        scope_secret,
        scope,
        &parse_key(memo_key)?,
    )))
}

/// Sign a value this node computed, for publishing with it.
#[must_use]
pub fn sign_value(builder: &SigningKey, memo_key: &str, value: &MemoValue) -> Option<MemoReceipt> {
    Some(MemoReceipt::sign(builder, value_result(memo_key, value)?))
}

/// Decide whether an offered value may be served without recomputing.
///
/// Receipts are matched against hashes of the offered bytes, so a receipt
/// for some other value never vouches for this one.
#[must_use]
pub fn admit_offer(
    eligibility: &MemoEligibility,
    posture: &VerificationPosture,
    ledger: &TrustLedger,
    audit_seed: &[u8; 32],
    memo_key: &str,
    offer: &SharedMemoOffer,
) -> SharedAdmission {
    if !eligibility.is_eligible() {
        return SharedAdmission::Refuse(RefuseReason::Ineligible);
    }
    let Some(actual) = value_result(memo_key, &offer.value) else {
        return SharedAdmission::Refuse(RefuseReason::BadKey);
    };
    let matching: Vec<MemoReceipt> = offer
        .receipts
        .iter()
        .filter(|receipt| receipt.result == actual)
        .cloned()
        .collect();
    match decide(posture, ledger, audit_seed, &actual.memo_key, &matching) {
        Ok(MemoDecision::Serve { result, vouched_by }) if result == actual => {
            SharedAdmission::Serve { vouched_by }
        }
        Ok(MemoDecision::Serve { .. }) => {
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        }
        Ok(MemoDecision::Reconstruct { reason, .. }) => SharedAdmission::Reconstruct(reason),
        Err(_error) => SharedAdmission::Refuse(RefuseReason::BadPosture),
    }
}

/// After recomputing, compare `recomputed` with every receipt that came
/// with the offer, quarantining builders that signed another result.
/// `None` when the key is not a hex digest.
pub fn audit_offer(
    ledger: &mut TrustLedger,
    memo_key: &str,
    recomputed: &MemoValue,
    offer: &SharedMemoOffer,
) -> Option<AuditOutcome> {
    let result = value_result(memo_key, recomputed)?;
    Some(ledger.audit(result, &offer.receipts))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    const SEED: [u8; 32] = [4; 32];

    fn value(output: &[u8]) -> MemoValue {
        MemoValue {
            output: output.to_vec(),
            next_snapshot: b"snap".to_vec(),
        }
    }

    fn builder(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn pure() -> MemoEligibility {
        MemoEligibility::new(true, Vec::<String>::new())
    }

    fn trusted(seed: u8) -> VerificationPosture {
        VerificationPosture::TrustedBuilder {
            builders: BTreeSet::from([builder(seed).verifying_key().to_bytes()]),
            spot_check_per_mille: 0,
        }
    }

    #[test]
    fn a_trusted_receipt_for_the_offered_bytes_is_served() {
        let good = value(b"view");
        let offer = SharedMemoOffer {
            receipts: vec![sign_value(&builder(1), KEY, &good).unwrap()],
            value: good,
        };
        assert_eq!(
            admit_offer(
                &pure(),
                &trusted(1),
                &TrustLedger::new(),
                &SEED,
                KEY,
                &offer
            ),
            SharedAdmission::Serve {
                vouched_by: vec![builder(1).verifying_key().to_bytes()]
            }
        );
    }

    #[test]
    fn swapped_bytes_ineligible_functions_and_bad_keys_are_not_served() {
        let receipt = sign_value(&builder(1), KEY, &value(b"view")).unwrap();
        let swapped = SharedMemoOffer {
            value: value(b"evil"),
            receipts: vec![receipt.clone()],
        };
        assert_eq!(
            admit_offer(
                &pure(),
                &trusted(1),
                &TrustLedger::new(),
                &SEED,
                KEY,
                &swapped
            ),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );

        let honest = SharedMemoOffer {
            value: value(b"view"),
            receipts: vec![receipt],
        };
        let granted = MemoEligibility::new(true, ["net".to_owned()]);
        assert_eq!(
            admit_offer(
                &granted,
                &trusted(1),
                &TrustLedger::new(),
                &SEED,
                KEY,
                &honest
            ),
            SharedAdmission::Refuse(RefuseReason::Ineligible)
        );
        assert_eq!(
            admit_offer(
                &pure(),
                &trusted(1),
                &TrustLedger::new(),
                &SEED,
                "XYZ",
                &honest
            ),
            SharedAdmission::Refuse(RefuseReason::BadKey)
        );
        let broken = VerificationPosture::Quorum {
            k: 0,
            builders: BTreeSet::new(),
        };
        assert_eq!(
            admit_offer(&pure(), &broken, &TrustLedger::new(), &SEED, KEY, &honest),
            SharedAdmission::Refuse(RefuseReason::BadPosture)
        );
    }

    #[test]
    fn recomputing_a_lie_quarantines_its_builder() {
        let lie = value(b"evil");
        let offer = SharedMemoOffer {
            receipts: vec![sign_value(&builder(2), KEY, &lie).unwrap()],
            value: lie,
        };
        let mut ledger = TrustLedger::new();
        assert_eq!(
            admit_offer(&pure(), &trusted(2), &ledger, &SEED, KEY, &offer),
            SharedAdmission::Serve {
                vouched_by: vec![builder(2).verifying_key().to_bytes()]
            }
        );
        // A spot check or an always-reconstruct peer recomputes the truth.
        let outcome = audit_offer(&mut ledger, KEY, &value(b"view"), &offer).unwrap();
        assert_eq!(outcome.quarantined.len(), 1);
        assert_eq!(
            admit_offer(&pure(), &trusted(2), &ledger, &SEED, KEY, &offer),
            SharedAdmission::Reconstruct(ReconstructReason::NoTrustedReceipt)
        );
    }

    #[test]
    fn shared_keys_are_partitioned_by_scope() {
        let a = shared_key(&[1; 32], "tenant-a", KEY).unwrap();
        assert_eq!(a.len(), 64);
        assert_ne!(a, KEY);
        assert_ne!(a, shared_key(&[1; 32], "tenant-b", KEY).unwrap());
        assert_eq!(parse_key(&a).map(|bytes| to_hex(&bytes)), Some(a));
        assert!(shared_key(&[1; 32], "tenant-a", "nothex").is_none());
    }
}
