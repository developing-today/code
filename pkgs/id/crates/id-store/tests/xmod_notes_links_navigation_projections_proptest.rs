//! Cross-module property-based integration tests for `notes`, `note_blocks`,
//! `note_links`, `note_navigation`, and `note_projections`.
//!
//! Validates:
//! - [`BlockTree`] postcard round-trips, [`outline_entries`] cardinality parity
//!   with [`BlockTree::all_ids`], [`TombstoneSet::derive`] retirement, and
//!   [`resolve_anchor`] pinned vs unpinned degradation semantics.
//! - [`NoteAccess::restrictive_merge`] lattice properties (never widens access,
//!   `Public` survives iff both sides are `Public`, commutative on admin grants).
//! - [`CalendarDate::check`] leap-year validation and [`PropertyFilter::matches`]
//!   type-safe matching across [`PropertyValue`] variants.

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_store::note_blocks::{
    AnchorResolution, Block, BlockAnchor, BlockId, BlockKind, BlockTree, TombstoneSet,
    resolve_anchor,
};
use id_store::note_projections::{
    CalendarDate, PropertyFilter, PropertyValue, outline_entries,
};
use id_store::notes::{NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use p2panda_core::Hash;
use proptest::prelude::*;

fn hash_from_u8(seed: u8) -> Hash {
    Hash::from_bytes([seed; 32])
}

fn role_strategy() -> impl Strategy<Value = NoteRole> {
    prop_oneof![
        Just(NoteRole::Read),
        Just(NoteRole::Write),
        Just(NoteRole::Admin),
    ]
}

fn access_strategy() -> impl Strategy<Value = NoteAccess> {
    prop_oneof![
        Just(NoteAccess::Public),
        prop::collection::vec((1u8..=4u8, role_strategy()), 0..=4).prop_map(|items| {
            NoteAccess::Scoped(
                items
                    .into_iter()
                    .map(|(u, role)| NoteGrant {
                        principal: NotePrincipal::User([u; 32]),
                        role,
                    })
                    .collect(),
            )
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `BlockTree` must round-trip losslessly through postcard bytes, produce one
    /// outline entry per block ID, derive tombstones for removed blocks, and
    /// resolve/degrade anchors according to pinned vs unpinned rules.
    #[test]
    fn prop_block_tree_roundtrip_outline_and_anchor_resolution(
        block_count in 1usize..=8usize,
        child_count in 0usize..=3usize,
        pinned in any::<bool>(),
        target_present in any::<bool>(),
    ) {
        let mut blocks = Vec::with_capacity(block_count);
        for i in 0..block_count {
            let mut children = Vec::with_capacity(child_count);
            for j in 0..child_count {
                children.push(Block {
                    id: BlockId(format!("b-{i}-c-{j}")),
                    kind: BlockKind::ListItem,
                    text: format!("child {i}.{j}"),
                    children: Vec::new(),
                });
            }
            let kind = match i % 4 {
                0 => BlockKind::Paragraph,
                1 => BlockKind::Heading {
                    level: u8::try_from((i % 6) + 1).unwrap(),
                },
                2 => BlockKind::ToDo { checked: i % 2 == 0 },
                _ => BlockKind::Quote,
            };
            blocks.push(Block {
                id: BlockId(format!("b-{i}")),
                kind,
                text: format!("block {i}"),
                children,
            });
        }

        let tree = BlockTree { blocks };
        prop_assert!(tree.check().is_ok(), "assertion failed");
        let encoded = tree.to_bytes().unwrap();
        let decoded = BlockTree::from_bytes(&encoded).unwrap();
        prop_assert_eq!(&decoded, &tree);

        let all_ids = tree.all_ids();
        let outline = outline_entries(&tree);
        prop_assert_eq!(outline.len(), all_ids.len());

        let empty_tree = BlockTree::default();
        let tombstones = TombstoneSet::derive(&[tree.clone()], &empty_tree);
        for id in &all_ids {
            prop_assert!(tombstones.contains(id), "assertion failed");
        }

        let target_id = if target_present {
            BlockId("b-0".to_owned())
        } else {
            BlockId("missing-block".to_owned())
        };
        let anchor = BlockAnchor {
            note: hash_from_u8(1),
            revision: if pinned { Some(hash_from_u8(2)) } else { None },
            block: target_id.clone(),
        };
        prop_assert!(anchor.check().is_ok(), "assertion failed");

        let res = if pinned {
            resolve_anchor(&anchor, Some(&tree), Some(&empty_tree))
        } else {
            resolve_anchor(&anchor, None, Some(&tree))
        };
        if target_present {
            prop_assert_eq!(
                res,
                AnchorResolution::Block {
                    block: target_id,
                    pinned,
                }
            );
        } else {
            prop_assert_eq!(res, AnchorResolution::DegradedToNote { unresolved: true });
        }
    }

    /// `NoteAccess::restrictive_merge` must never widen access: `Public` survives
    /// iff both inputs are `Public`, and direct admin grants are commutative and
    /// never exceed the intersection of both inputs.
    #[test]
    fn prop_note_access_restrictive_merge_lattice(
        left in access_strategy(),
        right in access_strategy(),
    ) {
        let merged_lr = left.restrictive_merge(&right);
        let merged_rl = right.restrictive_merge(&left);

        let both_public = matches!(left, NoteAccess::Public) && matches!(right, NoteAccess::Public);
        prop_assert_eq!(matches!(merged_lr, NoteAccess::Public), both_public);
        prop_assert_eq!(matches!(merged_rl, NoteAccess::Public), both_public);

        for u in 1u8..=5u8 {
            let author = [u; 32];
            let admin_lr = merged_lr.grants_admin_directly(author);
            let admin_rl = merged_rl.grants_admin_directly(author);
            prop_assert_eq!(admin_lr, admin_rl);
            if admin_lr {
                // Union fold (notes.rs `restrictive_merge`): merged admin
                // means at least one side grants admin directly, and no
                // side caps this principal below Admin (a lesser grant for
                // the same principal would role-min the merge down).
                let either_admin =
                    left.grants_admin_directly(author) || right.grants_admin_directly(author);
                prop_assert!(either_admin, "assertion failed");
                let capped_below_admin = |access: &NoteAccess| match access {
                    NoteAccess::Scoped(grants) => grants.iter().any(|grant| {
                        grant.principal == NotePrincipal::User(author)
                            && grant.role != NoteRole::Admin
                    }),
                    NoteAccess::Public => false,
                };
                prop_assert!(!capped_below_admin(&left) && !capped_below_admin(&right), "assertion failed");
            }
        }
    }

    /// `CalendarDate::check` must validate months/days (including leap years) and
    /// `PropertyFilter::matches` must remain type-safe across `PropertyValue` variants.
    #[test]
    fn prop_calendar_date_and_property_filter(
        year in 1970u16..=2100u16,
        month in 0u8..=14u8,
        day in 0u8..=33u8,
        n in -1000i64..=1000i64,
        bound in -1000i64..=1000i64,
    ) {
        let date = CalendarDate { year, month, day };
        let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
        let max_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => Some(31),
            4 | 6 | 9 | 11 => Some(30),
            2 => Some(if is_leap { 29 } else { 28 }),
            _ => None,
        };
        let expected_ok = max_day.is_some_and(|m| day >= 1 && day <= m);
        prop_assert_eq!(date.check().is_ok(), expected_ok);

        let val_int = PropertyValue::Integer(n);
        prop_assert!(PropertyFilter::Present.matches(&val_int), "assertion failed");
        prop_assert_eq!(PropertyFilter::GreaterThan(bound).matches(&val_int), n > bound);
        prop_assert!(!PropertyFilter::Contains("x".to_owned()).matches(&val_int), "assertion failed");
    }
}
