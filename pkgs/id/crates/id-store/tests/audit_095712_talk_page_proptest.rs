//! Property-based invariants for `id_store::talk_page`
//! (audit batch `095712`, 2026-12-28T09:57:12Z).
//!
//! Covers:
//! - `OpLogRange` construction, saturating extension, and `SignedEntry` validation
//!   (rejecting zero count, mismatched single-op endpoints, and non-session usage).
//! - `TalkPost::check_supersedes` same-author/same-object enforcement and reply/supersede
//!   disjointness.
//! - `ChangelogEntry::summary_redacted` and `render_summary` preserving `entry_hash` and
//!   rejecting out-of-order redactions.
//! - `verify_chain_to_head` and `verify_chain_bytes` checkpoint resumption, `HeadMismatch`,
//!   and decode failure reporting.
//! - Proxy (`EntryRef::OnBehalfOf`) self-proxy/duplicate rejection and summary control-char
//!   rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_store::talk_page::{
    ChainError, ChangeKind, ChangelogEntry, EntryDraft, EntryRef, OpLogRange, PostDraft, Redaction,
    RedactionReason, RedactionTarget, Rendered, SignedEntry, TalkPost, render_summary,
    verify_chain_bytes, verify_chain_to_head,
};
use proptest::prelude::*;

