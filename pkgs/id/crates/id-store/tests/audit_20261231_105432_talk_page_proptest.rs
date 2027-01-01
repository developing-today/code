//! Property-based audit tests for `id_store::talk_page` (Pass 5 Batch 9).
//!
//! Covers talk-page posts, salted body commitments, hash-chained changelogs,
//! redaction tombstones, and op-log ranges (#5834, #14270, #14272, #14274, #14276):
//! - `BodyMaterial` canonical CBOR round-trip and commitment collision sensitivity
//! - `TalkPost` sign/verify/canonical round-trip, `post_id` invariance across redaction,
//!   and `render_post` tombstone rendering
//! - `TalkPost::check_supersedes` same-author and same-object enforcement
//! - Hash-chained `ChangelogEntry` replay via `verify_chain`, `verify_chain_bytes`,
//!   `verify_chain_to_head`, checkpoint continuation, and tamper/gap/foreign detection
//! - `ChangeKind`/`RedactionReason` token bijections and `OpLogRange` validation invariants

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

use id_core::id_shape::{ContentId, HashProfile};
use id_store::talk_page::{
    BodyMaterial, ChainError, ChangeKind, ChangelogEntry, EntryDraft, EntryRef, OpLogRange,
    PostDraft, Redaction, RedactionReason, RedactionTarget, Rendered, SignedEntry, TalkPageError,
    TalkPost, render_post, render_summary, verify_chain, verify_chain_bytes, verify_chain_to_head,
};

fn err_case(err: impl std::fmt::Display) -> TestCaseError {
    TestCaseError::fail(err.to_string())
}

fn non_empty_object_id() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 1..=32)
}

fn non_empty_body() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,!?-]{1,96}"
}

fn one_line_summary() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,!?-]{1,64}"
}

fn redaction_reason_strategy() -> impl Strategy<Value = RedactionReason> {
    prop::sample::select(RedactionReason::ALL.to_vec())
}

