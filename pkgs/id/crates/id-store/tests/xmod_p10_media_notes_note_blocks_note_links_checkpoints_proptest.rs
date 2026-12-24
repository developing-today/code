//! Cross-module property-based tests for `media`, `notes`, `note_blocks`,
//! `note_links`, and `note_checkpoints` (Phase 10 Completion, Refs #4405).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::documents::DocumentRef;
use id_store::media::{
    GC_GRACE_MS, MAX_MEDIA_BYTES, MediaError, MediaRef, MediaSort, MediaStream, StreamEnd,
    StreamError, gc_eligible,
};
use id_store::note_blocks::{
    AnchorResolution, Block, BlockAnchor, BlockError, BlockId, BlockKind, BlockMove, BlockTree,
    MAX_BLOCK_ID_BYTES, TombstoneSet, resolve_anchor,
};
use id_store::note_checkpoints::NoteCheckpoints;
use id_store::note_links::{AppliedLink, LinkProjectionError, NoteLinkOp, project_links};
use id_store::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_role() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn arb_principal() -> impl Strategy<Value = NotePrincipal> {
    prop_oneof![
        any::<u8>().prop_map(|b| NotePrincipal::User([b; 32])),
        any::<u8>().prop_map(|b| NotePrincipal::Group(Hash::from_bytes([b; 32]))),
    ]
}

fn arb_access() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec((arb_principal(), arb_role()), 0..6).prop_map(|pairs| {
            NoteAccess::Scoped(
                pairs
                    .into_iter()
                    .map(|(principal, role)| NoteGrant { principal, role })
                    .collect(),
            )
        }),
    ]
}

fn arb_valid_block_id() -> impl Strategy<Value = BlockId> {
    "[a-z0-9_-]{1,32}".prop_map(BlockId)
}