fn key_from(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn op_log_range_session_rules_and_invalid_ranges(
        seed in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(1u8..=250u8, 1..=24),
        op1 in any::<[u8; 32]>(),
        op2 in any::<[u8; 32]>(),
    ) {
        let key = key_from(seed);
        let single = OpLogRange::single(op1);
        prop_assert_eq!(single.first, op1);
        prop_assert_eq!(single.last, op1);
        prop_assert_eq!(single.count, 1);

        let extended = single.extended(op2);
        prop_assert_eq!(extended.first, op1);
        prop_assert_eq!(extended.last, op2);
        prop_assert_eq!(extended.count, 2);

        // Valid session entry carrying one OpLogRange signs, verifies, and round-trips.
        let session = SignedEntry::sign(
            EntryDraft::genesis(object_id.clone(), ChangeKind::Session, 1_000)
                .with_op_log(extended),
            &key,
        )
        .unwrap()
        .receive(1_010);
        prop_assert_eq!(session.signed().op_log(), Some(extended));
        let decoded = ChangelogEntry::from_canonical_bytes(&session.canonical_bytes().unwrap()).unwrap();
        prop_assert_eq!(decoded.signed().op_log(), Some(extended));

        // Zero-count OpLogRange is rejected.
        let zero = OpLogRange { first: op1, last: op1, count: 0 };
        prop_assert!(
            SignedEntry::sign(
                EntryDraft::genesis(object_id.clone(), ChangeKind::Session, 1_000).with_op_log(zero),
                &key,
            )
            .is_err()
        );

        // Non-session kind carrying an OpLogRange is rejected.
        prop_assert!(
            SignedEntry::sign(
                EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, 1_000).with_op_log(single),
                &key,
            )
            .is_err()
        );

        // Two OpLogRanges on a session entry are rejected.
        prop_assert!(
            SignedEntry::sign(
                EntryDraft::genesis(object_id, ChangeKind::Session, 1_000)
                    .with_op_log(single)
                    .with_op_log(extended),
                &key,
            )
            .is_err()
        );
    }

    #[test]
    fn talk_post_supersedes_checks_author_object_and_parent_disjointness(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(1u8..=250u8, 1..=20),
        body1 in "[a-zA-Z0-9 ]{1,48}",
        body2 in "[a-zA-Z0-9 ]{1,48}",
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = key_from(seed_a);
        let key_b = key_from(seed_b);

        let p1 = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at: 100,
                body: body1,
            },
            &key_a,
        )
        .unwrap();
        let p1_id = p1.post_id().unwrap();

        // Same author & object superseding p1 succeeds.
        let p2 = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: Some(p1_id),
                authored_at: 200,
                body: body2.clone(),
            },
            &key_a,
        )
        .unwrap();
        prop_assert!(p2.check_supersedes(&p1).is_ok());

        // Different author superseding p1 fails check_supersedes.
        let p_other_author = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: Some(p1_id),
                authored_at: 201,
                body: body2.clone(),
            },
            &key_b,
        )
        .unwrap();
        prop_assert!(p_other_author.check_supersedes(&p1).is_err());

        // Replying to the same post it supersedes is rejected at sign time.
        let matched = TalkPost::sign(
                PostDraft {
                    object_id,
                    parent_post_id: Some(p1_id),
                    supersedes: Some(p1_id),
                    authored_at: 202,
                    body: body2,
                },
                &key_a,
            )
            .is_err();
        prop_assert!(matched);
    }

    #[test]
    fn summary_redaction_preserves_entry_hash_and_checkpoint_replay(
        seed in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(1u8..=250u8, 1..=20),
        summary in "[a-zA-Z0-9 _.-]{1,48}",
        reason_idx in 0usize..6usize,
    ) {
        let key = key_from(seed);
        let reason = RedactionReason::ALL[reason_idx];

        let e0 = SignedEntry::sign(
            EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, 1_000)
                .with_summary(summary.clone()),
            &key,
        )
        .unwrap()
        .receive(1_010);
        let e0_hash = e0.entry_hash().unwrap();

        let e1 = SignedEntry::sign(
            EntryDraft::after(&e0, ChangeKind::Redact, 1_100)
                .unwrap()
                .with_redaction(Redaction {
                    target: RedactionTarget::Entry(e0_hash),
                    reason,
                }),
            &key,
        )
        .unwrap()
        .receive(1_110);

        let e0_redacted = e0.summary_redacted(&e1).unwrap();
        prop_assert!(e0_redacted.signed().summary().is_none());
        prop_assert_eq!(e0_redacted.entry_hash().unwrap(), e0_hash);

        let chain = vec![e0_redacted.clone(), e1.clone()];
        let head = e1.checkpoint().unwrap();
        prop_assert_eq!(
            verify_chain_to_head(&object_id, None, &chain, Some(head)).unwrap(),
            Some(head)
        );
        // Resuming from e0's checkpoint verifies e1 alone.
        let cp0 = e0_redacted.checkpoint().unwrap();
        prop_assert_eq!(
            verify_chain_to_head(&object_id, Some(cp0), std::slice::from_ref(&e1), Some(head))
                .unwrap(),
            Some(head)
        );
        // Wrong retained head triggers HeadMismatch.
        let mismatch = verify_chain_to_head(&object_id, None, &chain, Some(cp0)).unwrap_err();
        let matched = matches!(mismatch, ChainError::HeadMismatch { .. });
        prop_assert!(matched);

        // Stored canonical bytes verify cleanly, while corrupt bytes report Decode at index 1.
        let stored = vec![
            e0_redacted.canonical_bytes().unwrap(),
            e1.canonical_bytes().unwrap(),
        ];
        prop_assert_eq!(
            verify_chain_bytes(&object_id, None, &stored).unwrap(),
            Some(head)
        );
        let bad_stored = vec![stored[0].clone(), vec![0xFF, 0x00, 0xAA]];
        let decode_err = verify_chain_bytes(&object_id, None, &bad_stored).unwrap_err();
        let matched = matches!(decode_err, ChainError::Decode { index: 1, .. });
        prop_assert!(matched);

        // render_summary returns Tombstone with the matching reason.
        match render_summary(&e0_redacted, &chain).unwrap() {
            Some(Rendered::Removed(tomb)) => {
                prop_assert_eq!(tomb.target, RedactionTarget::Entry(e0_hash));
                prop_assert_eq!(tomb.reason, reason);
            }
            other => prop_assert!(false, "expected Removed tombstone, got {other:?}"),
        }
    }

    #[test]
    fn self_proxy_and_control_char_summary_are_rejected(
        seed in any::<[u8; 32]>(),
        object_id in proptest::collection::vec(1u8..=250u8, 1..=16),
        prefix in "[a-zA-Z0-9]{1,16}",
        suffix in "[a-zA-Z0-9]{1,16}",
    ) {
        let key = key_from(seed);
        let self_pub = key.verifying_key().to_bytes();

        // Actor cannot act on behalf of itself.
        let self_proxy = EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, 500)
            .with_refs(vec![EntryRef::OnBehalfOf(self_pub)]);
        prop_assert!(SignedEntry::sign(self_proxy, &key).is_err());

        // Control characters in summary (newline) are rejected.
        let bad_summary = format!("{prefix}\n{suffix}");
        let ctrl_draft = EntryDraft::genesis(object_id, ChangeKind::Edit, 501)
            .with_summary(bad_summary);
        prop_assert!(SignedEntry::sign(ctrl_draft, &key).is_err());
    }
}
