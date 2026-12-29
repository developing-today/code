#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Phase 7 cross-module property-based tests for `notes`, `note_blocks`,
//! `note_checkpoints`, and `note_links` (`Refs #4405`).

use id_store::note_blocks::{
    Block, BlockId, BlockKind, BlockTree, MAX_BLOCK_ID_BYTES, TombstoneSet,
};
use id_store::note_checkpoints::{GroupRoles, NoteCheckpoints};
use id_store::note_links::{
    LINK_KIND, MAX_SURFACE_BYTES, NoteLinkOp, check_note_link_op, is_note_link_kind,
};
use id_store::notes::{
    CREATE_KIND, NoteAccess, REVISE_KIND, SET_ACCESS_KIND, is_note_kind, mint_policy_event_id,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn safe_block_id(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        min..=max,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn block_tree_postcard_roundtrip_and_tombstone_enforcement(
        id1 in safe_block_id(1, 24),
        id2 in safe_block_id(1, 24),
        text1 in "[a-zA-Z0-9 .,_-]{0,120}",
        text2 in "[a-zA-Z0-9 .,_-]{0,120}",
        checked in any::<bool>(),
    ) {
        prop_assume!(id1 != id2);
        let b1 = Block {
            id: BlockId(id1.clone()),
            kind: BlockKind::Paragraph,
            text: text1,
            children: vec![Block {
                id: BlockId(id2.clone()),
                kind: BlockKind::ToDo { checked },
                text: text2,
                children: vec![],
            }],
        };
        let tree = BlockTree { blocks: vec![b1] };
        prop_assert!(tree.check().is_ok(), "assertion failed");
        prop_assert_eq!(tree.all_ids(), vec![BlockId(id1.clone()), BlockId(id2.clone())]);
        prop_assert!(tree.find_block(&BlockId(id2.clone())).is_some(), "assertion failed");

        let bytes = tree.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&bytes).unwrap();
        prop_assert_eq!(decoded, tree.clone());

        // Retiring a block ID must reject any tree that still contains it.
        let mut tombstones = TombstoneSet::default();
        tombstones.retire(BlockId(id2.clone()));
        prop_assert!(tombstones.contains(&BlockId(id2)), "assertion failed");
        prop_assert!(tombstones.check_tree(&tree).is_err(), "assertion failed");

        // Deriving tombstones from previous -> reduced tree records removed IDs.
        let reduced = BlockTree {
            blocks: vec![Block {
                id: BlockId(id1),
                kind: BlockKind::Paragraph,
                text: "trimmed".to_owned(),
                children: vec![],
            }],
        };
        let derived = TombstoneSet::derive(&[tree.clone()], &reduced);
        prop_assert!(derived.check_tree(&reduced).is_ok(), "assertion failed");
        prop_assert!(derived.check_tree(&tree).is_err(), "assertion failed");
    }

    #[test]
    fn block_id_rejects_empty_and_oversize_ids(extra in 1usize..=32) {
        prop_assert!(BlockId(String::new()).check().is_err(), "assertion failed");
        prop_assert!(BlockId("b".repeat(MAX_BLOCK_ID_BYTES + extra)).check().is_err(), "assertion failed");
    }

    #[test]
    fn note_link_op_validation_and_bounds(
        src_bytes in any::<[u8; 32]>(),
        rev_bytes in any::<[u8; 32]>(),
        tgt_bytes in any::<[u8; 32]>(),
        surface in "[a-zA-Z0-9 _-]{1,64}",
        extra in 1usize..=32,
    ) {
        prop_assert!(is_note_link_kind(LINK_KIND), "assertion failed");
        prop_assert!(is_note_kind(CREATE_KIND), "assertion failed");
        prop_assert!(is_note_kind(REVISE_KIND), "assertion failed");
        prop_assert!(is_note_kind(SET_ACCESS_KIND), "assertion failed");

        let op = NoteLinkOp::Assert {
            source: Hash::from_bytes(src_bytes),
            revision: Hash::from_bytes(rev_bytes),
            target: Hash::from_bytes(tgt_bytes),
            surface,
            pin: None,
        };
        prop_assert!(check_note_link_op(LINK_KIND, &op).is_ok(), "assertion failed");
        prop_assert!(check_note_link_op("wrong.kind", &op).is_err(), "assertion failed");

        let oversize_op = NoteLinkOp::Assert {
            source: Hash::from_bytes(src_bytes),
            revision: Hash::from_bytes(rev_bytes),
            target: Hash::from_bytes(tgt_bytes),
            surface: "s".repeat(MAX_SURFACE_BYTES + extra),
            pin: None,
        };
        prop_assert!(check_note_link_op(LINK_KIND, &oversize_op).is_err(), "assertion failed");
    }

    #[test]
    fn mint_policy_event_id_is_deterministic_and_empty_checkpoints_safe(
        note_bytes in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
        group_bytes in any::<[u8; 32]>(),
    ) {
        let note = Hash::from_bytes(note_bytes);
        let id_a = mint_policy_event_id(note, author, &[], &NoteAccess::Public);
        let id_b = mint_policy_event_id(note, author, &[], &NoteAccess::Public);
        prop_assert_eq!(id_a, id_b);

        let cp = NoteCheckpoints::new();
        prop_assert!(cp.events().is_empty(), "assertion failed");
        prop_assert!(cp.record(note).unwrap().is_none(), "assertion failed");
        prop_assert!(cp.heads(note).unwrap().is_empty(), "assertion failed");
        let groups = GroupRoles::none();
        prop_assert_eq!(groups.role(Hash::from_bytes(group_bytes), author), None);
        prop_assert!(!cp.may_read(note, author, &groups), "assertion failed");
    }
}
