//! Property-based audit tests for `b27_claim_log`, `b28_takeover_response`,
//! and `b29_receipt_contradiction`.
//!
//! Crate Audit 1A (`id-sync`) — `2026-12-24T19:08:19Z` (producer-complete, statically audited).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b05_signer_binding::BindingRegistry;
use id_sync::federation::slices::b27_claim_log::{
    ClaimLog, EventBody, EventKind, MAX_STATEMENT_BYTES, SignedEvent, sign_event,
};
use id_sync::federation::slices::b28_takeover_response::{
    Cause, Declaration, IncidentKind, Refusal, TakeoverError, TakeoverResponder, Window,
};
use id_sync::federation::slices::b29_receipt_contradiction::{
    Contradiction, ContradictionCase, ContradictionCounter, RecipientSet, finding_statement,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn b27_signed_event_wire_roundtrip_truncation_and_reputation_neutrality(
        author_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        statement in prop::collection::vec(any::<u8>(), 1..=256),
        issued_at in 1u64..100_000,
        ttl in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&author_seed);
        let author_key = key.verifying_key().to_bytes();

        let body = EventBody {
            event_id,
            kind: EventKind::Claim,
            author: "peer-alpha".to_owned(),
            author_key,
            subject: "peer-beta".to_owned(),
            in_reply_to: None,
            statement,
            issued_at,
            policy_digest,
            expires_at: issued_at.saturating_add(ttl),
        };
        prop_assert_eq!(body.canonical_bytes(), body.canonical_bytes());

        let signed = sign_event(&body, &key);
        let encoded = signed.encode();
        let decoded = SignedEvent::decode(&encoded).expect("valid encoded event decodes");
        prop_assert_eq!(decoded, signed);

        // Truncating any non-empty prefix of the encoded frame must fail decode cleanly.
        if encoded.len() > 1 {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(SignedEvent::decode(truncated).is_err());
        }

        // Appending into ClaimLog preserves reputation neutrality on all evidence items.
        let mut bindings = BindingRegistry::new();
        bindings
            .bind("peer-alpha", author_key)
            .expect("bind author key");
        let mut log = ClaimLog::new();
        let appended_id = log.append(&bindings, &encoded).expect("append valid claim");
        prop_assert_eq!(appended_id, event_id);
        prop_assert!(log.contains(&event_id));
        prop_assert_eq!(log.count_for_subject("peer-beta"), 1);

        let summary = log.summary();
        prop_assert_eq!(summary.total_events, 1);
        prop_assert_eq!(summary.claims, 1);
        prop_assert_eq!(summary.replies, 0);
        prop_assert_eq!(summary.distinct_authors, 1);
        prop_assert_eq!(summary.distinct_subjects, 1);

        for ev in log.evidence() {
            prop_assert!(!ev.alters_reputation_score());
            prop_assert_eq!(ev.reputation_delta(), 0);
        }
    }

    #[test]
    fn b28_takeover_responder_blast_radius_window_partition_and_hostile_refusal(
        key_a in any::<[u8; 32]>(),
        obj_prior in any::<[u8; 32]>(),
        obj_suspect in any::<[u8; 32]>(),
        enroll_at in 1u64..1_000,
        prior_offset in 1u64..500,
        suspect_offset in 1u64..500,
        is_undetermined in any::<bool>(),
    ) {
        let mut responder = TakeoverResponder::new();
        responder
            .enroll_server("srv-1", key_a, enroll_at)
            .expect("enroll server");
        prop_assert!(responder.is_server_enrolled("srv-1"));
        prop_assert_eq!(responder.server_count(), 1);

        // Duplicate server enrollment is rejected.
        let dup = responder.enroll_server("srv-1", key_a, enroll_at);
        prop_assert!(matches!(dup, Err(TakeoverError::DuplicateServer(_))));

        let prior_at = enroll_at.saturating_add(prior_offset);
        let suspected_from = prior_at.saturating_add(1);
        let suspect_at = suspected_from.saturating_add(suspect_offset);
        let detected_at = suspect_at.saturating_add(1);

        responder
            .admit("rec-prior", obj_prior, key_a, "srv-1", prior_at, None, b"p".to_vec())
            .expect("admit prior record");
        responder
            .admit("rec-suspect", obj_suspect, key_a, "srv-1", suspect_at, None, b"s".to_vec())
            .expect("admit suspect record");

        let kind = if is_undetermined {
            IncidentKind::Undetermined
        } else {
            IncidentKind::ServerTakeover
        };
        let blast = responder
            .declare(
                Declaration {
                    incident_id: "inc-1".to_owned(),
                    server: "srv-1".to_owned(),
                    kind,
                    suspected_from,
                },
                detected_at,
            )
            .expect("declare takeover incident");

        prop_assert!(blast.cause.server_hostile());
        prop_assert_eq!(
            blast.cause,
            if is_undetermined {
                Cause::Indeterminate
            } else {
                Cause::ServerTakeover
            }
        );
        prop_assert_eq!(blast.record_count(), 2);
        prop_assert_eq!(blast.count_in_window(Window::Prior), 1);
        prop_assert_eq!(blast.count_in_window(Window::Suspect), 1);
        prop_assert!(blast.in_window(Window::Prior).contains("rec-prior"));
        prop_assert!(blast.in_window(Window::Suspect).contains("rec-suspect"));
        prop_assert_eq!(responder.incident_count(), 1);
        prop_assert_eq!(responder.hostile_incident_count(), 1);

        // Subsequent admission decision for the revoked key / disabled server fails closed.
        let dec = responder.decision(&key_a, "srv-1", detected_at);
        prop_assert!(matches!(
            dec,
            Err(Refusal::RevokedKey | Refusal::DisabledPeer | Refusal::HostileLineage)
        ));
    }

    #[test]
    fn b29_recipient_set_merkle_root_permutation_invariance_and_counter_pruning(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        transfer_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        retention_policy in any::<[u8; 32]>(),
        at in 10u64..10_000,
        ttl in 1u64..5_000,
    ) {
        // Merkle root over Exact recipient sets is invariant to order and duplicates.
        let mut reversed = keys.clone();
        reversed.reverse();
        let mut with_dups = keys.clone();
        with_dups.extend_from_slice(&keys);

        let set_a = RecipientSet::Exact(keys.clone());
        let set_b = RecipientSet::Exact(reversed);
        let set_c = RecipientSet::Exact(with_dups);
        prop_assert_eq!(set_a.root(), set_b.root());
        prop_assert_eq!(set_a.root(), set_c.root());

        let unique: BTreeSet<[u8; 32]> = keys.iter().copied().collect();
        for k in &unique {
            prop_assert!(set_a.contains(k));
        }

        // ContradictionCounter deduplicates re-reports of the same (transfer_id, payload_digest)
        // and prunes expired findings cleanly.
        let expires = at.saturating_add(ttl);
        let finding = Contradiction {
            case: ContradictionCase::NonMemberAdmission,
            transfer_id,
            payload_digest,
            peer: "peer-x".to_owned(),
            at,
            retention_policy,
            retention_expires: expires,
        };
        prop_assert!(finding.is_live(expires));
        if expires < u64::MAX {
            prop_assert!(!finding.is_live(expires + 1));
        }

        let stmt = finding_statement(&finding).expect("finding statement encodes");
        prop_assert!(!stmt.is_empty());
        prop_assert!(stmt.len() <= MAX_STATEMENT_BYTES);

        let mut counter = ContradictionCounter::new();
        counter.record(&finding);
        counter.record(&finding);
        prop_assert_eq!(counter.len(), 2);
        prop_assert_eq!(counter.count_attributable("peer-x", expires), 1);
        prop_assert!(counter.meets_threshold("peer-x", 1, expires));
        prop_assert!(!counter.meets_threshold("peer-x", 2, expires));

        if expires < u64::MAX {
            let pruned = counter.prune_expired(expires + 1);
            prop_assert_eq!(pruned, 2);
            prop_assert!(counter.is_empty());
            prop_assert_eq!(counter.count_attributable("peer-x", expires + 1), 0);
        }
    }
}
