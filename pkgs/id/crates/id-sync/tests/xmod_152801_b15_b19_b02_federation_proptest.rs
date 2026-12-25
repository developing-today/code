//! Cross-module property-based tests for federation slices
//! `b15_peer_priority`, `b19_signed_receipt`, and `b02_key_revocation`
//! (Run 20261224-152801).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b20_request_identity::RequestId;
use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b02_key_revocation::{
    Decision, DenyReason, RecordStatus, RevalidationEvidence, RevocationError, RevocationReason,
    RevocationRecord, RevocationRegistry, RevocationSubject,
};
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, StopReason, plan,
};
use id_sync::federation::slices::b19_signed_receipt::{
    Assertion, Issuer, ReceiptContext, ReceiptError, ReceiptLedger, SignedReceipt, check_presence,
    verify,
};
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(peer_id: &str, class: PeerClass) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "scope-main".to_owned(),
        policy_version: 1,
        valid_from: Some(10),
        expires_at: Some(1000),
    }
}

proptest! {
    #[test]
    fn b15_plan_partitions_remotes_and_demotes_down_peers(
        request_id in any::<[u8; 32]>(),
        priorities in prop::collection::vec(0u32..50, 2..12),
        down_idx in 0usize..12,
    ) {
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        for (i, prio) in priorities.iter().copied().enumerate() {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: prio,
            });
            policies.insert(pid.clone(), make_policy(&pid, PeerClass::FullyTrusted));
        }
        // Add one duplicate entry to exercise DuplicateEntry skip.
        remotes.push(remotes[0].clone());

        let down_peer = format!("peer-{}", down_idx % priorities.len());
        let mut advice = RoutingAdvice::default();
        advice.down.insert(down_peer.clone());

        let disabled = BTreeSet::new();
        let p = plan(RequestId(request_id), &remotes, &policies, &disabled, Some(&advice), 100);

        prop_assert_eq!(p.eligible_count() + p.skipped_count(), remotes.len());
        prop_assert_eq!(p.skipped_count(), 1);
        prop_assert_eq!(p.skipped[0].1, SkipReason::DuplicateEntry);
        // The single down peer must appear last in the eligible order.
        prop_assert_eq!(p.order.last(), Some(&down_peer));

        // Search must enforce local-first ordering and exhaust all eligible remotes.
        let mut search = Search::new(p.clone(), 100, false, 500);
        prop_assert_eq!(search.next(100), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        for expected_peer in &p.order {
            prop_assert_eq!(search.next(100), Ok(Next::Ask(expected_peer.clone())));
            prop_assert_eq!(search.record_remote(expected_peer, Answer::NotFound), Ok(()));
        }
        prop_assert_eq!(search.next(100), Ok(Next::Stop(StopReason::Exhausted)));
        prop_assert!(search.is_stopped());
        prop_assert_eq!(search.remaining_remotes(), 0);
    }

    #[test]
    fn b19_signed_receipt_roundtrip_presence_and_ledger_totals(
        key_seed in any::<[u8; 32]>(),
        recipient_key in any::<[u8; 32]>(),
        receipt_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        challenge in any::<[u8; 32]>(),
        content in prop::collection::vec(any::<u8>(), 1..128),
        issued_at in 100u64..10_000u64,
        retention_delta in 1u64..500u64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let issuer = Issuer::new("node-alpha", signing_key, policy_digest, 500);
        let mut bindings = BindingRegistry::new();
        bindings.bind("node-alpha", issuer.verifying_key()).expect("bind issuer");

        let ctx = ReceiptContext {
            receipt_id,
            recipient_key,
            issued_at,
            epoch: 3,
            valid_from: issued_at,
            valid_until: issued_at + 200,
        };

        let presence = issuer
            .verify_present(&content, challenge, "scope-a", ctx)
            .expect("sign presence receipt");
        let encoded = presence.encode();
        let decoded = SignedReceipt::decode(&encoded).expect("decode presence receipt");
        prop_assert_eq!(&decoded, &presence);
        prop_assert!(check_presence(&decoded.body, &content).is_ok());

        let mut mutated = content.clone();
        mutated[0] ^= 0xff;
        prop_assert_eq!(
            check_presence(&decoded.body, &mutated),
            Err(ReceiptError::PresenceMismatch)
        );

        // Validity interval boundaries.
        prop_assert_eq!(
            verify(&bindings, &decoded, issued_at.saturating_sub(1)),
            Err(ReceiptError::NotYetValid)
        );
        prop_assert_eq!(
            verify(&bindings, &decoded, issued_at + 201),
            Err(ReceiptError::Expired)
        );
        let verified = verify(&bindings, &decoded, issued_at).expect("valid at issued_at");
        prop_assert_eq!(verified.assertion(), Assertion::VerifiedPresent);

        // Retention commitment respects max_retention cap.
        let mut retain_ctx = ctx;
        retain_ctx.receipt_id[0] ^= 0x55;
        let retained = issuer
            .retain_until([7u8; 32], "scope-a", issued_at + retention_delta, retain_ctx)
            .expect("within max_retention");
        let verified_ret = verify(&bindings, &retained, issued_at).expect("verify retained");

        let mut ledger = ReceiptLedger::new();
        ledger.record(verified).expect("record presence");
        ledger.record(verified_ret).expect("record retention");
        let summary = ledger.summary_at(issued_at);
        prop_assert_eq!(
            summary.accepted + summary.retained_until + summary.verified_present,
            ledger.len()
        );
        prop_assert_eq!(summary.active_at_now + summary.expired_at_now, ledger.len());
    }

    #[test]
    fn b02_revocation_blocks_admission_and_integrates_with_b15_disabled_set(
        key_bytes in any::<[u8; 32]>(),
        request_id in any::<[u8; 32]>(),
        eff_from in 100u64..1000u64,
        span in 1u64..500u64,
    ) {
        let mut reg = RevocationRegistry::new();
        // Admit one record before effective_from, one at effective_from.
        reg.admit(
            "rec-early".to_owned(),
            key_bytes,
            "peer-x".to_owned(),
            eff_from - 10,
            1,
            None,
            b"payload-early".to_vec(),
        )
        .expect("early admission allowed");
        reg.admit(
            "rec-during".to_owned(),
            key_bytes,
            "peer-x".to_owned(),
            eff_from + 1,
            1,
            None,
            b"payload-during".to_vec(),
        )
        .expect("late-learned revocation allows prior admission");

        let rev = RevocationRecord {
            record_id: "rev-1".to_owned(),
            subject: RevocationSubject::Peer("peer-x".to_owned()),
            effective_from: eff_from,
            effective_until: Some(eff_from + span),
            reason: RevocationReason::AdministrativeDisable,
            recorded_at: eff_from + 2,
        };
        prop_assert!(rev.interval_valid());
        prop_assert!(rev.covers(eff_from));
        prop_assert!(!rev.covers(eff_from + span));

        let affected = reg.apply_revocation(rev).expect("apply revocation");
        prop_assert_eq!(affected.len(), if span > 1 { 2 } else { 1 });

        prop_assert_eq!(
            reg.admission_decision(&key_bytes, "peer-x", eff_from),
            Decision::Deny(DenyReason::DisabledPeer)
        );
        prop_assert_eq!(
            reg.admit(
                "rec-blocked".to_owned(),
                key_bytes,
                "peer-x".to_owned(),
                eff_from,
                1,
                None,
                b"blocked".to_vec(),
            ),
            Err(RevocationError::DisabledPeer)
        );

        // Early record is Flagged; during record is Quarantined, unless it
        // was admitted exactly at the exclusive `until` (span == 1), which
        // leaves it Accepted and untouched.
        let early = reg.find_record("rec-early").expect("early exists");
        let during = reg.find_record("rec-during").expect("during exists");
        prop_assert!(matches!(early.status, RecordStatus::Flagged { .. }), "expected Flagged");
        if span > 1 {
            prop_assert!(matches!(during.status, RecordStatus::Quarantined { .. }), "expected Quarantined");
        } else {
            prop_assert!(matches!(during.status, RecordStatus::Accepted), "expected Accepted");
        }

        // Witness covering early admission clears it.
        reg.revalidate(
            "rec-early",
            &RevalidationEvidence::WitnessedGoodThrough {
                through: eff_from - 10,
            },
            eff_from + 3,
        )
        .expect("witness clears early record");
        let summary = reg.summary_at(eff_from);
        prop_assert_eq!(
            summary.accepted_records
                + summary.flagged_records
                + summary.quarantined_records
                + summary.revalidated_records,
            reg.records().len()
        );

        // Cross-module: feeding revoked peer into b15::plan skips it as Disabled.
        let remotes = vec![RemoteEntry {
            peer_id: "peer-x".to_owned(),
            priority: 0,
        }];
        let mut policies = BTreeMap::new();
        policies.insert(
            "peer-x".to_owned(),
            make_policy("peer-x", PeerClass::FullyTrusted),
        );
        let mut disabled = BTreeSet::new();
        if reg.is_peer_blocked_at("peer-x", eff_from) {
            disabled.insert("peer-x".to_owned());
        }
        let p = plan(RequestId(request_id), &remotes, &policies, &disabled, None, 100);
        prop_assert!(p.is_empty());
        prop_assert_eq!(p.skipped, vec![("peer-x".to_owned(), SkipReason::Disabled)]);
    }
}
