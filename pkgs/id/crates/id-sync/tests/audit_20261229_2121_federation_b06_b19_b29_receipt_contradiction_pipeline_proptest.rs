//! Property-based integration tests for the B05 + B06 + B19 + B27 + B29 + B32
//! observed rejection log, signed receipt, recipient-list contradiction detection,
//! collusion counter, and public-log publication pipeline.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, GENESIS, KeyStatus, ObservedGate, RejectionEvent, RejectionExporter, Visibility,
    verify_chain,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Holding, InventoryObservation, Issuer, ReceiptContext, ReceiptError, ReceiptLedger,
    SignedReceipt, check_presence, verify,
};
use id_sync::federation::slices::b27_claim_log::ClaimLog;
use id_sync::federation::slices::b29_receipt_contradiction::{
    CommitmentBody, CommitmentError, ContradictionCase, ContradictionCounter,
    DEFAULT_COLLUSION_THRESHOLD, InsufficientReason, MismatchDimension, RecipientSet, Verdict,
    evaluate_admission, evaluate_commitments, evaluate_receipts, publish_finding, sign_commitment,
    verify_commitment,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

struct VecExporter {
    seen: Vec<RejectionEvent>,
}

impl RejectionExporter for VecExporter {
    fn export(&mut self, event: &RejectionEvent) {
        self.seen.push(event.clone());
    }
}

fn auth_for(identity: &str, key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

proptest! {
    #[test]
    fn b06_observed_gate_chains_rejections_and_detects_tampering(
        seed_good in any::<[u8; 32]>(),
        seed_other in any::<[u8; 32]>(),
        ev_id1 in any::<[u8; 32]>(),
        ev_id2 in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now in 200u64..1000,
    ) {
        prop_assume!(seed_good != seed_other);
        prop_assume!(ev_id1 != ev_id2);

        let key_good = SigningKey::from_bytes(&seed_good);
        let key_other = SigningKey::from_bytes(&seed_other);
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut observed = ObservedGate::new(
            vec![auth_for("alice", &key_good, &["sync/write"])],
            freshness,
        );
        prop_assert_eq!(observed.log().head(), GENESIS);
        prop_assert!(observed.log().verify_chain().is_ok());

        observed.enable_export(Box::new(VecExporter { seen: Vec::new() }));
        prop_assert!(observed.export_enabled());

        // 1. Unsigned envelope -> rejected & recorded.
        let mut unsigned_env = sign_envelope(&key_good, "alice", "sync/write", &payload, ev_id1, now);
        unsigned_env.signature = None;
        prop_assert_eq!(
            observed.admit(IngressPath::Remote, &unsigned_env, now),
            Err(RejectReason::Unsigned)
        );

        // 2. Unbound signer -> rejected & recorded with KeyStatus::Unbound.
        let unknown_env = sign_envelope(&key_other, "mallory", "sync/write", &payload, ev_id2, now);
        prop_assert_eq!(
            observed.admit(IngressPath::Hosted, &unknown_env, now),
            Err(RejectReason::UnknownSigner)
        );

        // 3. Valid envelope -> admitted, does NOT append to rejection log.
        let valid_env = sign_envelope(&key_good, "alice", "sync/write", &payload, ev_id1, now);
        prop_assert!(observed.admit(IngressPath::Remote, &valid_env, now).is_ok());

        // 4. Replay of valid_env -> rejected as Replay & chained.
        prop_assert_eq!(
            observed.admit(IngressPath::Remote, &valid_env, now),
            Err(RejectReason::Replay)
        );

        prop_assert_eq!(observed.log().len(), 3);
        prop_assert!(observed.log().verify_chain().is_ok());

        let snap = observed.snapshot();
        prop_assert_eq!(snap.total_rejections, 3);
        prop_assert_eq!(snap.unsigned_rejections, 1);
        prop_assert_eq!(snap.unbound_key_rejections, 1);
        prop_assert_eq!(snap.counts_by_class.get("replay").copied(), Some(1));

        let events = observed.log().events();
        prop_assert_eq!(events[0].visibility, Visibility::LocalOnly);
        prop_assert_eq!(&events[1].key_status, &KeyStatus::Unbound);
        prop_assert_eq!(events[2].prev, events[1].digest());

        // Tampering with a recorded event breaks chain verification at the next link.
        let mut tampered = events.to_vec();
        tampered[0].observed_at = tampered[0].observed_at.saturating_add(1);
        prop_assert_eq!(verify_chain(&tampered), Err(ChainError::Link(1)));

        // Disabling export returns the exporter while keeping rejection fail-closed.
        prop_assert!(observed.disable_export().is_some());
        prop_assert!(!observed.export_enabled());
    }

    #[test]
    fn b19_receipt_issuance_wire_roundtrip_presence_and_ledger_invariants(
        issuer_seed in any::<[u8; 32]>(),
        sender_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        r_acc_id in any::<[u8; 32]>(),
        r_ret_id in any::<[u8; 32]>(),
        r_pre_id in any::<[u8; 32]>(),
        ev_id in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..64),
        now in 100u64..500,
    ) {
        prop_assume!(r_acc_id != r_ret_id && r_ret_id != r_pre_id && r_acc_id != r_pre_id);

        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let sender_key = SigningKey::from_bytes(&sender_seed);
        let policy_digest = [0x42; 32];

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("issuer-node", issuer_key.verifying_key().to_bytes()).is_ok());

        let mut gate = IngestGate::new(
            vec![auth_for("sender", &sender_key, &["world/sync"])],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let issuer = Issuer::new("issuer-node", issuer_key, policy_digest, 120);

        let env = sign_envelope(&sender_key, "sender", "world/sync", &content, ev_id, now);
        let ctx_acc = ReceiptContext {
            receipt_id: r_acc_id,
            recipient_key,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 100,
        };
        let (_adm, acc_receipt) = issuer
            .accept(&mut gate, IngressPath::Remote, &env, ctx_acc)
            .unwrap();

        // Wire round-trip preserves exact signed receipt; trailing bytes fail closed.
        let encoded = acc_receipt.encode();
        prop_assert_eq!(SignedReceipt::decode(&encoded), Ok(acc_receipt.clone()));
        let mut with_trailing = encoded;
        with_trailing.push(0xFF);
        prop_assert_eq!(SignedReceipt::decode(&with_trailing), Err(ReceiptError::Malformed));

        // Verify valid window, NotYetValid, and Expired boundaries.
        let verified_acc = verify(&registry, &acc_receipt, now).unwrap();
        prop_assert_eq!(verified_acc.assertion(), Assertion::Accepted);
        prop_assert_eq!(verify(&registry, &acc_receipt, now - 1), Err(ReceiptError::NotYetValid));
        prop_assert_eq!(verify(&registry, &acc_receipt, now + 101), Err(ReceiptError::Expired));

        // Retention commitment respects issuer's max_retention policy cap.
        let ctx_ret = ReceiptContext {
            receipt_id: r_ret_id,
            ..ctx_acc
        };
        prop_assert_eq!(
            issuer.retain_until(payload_digest(&content), "world/sync", now + 121, ctx_ret),
            Err(ReceiptError::UnboundedRetention { cap: now + 120 })
        );
        let ret_receipt = issuer
            .retain_until(payload_digest(&content), "world/sync", now + 80, ctx_ret)
            .unwrap();
        let verified_ret = verify(&registry, &ret_receipt, now).unwrap();

        // VerifiedPresent receipt validates against held content and rejects mutated content.
        let ctx_pre = ReceiptContext {
            receipt_id: r_pre_id,
            ..ctx_acc
        };
        let pre_receipt = issuer
            .verify_present(&content, challenge, "world/sync", ctx_pre)
            .unwrap();
        prop_assert_eq!(check_presence(&pre_receipt.body, &content), Ok(()));
        let mut mutated = content.clone();
        mutated[0] ^= 0x01;
        prop_assert_eq!(
            check_presence(&pre_receipt.body, &mutated),
            Err(ReceiptError::PresenceMismatch)
        );
        let verified_pre = verify(&registry, &pre_receipt, now).unwrap();

        // Holding::admits_content is true ONLY for Accepted receipts, never StoredUnverified.
        prop_assert!(Holding::Receipt(Box::new(verified_acc.clone())).admits_content());
        prop_assert!(!Holding::Receipt(Box::new(verified_ret.clone())).admits_content());
        prop_assert!(!Holding::StoredUnverified(InventoryObservation {
            payload_digest: payload_digest(&content),
            observed_at: now,
            location: "disk".to_owned(),
        }).admits_content(), "stored-unverified holding must not admit content");

        let mut ledger = ReceiptLedger::new();
        prop_assert_eq!(ledger.record(verified_acc.clone()), Ok(()));
        prop_assert_eq!(ledger.record(verified_acc), Ok(())); // idempotent
        prop_assert_eq!(ledger.record(verified_ret), Ok(()));
        prop_assert_eq!(ledger.record(verified_pre), Ok(()));

        let summary = ledger.summary_at(now);
        prop_assert_eq!(summary.total, 3);
        prop_assert_eq!(summary.accepted, 1);
        prop_assert_eq!(summary.retained_until, 1);
        prop_assert_eq!(summary.verified_present, 1);
        prop_assert_eq!(summary.active_at_now, 3);
    }

    #[test]
    fn b29_contradiction_detection_counter_and_b27_public_log_publication(
        committer_seed in any::<[u8; 32]>(),
        issuer_seed in any::<[u8; 32]>(),
        reporter_seed in any::<[u8; 32]>(),
        member_key in any::<[u8; 32]>(),
        outsider_key in any::<[u8; 32]>(),
        transfer_1 in any::<[u8; 32]>(),
        transfer_2 in any::<[u8; 32]>(),
        transfer_3 in any::<[u8; 32]>(),
        ev_id in any::<[u8; 32]>(),
        claim_ev_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        now in 100u64..500,
    ) {
        prop_assume!(member_key != outsider_key);
        prop_assume!(transfer_1 != transfer_2 && transfer_2 != transfer_3 && transfer_1 != transfer_3);

        let committer_key = SigningKey::from_bytes(&committer_seed);
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let reporter_key = SigningKey::from_bytes(&reporter_seed);
        let policy_digest = [0x77; 32];
        let auth_digest = [0x88; 32];
        let retention_policy = [0x99; 32];
        let p_digest = payload_digest(&payload);

        let mut registry = BindingRegistry::new();
        prop_assert!(registry.bind("committer", committer_key.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind("issuer", issuer_key.verifying_key().to_bytes()).is_ok());
        prop_assert!(registry.bind("reporter", reporter_key.verifying_key().to_bytes()).is_ok());

        // Empty recipient set fails closed.
        let empty_body = CommitmentBody {
            transfer_id: transfer_1,
            payload_digest: p_digest,
            recipients: RecipientSet::Exact(Vec::new()),
            scope: "world/fed".to_owned(),
            policy_digest,
            authorization: auth_digest,
            issued_at: now,
            valid_from: now,
            valid_until: now + 100,
            retention_policy,
            retention_expires: now + 600,
            signer: "committer".to_owned(),
            signer_key: committer_key.verifying_key().to_bytes(),
        };
        let empty_signed = sign_commitment(&empty_body, &committer_key);
        prop_assert_eq!(
            verify_commitment(&registry, &empty_signed, now),
            Err(CommitmentError::EmptyRecipients)
        );

        let body_1 = CommitmentBody {
            recipients: RecipientSet::Exact(vec![member_key]),
            ..empty_body.clone()
        };
        let verified_c1 = verify_commitment(&registry, &sign_commitment(&body_1, &committer_key), now).unwrap();

        // Issue an Accepted receipt for outsider_key (not in committed exact set).
        let mut gate = IngestGate::new(
            vec![auth_for("issuer", &issuer_key, &["world/fed"])],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let issuer = Issuer::new("issuer", issuer_key.clone(), policy_digest, 200);
        let env = sign_envelope(&issuer_key, "issuer", "world/fed", &payload, ev_id, now);
        let ctx_out = ReceiptContext {
            receipt_id: [0x11; 32],
            recipient_key: outsider_key,
            issued_at: now,
            epoch: 1,
            valid_from: now,
            valid_until: now + 100,
        };
        let (_adm, out_receipt) = issuer
            .accept(&mut gate, IngressPath::Remote, &env, ctx_out)
            .unwrap();
        let verified_out = verify(&registry, &out_receipt, now).unwrap();

        // Non-member admission receipt yields ContradictionCase::NonMemberAdmission.
        prop_assert_eq!(
            evaluate_admission(&verified_c1, &verified_out),
            Verdict::Contradiction(ContradictionCase::NonMemberAdmission)
        );

        // Non-accepted receipt (RetainedUntil) is a ClaimSemantics mismatch, never a contradiction.
        let ret_r = issuer
            .retain_until(
                p_digest,
                "world/fed",
                now + 50,
                ReceiptContext {
                    receipt_id: [0x12; 32],
                    ..ctx_out
                },
            )
            .unwrap();
        let verified_ret = verify(&registry, &ret_r, now).unwrap();
        prop_assert_eq!(
            evaluate_admission(&verified_c1, &verified_ret),
            Verdict::InsufficientEvidence(InsufficientReason::Dimension(
                MismatchDimension::ClaimSemantics
            ))
        );

        // evaluate_receipts produces a Contradiction finding; publish it to B27 ClaimLog.
        let (verdict, maybe_finding) = evaluate_receipts(&verified_c1, &[verified_ret, verified_out]);
        prop_assert_eq!(verdict, Verdict::Contradiction(ContradictionCase::NonMemberAdmission));
        let finding_1 = maybe_finding.unwrap();
        prop_assert!(finding_1.is_live(now));

        let mut claim_log = ClaimLog::new();
        prop_assert_eq!(
            publish_finding(
                &mut claim_log,
                &registry,
                &finding_1,
                claim_ev_id,
                "reporter",
                &reporter_key,
                now
            ),
            Ok(claim_ev_id)
        );
        prop_assert_eq!(claim_log.len(), 1);

        // Divergent commitments for the same transfer yield DivergentCommitments.
        let body_div = CommitmentBody {
            recipients: RecipientSet::Exact(vec![outsider_key]),
            ..body_1.clone()
        };
        let verified_div = verify_commitment(&registry, &sign_commitment(&body_div, &committer_key), now).unwrap();
        let (div_verdict, div_finding) = evaluate_commitments(&verified_c1, &verified_div);
        prop_assert_eq!(div_verdict, Verdict::Contradiction(ContradictionCase::DivergentCommitments));
        prop_assert!(div_finding.is_some());

        // ContradictionCounter deduplicates re-reports of the same object and tracks threshold.
        let mut counter = ContradictionCounter::new();
        counter.record(&finding_1);
        counter.record(&finding_1); // duplicate object counts once
        prop_assert_eq!(counter.count_attributable("committer", now), 1);

        let mut finding_2 = finding_1.clone();
        finding_2.transfer_id = transfer_2;
        let mut finding_3 = finding_1.clone();
        finding_3.transfer_id = transfer_3;
        counter.record(&finding_2);
        counter.record(&finding_3);
        prop_assert!(counter.meets_threshold("committer", DEFAULT_COLLUSION_THRESHOLD, now));

        // Past retention_expires, findings no longer count and prune cleanly.
        prop_assert!(!counter.meets_threshold("committer", 1, now + 601));
        prop_assert_eq!(counter.prune_expired(now + 601), 4);
        prop_assert!(counter.is_empty());
    }
}