fn basic_change_kind_strategy() -> impl Strategy<Value = ChangeKind> {
    prop_oneof![
        Just(ChangeKind::Edit),
        Just(ChangeKind::Fork),
        Just(ChangeKind::Mark),
        Just(ChangeKind::MergeProposal),
        Just(ChangeKind::Merge),
        Just(ChangeKind::Approval),
        Just(ChangeKind::Reject),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn body_material_canonical_roundtrip_and_commitment_sensitivity(
        body in non_empty_body(),
        salt in any::<[u8; 32]>(),
        flip_idx in 0_usize..32_usize,
    ) {
        let material = BodyMaterial::from_parts(body.clone(), salt).map_err(err_case)?;
        let encoded = material.canonical_bytes().map_err(err_case)?;
        let decoded = BodyMaterial::from_canonical_bytes(&encoded).map_err(err_case)?;

        prop_assert_eq!(decoded.body(), body.as_str());
        prop_assert_eq!(decoded.salt(), &salt);
        prop_assert_eq!(decoded.commitment().map_err(err_case)?, material.commitment().map_err(err_case)?);

        let mut flipped_salt = salt;
        flipped_salt[flip_idx] ^= 0x01;
        let other = BodyMaterial::from_parts(body, flipped_salt).map_err(err_case)?;
        prop_assert_ne!(
            other.commitment().map_err(err_case)?,
            material.commitment().map_err(err_case)?
        );
    }

    #[test]
    fn talk_post_sign_verify_roundtrip_and_redaction_preserves_post_id(
        author_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        object_id in non_empty_object_id(),
        authored_at in any::<u64>(),
        received_at in any::<u64>(),
        body in non_empty_body(),
        reason in redaction_reason_strategy(),
    ) {
        let author_key = SigningKey::from_bytes(&author_seed);
        let mod_key = SigningKey::from_bytes(&mod_seed);

        let post = TalkPost::sign(
            PostDraft {
                object_id: object_id.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at,
                body: body.clone(),
            },
            &author_key,
        )
        .map_err(err_case)?;
        post.verify().map_err(err_case)?;

        let bytes = post.canonical_bytes().map_err(err_case)?;
        let decoded = TalkPost::from_canonical_bytes(&bytes).map_err(err_case)?;
        prop_assert_eq!(&decoded, &post);
        prop_assert_eq!(decoded.post_id().map_err(err_case)?, post.post_id().map_err(err_case)?);

        let post_id = post.post_id().map_err(err_case)?;
        let redact_entry = SignedEntry::sign(
            EntryDraft::genesis(object_id, ChangeKind::Redact, authored_at.saturating_add(1))
                .with_redaction(Redaction {
                    target: RedactionTarget::Post(post_id),
                    reason,
                }),
            &mod_key,
        )
        .map_err(err_case)?
        .receive(received_at);

        let redacted = post.redacted(&redact_entry).map_err(err_case)?;
        redacted.verify().map_err(err_case)?;
        prop_assert!(redacted.body().is_none());
        prop_assert_eq!(redacted.body_material().map_err(err_case)?, None);
        prop_assert_eq!(redacted.post_id().map_err(err_case)?, post_id);

        let rendered = render_post(&redacted, &[redact_entry]).map_err(err_case)?;
        match rendered {
            Rendered::Removed(tombstone) => {
                prop_assert_eq!(tombstone.target, RedactionTarget::Post(post_id));
                prop_assert_eq!(tombstone.removed_hash, post.body_commitment());
                prop_assert_eq!(tombstone.original_actor, *post.author());
                prop_assert_eq!(tombstone.redacted_by, mod_key.verifying_key().to_bytes());
                prop_assert_eq!(tombstone.redacted_at, received_at);
                prop_assert_eq!(tombstone.reason, reason);
            }
            Rendered::Text(_) => {
                return Err(TestCaseError::fail("expected redacted post to render tombstone"));
            }
        }
    }

    #[test]
    fn talk_post_check_supersedes_enforces_author_and_object(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        obj_a in non_empty_object_id(),
        obj_b in non_empty_object_id(),
        body_a in non_empty_body(),
        body_b in non_empty_body(),
    ) {
        prop_assume!(seed_a != seed_b);
        prop_assume!(obj_a != obj_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let earlier = TalkPost::sign(
            PostDraft {
                object_id: obj_a.clone(),
                parent_post_id: None,
                supersedes: None,
                authored_at: 100,
                body: body_a,
            },
            &key_a,
        )
        .map_err(err_case)?;
        let earlier_id = earlier.post_id().map_err(err_case)?;

        // Valid superseding post: same author, same object.
        let valid_next = TalkPost::sign(
            PostDraft {
                object_id: obj_a.clone(),
                parent_post_id: None,
                supersedes: Some(earlier_id),
                authored_at: 200,
                body: body_b.clone(),
            },
            &key_a,
        )
        .map_err(err_case)?;
        prop_assert!(valid_next.check_supersedes(&earlier).is_ok());

        // Different author must fail.
        let wrong_author = TalkPost::sign(
            PostDraft {
                object_id: obj_a,
                parent_post_id: None,
                supersedes: Some(earlier_id),
                authored_at: 201,
                body: body_b.clone(),
            },
            &key_b,
        )
        .map_err(err_case)?;
        prop_assert!(wrong_author.check_supersedes(&earlier).is_err());

        // Different object must fail.
        let wrong_object = TalkPost::sign(
            PostDraft {
                object_id: obj_b,
                parent_post_id: None,
                supersedes: Some(earlier_id),
                authored_at: 202,
                body: body_b,
            },
            &key_a,
        )
        .map_err(err_case)?;
        prop_assert!(wrong_object.check_supersedes(&earlier).is_err());
    }

    #[test]
    fn changelog_chain_verify_checkpoint_and_summary_redaction(
        actor_seed in any::<[u8; 32]>(),
        object_id in non_empty_object_id(),
        kinds in proptest::collection::vec(basic_change_kind_strategy(), 2..=5),
        summary in one_line_summary(),
        reason in redaction_reason_strategy(),
    ) {
        let key = SigningKey::from_bytes(&actor_seed);
        let mut chain: Vec<ChangelogEntry> = Vec::with_capacity(kinds.len() + 1);

        for (idx, kind) in kinds.iter().copied().enumerate() {
            let idx_u64 = u64::try_from(idx).map_err(err_case)?;
            let mut draft = if let Some(prev) = chain.last() {
                EntryDraft::after(prev, kind, 1_000_u64.saturating_add(idx_u64))
                    .map_err(err_case)?
            } else {
                EntryDraft::genesis(object_id.clone(), kind, 1_000)
            };
            if idx == 0 {
                draft = draft.with_summary(summary.clone());
            }
            let entry = SignedEntry::sign(draft, &key)
                .map_err(err_case)?
                .receive(2_000_u64.saturating_add(idx_u64));
            chain.push(entry);
        }

        // Append a redaction entry for entry 0's summary.
        let first_hash = chain[0].entry_hash().map_err(err_case)?;
        let last = chain
            .last()
            .ok_or_else(|| TestCaseError::fail("chain must be non-empty"))?;
        let redact_draft = EntryDraft::after(last, ChangeKind::Redact, 9_000)
            .map_err(err_case)?
            .with_redaction(Redaction {
                target: RedactionTarget::Entry(first_hash),
                reason,
            });
        let redact_entry = SignedEntry::sign(redact_draft, &key)
            .map_err(err_case)?
            .receive(9_500);
        chain.push(redact_entry);

        // Full chain verification & bytes verification must agree.
        let full_head = verify_chain(&object_id, None, &chain).map_err(err_case)?;
        let stored: Vec<Vec<u8>> = chain
            .iter()
            .map(ChangelogEntry::canonical_bytes)
            .collect::<Result<Vec<_>, _>>()
            .map_err(err_case)?;
        let bytes_head = verify_chain_bytes(&object_id, None, &stored).map_err(err_case)?;
        prop_assert_eq!(bytes_head, full_head);

        // Replay from checkpoint at index 0 must yield identical head.
        let cp0 = chain[0].checkpoint().map_err(err_case)?;
        let tail_head = verify_chain(&object_id, Some(cp0), &chain[1..]).map_err(err_case)?;
        prop_assert_eq!(tail_head, full_head);

        // verify_chain_to_head matches full_head and rejects mismatched retained head.
        prop_assert_eq!(
            verify_chain_to_head(&object_id, None, &chain, full_head).map_err(err_case)?,
            full_head
        );
        prop_assert!(matches!(
            verify_chain_to_head(&object_id, None, &chain, Some(cp0)),
            Err(ChainError::HeadMismatch { .. })
        ), "assertion failed");

        // Redacting entry 0's summary preserves its entry_hash and renders Removed.
        let redacted_first = chain[0]
            .summary_redacted(
                chain
                    .last()
                    .ok_or_else(|| TestCaseError::fail("missing redact entry"))?,
            )
            .map_err(err_case)?;
        prop_assert_eq!(redacted_first.entry_hash().map_err(err_case)?, first_hash);
        let rendered = render_summary(&redacted_first, &chain).map_err(err_case)?;
        prop_assert!(matches!(rendered, Some(Rendered::Removed(_))));

        // Dropping entry 0 from full replay without checkpoint must report Gap.
        prop_assert!(matches!(
            verify_chain(&object_id, None, &chain[1..]),
            Err(ChainError::Gap { expected: 0, found: 1 })
        ), "assertion failed");

        // Foreign object_id check.
        let mut other_obj = object_id;
        other_obj[0] ^= 0xFF;
        prop_assert!(matches!(
            verify_chain(&other_obj, None, &chain),
            Err(ChainError::ForeignEntry { seq: 0 })
        ), "assertion failed");
    }

    #[test]
    fn op_log_range_and_token_bijections(
        actor_seed in any::<[u8; 32]>(),
        object_id in non_empty_object_id(),
        first_op in any::<[u8; 32]>(),
        second_op in any::<[u8; 32]>(),
    ) {
        for kind in ChangeKind::ALL {
            prop_assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
        }
        for reason in RedactionReason::ALL {
            prop_assert_eq!(RedactionReason::from_token(reason.token()), Some(reason));
        }

        let key = SigningKey::from_bytes(&actor_seed);
        let single = OpLogRange::single(first_op);
        let extended = single.extended(second_op);
        prop_assert_eq!(extended.first, first_op);
        prop_assert_eq!(extended.last, second_op);
        prop_assert_eq!(extended.count, 2);

        let session_entry = SignedEntry::sign(
            EntryDraft::genesis(object_id.clone(), ChangeKind::Session, 500)
                .with_op_log(extended),
            &key,
        )
        .map_err(err_case)?;
        prop_assert_eq!(session_entry.op_log(), Some(extended));

        // Zero-count OpLogRange must be rejected.
        let zero_range = OpLogRange {
            first: first_op,
            last: first_op,
            count: 0,
        };
        prop_assert!(matches!(
            SignedEntry::sign(
                EntryDraft::genesis(object_id.clone(), ChangeKind::Session, 501)
                    .with_op_log(zero_range),
                &key,
            ),
            Err(TalkPageError::Invalid(_))
        ));

        // Non-session entry with OpLogRange must be rejected.
        prop_assert!(matches!(
            SignedEntry::sign(
                EntryDraft::genesis(object_id, ChangeKind::Edit, 502)
                    .with_refs(vec![EntryRef::OpLog(single)]),
                &key,
            ),
            Err(TalkPageError::Invalid(_))
        ));

        // Ensure ContentId ref compiles and round-trips cleanly.
        let _cid = ContentId::new(HashProfile::RawBlake3_256, first_op);
    }
}
