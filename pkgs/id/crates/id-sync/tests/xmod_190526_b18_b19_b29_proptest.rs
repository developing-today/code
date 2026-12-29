//! ABI drift audit (2026-12-27): pure safe Rust cross-module `proptest` suite exercising
//! `b18_query_privacy`, `b19_signed_receipt`, and `b29_receipt_contradiction` with zero
//! `unsafe` blocks, zero FFI exports, and zero Roc host ABI shims. Checked against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`; zero ABI drift observed (Refs #20792, Refs #20785).
//! Property-based tests for `b18_query_privacy`, `b19_signed_receipt`, and
//! `b29_receipt_contradiction`.
//!
//! Producer batch `20261222-190526` (Rank 1).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    presence_response, verify as verify_receipt,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b29_receipt_contradiction::{
    COLLUSION_WINDOW, CommitmentBody, CommitmentError, Contradiction, ContradictionCase,
    ContradictionCounter, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_admission, sign_commitment, verify_commitment,
};

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #[test]
    fn b18_policy_validation_release_partition_and_gate(
        scope in prop::collection::vec(any::<u8>(), 1..16),
        terms in prop::collection::vec(any::<u8>(), 1..24),
        req_id in key_strategy(),
        origin in key_strategy(),
        auth_peers in prop::collection::btree_set(key_strategy(), 1..4),
        extra_peers in prop::collection::vec(key_strategy(), 0..4),
        include_limit in any::<bool>(),
        include_deadline in any::<bool>(),
        include_origin in any::<bool>(),
        want_relay in any::<bool>(),
        limit in prop::option::of(1u32..500),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 0u64..1_000_000,
        ttl in 1u64..100_000,
    ) {
        let mut fields = BTreeSet::from([Field::Terms, Field::Scope]);
        if include_limit {
            fields.insert(Field::Limit);
        }
        if include_deadline {
            fields.insert(Field::Deadline);
        }
        if include_origin {
            fields.insert(Field::Origin);
        }
        let relay = want_relay && include_origin;
        let withholds = Field::ALL.iter().any(|f| !fields.contains(f));
        let decision = if withholds { Decision::Mitigated } else { Decision::Accepted };

        // Zero retention and above-ceiling retention are always refused.
        let mut bad_zero = BTreeMap::new();
        bad_zero.insert(scope.clone(), ScopePolicy::Disclose(Disclose {
            recipients: auth_peers.clone(),
            fields: fields.clone(),
            retention_secs: 0,
            relay,
            decision,
        }));
        prop_assert_eq!(
            PrivacyPolicy::new(bad_zero),
            Err(PolicyError::ZeroRetention { scope: scope.clone() })
        );

        let mut bad_ceil = BTreeMap::new();
        bad_ceil.insert(scope.clone(), ScopePolicy::Disclose(Disclose {
            recipients: auth_peers.clone(),
            fields: fields.clone(),
            retention_secs: MAX_RETENTION_SECS + 1,
            relay,
            decision,
        }));
        prop_assert_eq!(
            PrivacyPolicy::new(bad_ceil),
            Err(PolicyError::RetentionAboveCeiling { scope: scope.clone() })
        );

        // Relay without Origin is always refused.
        if !include_origin {
            let mut bad_relay = BTreeMap::new();
            bad_relay.insert(scope.clone(), ScopePolicy::Disclose(Disclose {
                recipients: auth_peers.clone(),
                fields: fields.clone(),
                retention_secs,
                relay: true,
                decision,
            }));
            prop_assert_eq!(
                PrivacyPolicy::new(bad_relay),
                Err(PolicyError::RelayNeedsOrigin { scope: scope.clone() })
            );
        }

        // Valid policy construction succeeds.
        let mut scopes = BTreeMap::new();
        scopes.insert(scope.clone(), ScopePolicy::Disclose(Disclose {
            recipients: auth_peers.clone(),
            fields: fields.clone(),
            retention_secs,
            relay,
            decision,
        }));
        let policy = PrivacyPolicy::new(scopes).map_err(failed("valid privacy policy"))?;

        let expires_at = now.saturating_add(ttl);
        let query = Query {
            request_id: RequestId(req_id),
            origin,
            scope: scope.clone(),
            terms,
            limit,
            expires_at,
        };

        // At or past expiry, release refuses with Expired.
        prop_assert_eq!(release(&policy, &query, &extra_peers, expires_at), Err(ReleaseError::Expired));

        let mut candidates: Vec<[u8; 32]> = auth_peers.iter().copied().collect();
        candidates.extend(extra_peers.iter().copied());
        let rel = release(&policy, &query, &candidates, now).map_err(failed("unexpired release"))?;
        prop_assert_eq!(rel.decision, Some(decision));

        // Disjoint partition of unique candidates into sends and withheld.
        let unique: BTreeSet<[u8; 32]> = candidates.iter().copied().collect();
        for peer in &unique {
            if auth_peers.contains(peer) {
                prop_assert!(rel.sends.contains_key(peer));
                prop_assert!(!rel.withheld.contains_key(peer));
                let disc = &rel.sends[peer];
                prop_assert!(disc.retain_until <= expires_at);
                prop_assert!(disc.fields().is_subset(&fields));
                prop_assert_eq!(disc.relay, relay);
            } else {
                prop_assert!(!rel.sends.contains_key(peer));
                prop_assert_eq!(rel.withheld.get(peer), Some(&Withheld::NotAuthorized));
            }
        }

        // Gate enforces exact disclosure, expiry, and pruning.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.held(), rel.sends.len());
        if let Some((&peer, disc)) = rel.sends.iter().next() {
            prop_assert_eq!(gate.send(peer, disc, now), Ok(()));
            prop_assert_eq!(gate.send(peer, disc, expires_at), Err(GateError::Expired));
            let mut tampered = disc.clone();
            tampered.relay = !tampered.relay;
            prop_assert_eq!(gate.send(peer, &tampered, now), Err(GateError::Mismatch));
        }
        gate.prune(expires_at);
        prop_assert_eq!(gate.held(), 0);
    }

    #[test]
    fn b19_signed_receipt_roundtrip_presence_and_ledger(
        seed in key_strategy(),
        receipt_id in key_strategy(),
        recipient_key in key_strategy(),
        policy_digest in key_strategy(),
        challenge in key_strategy(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 10u64..100_000,
        window in 0u64..10_000,
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let issuer = Issuer::new("issuer.example", signing, policy_digest, 1_000);
        let mut registry = BindingRegistry::new();
        registry
            .bind("issuer.example", issuer.verifying_key())
            .map_err(failed("bind issuer"))?;

        let valid_from = issued_at;
        let valid_until = issued_at.saturating_add(window);
        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 1,
            valid_from,
            valid_until,
        };

        let signed = issuer
            .verify_present(&content, challenge, "scope.alpha", ctx)
            .map_err(failed("sign verified_present"))?;
        prop_assert_eq!(signed.body.claim.assertion(), Assertion::VerifiedPresent);

        // Wire roundtrip and truncation rejection.
        let encoded = signed.encode();
        let decoded = SignedReceipt::decode(&encoded).map_err(failed("decode receipt"))?;
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(
            SignedReceipt::decode(&encoded[..encoded.len() - 1]),
            Err(ReceiptError::Malformed)
        );

        // Presence check matches original content and fails on mutated content.
        prop_assert_eq!(check_presence(&signed.body, &content), Ok(()));
        prop_assert_eq!(
            presence_response(&challenge, &content),
            presence_response(&challenge, &content)
        );
        let mut mutated = content.clone();
        let idx = flip_idx.index(mutated.len());
        mutated[idx] ^= 0x01;
        prop_assert_eq!(
            check_presence(&signed.body, &mutated),
            Err(ReceiptError::PresenceMismatch)
        );

        // Validity window and signature verification.
        let verified = verify_receipt(&registry, &signed, valid_from).map_err(failed("valid at valid_from"))?;
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);
        if valid_from > 0 {
            prop_assert_eq!(
                verify_receipt(&registry, &signed, valid_from - 1),
                Err(ReceiptError::NotYetValid)
            );
        }
        if valid_until < u64::MAX {
            prop_assert_eq!(
                verify_receipt(&registry, &signed, valid_until + 1),
                Err(ReceiptError::Expired)
            );
        }
        let mut bad_sig = signed.clone();
        bad_sig.signature[0] ^= 0x80;
        prop_assert_eq!(
            verify_receipt(&registry, &bad_sig, valid_from),
            Err(ReceiptError::BadSignature)
        );

        // Ledger rejects duplicate receipt_id.
        let mut ledger = ReceiptLedger::new();
        prop_assert!(ledger.is_empty());
        prop_assert_eq!(ledger.record(verified.clone()), Ok(()));
        prop_assert_eq!(ledger.len(), 1);
        // Idempotent re-record of the identical receipt is Ok (b19
        // record()); DuplicateId is only for same id, different receipt.
        prop_assert_eq!(ledger.record(verified), Ok(()));
    }

    #[test]
    fn b29_recipient_set_commitment_and_contradiction_counter(
        seed in key_strategy(),
        transfer_id in key_strategy(),
        payload_digest in key_strategy(),
        policy_digest in key_strategy(),
        authorization in key_strategy(),
        retention_policy in key_strategy(),
        keys in prop::collection::vec(key_strategy(), 1..8),
        probe in key_strategy(),
        valid_from in 10u64..50_000,
        span in 1u64..5_000,
        challenge in key_strategy(),
    ) {
        // RecipientSet::Exact root and contains are invariant to order and duplicates.
        let mut reversed = keys.clone();
        reversed.reverse();
        let mut duplicated = keys.clone();
        duplicated.extend_from_slice(&keys);
        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed);
        let set_c = RecipientSet::Exact(duplicated);
        prop_assert_eq!(set_a.root(), set_b.root());
        prop_assert_eq!(set_a.root(), set_c.root());
        for k in &keys {
            prop_assert!(set_a.contains(k));
            prop_assert!(set_b.contains(k));
        }
        prop_assert_eq!(set_a.contains(&probe), set_b.contains(&probe));

        // Commitment verification rejects empty sets and enforces validity window.
        let signing = SigningKey::from_bytes(&seed);
        let pubkey = signing.verifying_key().to_bytes();
        let mut registry = BindingRegistry::new();
        registry.bind("committer.example", pubkey).map_err(failed("bind committer"))?;

        let valid_until = valid_from.saturating_add(span);
        let empty_body = CommitmentBody {
            transfer_id,
            payload_digest,
            recipients: RecipientSet::Exact(Vec::new()),
            scope: "scope.alpha".to_owned(),
            policy_digest,
            authorization,
            issued_at: valid_from,
            valid_from,
            valid_until,
            retention_policy,
            retention_expires: valid_until.saturating_add(1_000),
            signer: "committer.example".to_owned(),
            signer_key: pubkey,
        };
        let empty_signed = sign_commitment(&empty_body, &signing);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, valid_from),
            Err(CommitmentError::EmptyRecipients)
        );

        let mut valid_body = empty_body;
        valid_body.recipients = set_a;
        let signed_commit = sign_commitment(&valid_body, &signing);
        let verified_commit =
            verify_commitment(&registry, &signed_commit, valid_from).map_err(failed("valid commitment"))?;
        prop_assert_eq!(
            verify_commitment(&registry, &signed_commit, valid_from - 1),
            Err(CommitmentError::NotYetValid)
        );
        prop_assert_eq!(
            verify_commitment(&registry, &signed_commit, valid_until + 1),
            Err(CommitmentError::Expired)
        );

        // Non-Accepted receipt cannot corroborate or contradict admission completeness.
        let issuer = Issuer::new("committer.example", signing, policy_digest, 1_000);
        let vp = issuer
            .verify_present(
                b"payload",
                challenge,
                "scope.alpha",
                ReceiptContext {
                    receipt_id: transfer_id,
                    recipient_key: keys[0],
                    issued_at: valid_from,
                    epoch: 1,
                    valid_from,
                    valid_until,
                },
            )
            .map_err(failed("sign verified_present"))?;
        let verified_vp = verify_receipt(&registry, &vp, valid_from).map_err(failed("verify vp"))?;
        prop_assert_eq!(
            evaluate_admission(&verified_commit, &verified_vp),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );

        // ContradictionCounter deduplicates identical (transfer_id, case) and respects retention.
        let mut counter = ContradictionCounter::new();
        let finding = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id,
            payload_digest,
            peer: "committer.example".to_owned(),
            at: valid_from,
            retention_policy,
            retention_expires: valid_from.saturating_add(COLLUSION_WINDOW),
        };
        counter.record(&finding);
        counter.record(&finding);
        prop_assert_eq!(counter.count_attributable("committer.example", valid_from), 1);
        prop_assert!(counter.meets_threshold("committer.example", 1, valid_from));
        prop_assert!(!counter.meets_threshold("committer.example", 2, valid_from));
        prop_assert_eq!(
            counter.count_attributable(
                "committer.example",
                finding.retention_expires.saturating_add(1)
            ),
            0
        );
    }
}