proptest! {
    #[test]
    fn media_ref_and_stream_agree_on_digest_and_reject_tamper(
        payload in prop::collection::vec(any::<u8>(), 1..512),
        created_at in any::<u64>(),
        flip_idx in any::<usize>(),
    ) {
        let direct = MediaRef::for_bytes(
            MediaSort::Image,
            "image/png",
            &payload,
            Some(16),
            Some(16),
            None,
            created_at,
        )
        .unwrap();
        prop_assert!(direct.verify_content(&payload).is_ok());

        let mut tampered = payload.clone();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;
        prop_assert_eq!(direct.verify_content(&tampered), Err(MediaError::Hash));

        let mut stream = MediaStream::new(
            MediaSort::Image,
            "image/png",
            Some(16),
            Some(16),
            None,
            created_at,
            0,
        )
        .with_ceiling(MAX_MEDIA_BYTES);
        prop_assert_eq!(stream.push_frame(&payload), Err(StreamError::Backpressure));
        stream.grant_credit(1);
        stream.push_frame(&payload).unwrap();
        let assembled = stream.finish_artifact().unwrap();
        prop_assert_eq!(assembled.content, direct.content);
        prop_assert_eq!(assembled.size, direct.size);
        prop_assert!(matches!(stream.end(), Some(StreamEnd::Artifact(_))));
        prop_assert!(stream.is_terminated());
    }

    #[test]
    fn media_gc_eligible_respects_saturating_grace_period(
        zero_since in any::<u64>(),
        delta in 0u64..(GC_GRACE_MS.saturating_mul(2)),
    ) {
        let now = zero_since.saturating_add(delta);
        let expected = now >= zero_since.saturating_add(GC_GRACE_MS);
        prop_assert_eq!(gc_eligible(zero_since, now), expected);
    }

    #[test]
    fn block_id_length_bounds_and_tree_postcard_roundtrip(
        id_a in arb_valid_block_id(),
        id_b in arb_valid_block_id(),
        text_a in "[a-zA-Z0-9 ]{0,128}",
        text_b in "[a-zA-Z0-9 ]{0,128}",
        overlong_extra in 1usize..32,
    ) {
        prop_assume!(id_a != id_b);
        let overlong = BlockId("a".repeat(MAX_BLOCK_ID_BYTES + overlong_extra));
        prop_assert!(matches!(overlong.check(), Err(BlockError::BlockId(_))));
        prop_assert!(matches!(BlockId(String::new()).check(), Err(BlockError::BlockId(_))));

        let tree_v1 = BlockTree {
            blocks: vec![
                Block {
                    id: id_a.clone(),
                    kind: BlockKind::Paragraph,
                    text: text_a.clone(),
                    children: vec![Block {
                        id: id_b.clone(),
                        kind: BlockKind::ListItem,
                        text: text_b,
                        children: Vec::new(),
                    }],
                },
            ],
        };
        let encoded = tree_v1.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&encoded).unwrap();
        prop_assert_eq!(&decoded, &tree_v1);

        let tree_v2 = BlockTree {
            blocks: vec![Block {
                id: id_a.clone(),
                kind: BlockKind::Paragraph,
                text: text_a,
                children: Vec::new(),
            }],
        };
        let tombstones = TombstoneSet::derive(&[tree_v1.clone()], &tree_v2);
        prop_assert!(tombstones.contains(&id_b));
        prop_assert!(!tombstones.contains(&id_a));
        prop_assert!(tombstones.check_tree(&tree_v2).is_ok());
        prop_assert!(matches!(
            tombstones.check_tree(&tree_v1),
            Err(BlockError::TombstonedId(_))
        ));

        let anchor = BlockAnchor {
            note: Hash::from_bytes([1; 32]),
            revision: Some(Hash::from_bytes([2; 32])),
            block: id_b.clone(),
        };
        prop_assert_eq!(
            resolve_anchor(&anchor, Some(&tree_v1), Some(&tree_v2)),
            AnchorResolution::Block {
                block: id_b.clone(),
                pinned: true,
            }
        );
        let unpinned = BlockAnchor {
            note: Hash::from_bytes([1; 32]),
            revision: None,
            block: id_b.clone(),
        };
        prop_assert_eq!(
            resolve_anchor(&unpinned, Some(&tree_v1), Some(&tree_v2)),
            AnchorResolution::DegradedToNote { unresolved: true }
        );

        let mv = BlockMove {
            from_note: Hash::from_bytes([1; 32]),
            from_block: id_a.clone(),
            to_note: Hash::from_bytes([2; 32]),
            to_block: id_b,
            revision: Hash::from_bytes([3; 32]),
        };
        prop_assert!(mv.check().is_ok());
        let bad_mv = BlockMove {
            from_note: Hash::from_bytes([1; 32]),
            from_block: id_a.clone(),
            to_note: Hash::from_bytes([2; 32]),
            to_block: id_a,
            revision: Hash::from_bytes([3; 32]),
        };
        prop_assert!(bad_mv.check().is_err());
    }

    #[test]
    fn note_access_restrictive_merge_is_commutative_and_associative(
        a in arb_access(),
        b in arb_access(),
        c in arb_access(),
    ) {
        prop_assert_eq!(a.restrictive_merge(&b), b.restrictive_merge(&a));
        prop_assert_eq!(
            a.restrictive_merge(&b).restrictive_merge(&c),
            a.restrictive_merge(&b.restrictive_merge(&c))
        );
    }

    #[test]
    fn note_checkpoints_and_links_track_heads_and_reject_duplicate_link_ids(
        note_seed in 1u8..200,
        target_seed in 1u8..200,
        author_seed in any::<u8>(),
        surface in "[a-zA-Z0-9 _-]{1,64}",
    ) {
        prop_assume!(note_seed != target_seed);
        let note_id = Hash::from_bytes([note_seed; 32]);
        let rev_id = Hash::from_bytes([note_seed.wrapping_add(1); 32]);
        let target_id = Hash::from_bytes([target_seed; 32]);
        prop_assume!(rev_id != note_id && rev_id != target_id);
        let author = [author_seed; 32];

        let mut cp = NoteCheckpoints::new();
        let doc1 = DocumentRef::for_bytes("text/markdown", b"v1").unwrap();
        let doc2 = DocumentRef::for_bytes("text/markdown", b"v2").unwrap();
        cp.create(note_id, author, doc1.clone()).unwrap();
        cp.create(target_id, author, doc1).unwrap();
        let updated = cp.checkpoint_on_heads(note_id, rev_id, author, doc2).unwrap();
        prop_assert_eq!(updated.id, note_id);
        prop_assert_eq!(updated.heads, vec![rev_id]);

        let notes = cp.notes().unwrap();
        let link_id = Hash::from_bytes([250; 32]);
        let link = AppliedLink {
            id: link_id,
            author,
            op: NoteLinkOp::Assert {
                source: note_id,
                revision: rev_id,
                target: target_id,
                surface: surface.clone(),
                pin: None,
            },
        };
        let proj = project_links(&notes, std::slice::from_ref(&link)).unwrap();
        prop_assert_eq!(proj.links_from(note_id).len(), 1);
        prop_assert_eq!(proj.backlinks_to(target_id).len(), 1);
        prop_assert_eq!(&proj.edges()[0].surface, &surface);

        let dup = project_links(&notes, &[link.clone(), link]);
        prop_assert_eq!(dup, Err(LinkProjectionError::DuplicateEvent(link_id)));
    }
}
