//! Phase 16 Part 2 cross-module property-based integration tests for
//! `note_checkpoints`, `note_links`, `note_navigation`, and `note_projections`
//! (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use id_core::id_shape::{ContentId, HashProfile};
use id_store::documents::DocumentRef;
use id_store::note_blocks::{Block, BlockId, BlockKind, BlockTree};
use id_store::note_checkpoints::{
    GroupRoles, NoteAccess, NoteCheckpoints, NoteGrant, NotePrincipal, NoteRole,
};
use id_store::note_links::{
    LINK_KIND, LinkProjection, MAX_SURFACE_BYTES, NoteLinkError, NoteLinkOp, check_note_link_op,
    is_note_link_kind,
};
use id_store::note_navigation::{TalkPostRef, project_navigation_subgraph, project_note_subgraph};
use id_store::note_projections::{CalendarDate, DateError, outline_entries};
use p2panda_core::Hash;
use proptest::prelude::*;

fn ascii_str(min: usize, max: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0x21u8..=0x7eu8, min..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_note_checkpoints_heads_and_scoped_group_access(
        note_seed in any::<[u8; 32]>(),
        missing_seed in any::<[u8; 32]>(),
        group_seed in any::<[u8; 32]>(),
        owner in any::<[u8; 32]>(),
        member in any::<[u8; 32]>(),
        outsider in any::<[u8; 32]>(),
        grant_role in role_strategy(),
        body in proptest::collection::vec(any::<u8>(), 1..=128),
    ) {
        prop_assume!(note_seed != missing_seed);
        prop_assume!(owner != member && owner != outsider && member != outsider);

        let mut cp = NoteCheckpoints::new();
        let note_id = Hash::from_bytes(note_seed);
        let missing_id = Hash::from_bytes(missing_seed);
        let group_id = Hash::from_bytes(group_seed);
        let doc = DocumentRef::for_bytes("text/markdown", &body).unwrap();

        let access = NoteAccess::Scoped(vec![NoteGrant {
            principal: NotePrincipal::Group(group_id),
            role: grant_role,
        }]);
        let rec = cp.create_with_access(note_id, owner, doc, access).unwrap();
        prop_assert_eq!(rec.id, note_id);
        prop_assert_eq!(cp.heads(note_id).unwrap(), vec![note_id]);
        prop_assert!(cp.record(note_id).unwrap().is_some());
        prop_assert_eq!(cp.heads(missing_id).unwrap(), Vec::<Hash>::new());

        let groups = GroupRoles::new(move |g, m| {
            if g == group_id && m == member {
                Some(grant_role)
            } else {
                None
            }
        });
        prop_assert!(cp.may_read(note_id, owner, &groups));
        prop_assert!(cp.may_append(note_id, owner, &groups));
        prop_assert!(cp.may_read(note_id, member, &groups));
        let expect_append = matches!(grant_role, NoteRole::Write | NoteRole::Admin);
        prop_assert_eq!(cp.may_append(note_id, member, &groups), expect_append);
        prop_assert!(!cp.may_read(note_id, outsider, &groups));
        prop_assert!(!cp.may_append(note_id, outsider, &groups));
    }

    #[test]
    fn prop_note_links_surface_bounds_and_kind_validation(
        src_seed in any::<[u8; 32]>(),
        rev_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        surface in ascii_str(1, MAX_SURFACE_BYTES),
        wrong_kind in ascii_str(1, 32),
        extra in 1usize..=64usize,
    ) {
        prop_assume!(wrong_kind != LINK_KIND);
        prop_assert!(is_note_link_kind(LINK_KIND));
        prop_assert!(!is_note_link_kind(&wrong_kind));

        let op = NoteLinkOp::Assert {
            source: Hash::from_bytes(src_seed),
            revision: Hash::from_bytes(rev_seed),
            target: Hash::from_bytes(dst_seed),
            surface,
            pin: None,
        };
        prop_assert!(check_note_link_op(LINK_KIND, &op).is_ok());
        prop_assert!(matches!(
            check_note_link_op(&wrong_kind, &op),
            Err(NoteLinkError::KindMismatch { .. })
        ), "expected KindMismatch");

        let empty_op = NoteLinkOp::Assert {
            source: Hash::from_bytes(src_seed),
            revision: Hash::from_bytes(rev_seed),
            target: Hash::from_bytes(dst_seed),
            surface: String::new(),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &empty_op),
            Err(NoteLinkError::Field(_))
        ), "expected Field");

        let oversize_op = NoteLinkOp::Assert {
            source: Hash::from_bytes(src_seed),
            revision: Hash::from_bytes(rev_seed),
            target: Hash::from_bytes(dst_seed),
            surface: "x".repeat(MAX_SURFACE_BYTES + extra),
            pin: None,
        };
        prop_assert!(matches!(
            check_note_link_op(LINK_KIND, &oversize_op),
            Err(NoteLinkError::Field(_))
        ), "expected Field");
    }

    #[test]
    fn prop_note_navigation_empty_subgraphs_and_talk_post_ref(
        ts in any::<u64>(),
        allow_read in any::<bool>(),
        event_seed in any::<[u8; 32]>(),
        note_seed in any::<[u8; 32]>(),
        author in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
    ) {
        let links = LinkProjection::default();
        let receipt_at = |_h: &Hash| Some(ts);
        let can_read = |_h: &Hash| allow_read;

        let note_graph = project_note_subgraph(&[], &links, &receipt_at, &can_read).unwrap();
        let nav_graph = project_navigation_subgraph(&[], &links, &[], &receipt_at, &can_read).unwrap();
        prop_assert_eq!(note_graph.node_count(), 0);
        prop_assert_eq!(note_graph.edge_count(), 0);
        prop_assert_eq!(nav_graph.node_count(), 0);
        prop_assert_eq!(nav_graph.edge_count(), 0);

        let post_id = ContentId::of_bytes(HashProfile::RawBlake3_256, &payload).unwrap();
        let post = TalkPostRef {
            event: Hash::from_bytes(event_seed),
            note: Hash::from_bytes(note_seed),
            post_id,
            parent: None,
            author,
        };
        prop_assert_eq!(post.author, author);
        prop_assert!(post.parent.is_none());
    }

    #[test]
    fn prop_calendar_date_validation_and_outline_cardinality(
        year in 1900u16..=2200u16,
        month in 1u8..=12u8,
        day in 1u8..=31u8,
        invalid_month in prop_oneof![Just(0u8), 13u8..=255u8],
        block_count in 1usize..=8usize,
    ) {
        let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
        let max_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if is_leap => 29,
            2 => 28,
            _ => unreachable!(),
        };
        let date = CalendarDate { year, month, day };
        if day <= max_day {
            prop_assert!(date.check().is_ok());
        } else {
            prop_assert_eq!(date.check(), Err(DateError::Day(day, year, month)));
        }

        let bad_month = CalendarDate {
            year,
            month: invalid_month,
            day: 1,
        };
        prop_assert_eq!(bad_month.check(), Err(DateError::Month(invalid_month)));

        let blocks: Vec<Block> = (0..block_count)
            .map(|i| Block {
                id: BlockId(format!("{}", i + 1)),
                kind: BlockKind::Paragraph,
                text: format!("block-{i}"),
                children: Vec::new(),
            })
            .collect();
        let tree = BlockTree { blocks };
        prop_assert_eq!(outline_entries(&tree).len(), tree.all_ids().len());
    }
}
