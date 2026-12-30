#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_store::chat_anchor` (run 115555).
//!
//! Covers `PartSelector` validation and `pa1` URL-fragment `encode_v1`/`parse_v1`
//! roundtrips across `TextRange`, `Block`, and `Region` variants, invalid
//! range/region rejection, `ObjectRef` JSON serialization, and `AnchorRelation`
//! metadata.

use id_store::chat_anchor::{
    AnchorError, AnchorRelation, CHAT_ANCHOR_KIND, MAX_IDENTIFIER_BYTES, MAX_REGION_VALUE_BYTES,
    ObjectRef, PartSelector, is_chat_anchor_kind,
};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._-]{0,24}"
}

fn arb_b64url() -> impl Strategy<Value = String> {
    "[A-Za-z0-9_-]{1,48}"
}

proptest! {
    #[test]
    fn prop_part_selector_text_range_encode_parse_v1_roundtrip(
        rev_bytes in proptest::collection::vec(any::<u8>(), 1..32),
        part_id in arb_ident(),
        start in 0u64..100_000u64,
        span in 1u64..100_000u64,
    ) {
        let rev = Hash::digest(&rev_bytes);
        let sel = PartSelector::TextRange {
            part_id,
            start,
            end: start + span,
        };
        prop_assert_eq!(sel.check(), Ok(()));
        let encoded = sel.encode_v1(&rev);
        prop_assert!(encoded.starts_with("pa1~r~"));
        let (parsed_rev, parsed_sel) = PartSelector::parse_v1(&encoded).unwrap();
        prop_assert_eq!(parsed_rev, rev);
        prop_assert_eq!(parsed_sel, sel);
    }

    #[test]
    fn prop_part_selector_block_and_region_encode_parse_v1_roundtrip(
        rev_bytes in proptest::collection::vec(any::<u8>(), 1..32),
        part_id in arb_ident(),
        block_id in arb_ident(),
        opt_part in prop::option::of(arb_ident()),
        selector_type in arb_ident(),
        value in arb_b64url(),
    ) {
        let rev = Hash::digest(&rev_bytes);

        let block = PartSelector::Block { part_id, block_id };
        prop_assert_eq!(block.check(), Ok(()));
        let enc_block = block.encode_v1(&rev);
        prop_assert!(enc_block.starts_with("pa1~b~"));
        prop_assert_eq!(PartSelector::parse_v1(&enc_block).unwrap(), (rev, block));

        let region = PartSelector::Region {
            part_id: opt_part,
            selector_type,
            value,
        };
        prop_assert_eq!(region.check(), Ok(()));
        let enc_region = region.encode_v1(&rev);
        prop_assert!(enc_region.starts_with("pa1~g~"));
        prop_assert_eq!(PartSelector::parse_v1(&enc_region).unwrap(), (rev, region));
    }

    #[test]
    fn prop_part_selector_rejects_inverted_range_and_bad_region_values(
        part_id in arb_ident(),
        selector_type in arb_ident(),
        end in 0u64..100_000u64,
        extra in 0u64..100_000u64,
    ) {
        let bad_range = PartSelector::TextRange {
            part_id: part_id.clone(),
            start: end + extra,
            end,
        };
        prop_assert!(matches!(bad_range.check(), Err(AnchorError::Field(_))));

        let empty_region = PartSelector::Region {
            part_id: Some(part_id.clone()),
            selector_type: selector_type.clone(),
            value: String::new(),
        };
        prop_assert!(matches!(empty_region.check(), Err(AnchorError::Field(_))));

        let padded_region = PartSelector::Region {
            part_id: Some(part_id),
            selector_type,
            value: "abc=".to_owned(),
        };
        prop_assert!(matches!(padded_region.check(), Err(AnchorError::Field(_))));
    }

    #[test]
    fn prop_object_ref_json_roundtrip(
        obj_bytes in proptest::collection::vec(any::<u8>(), 1..32),
        author in any::<[u8; 32]>(),
    ) {
        let obj_id = Hash::digest(&obj_bytes);
        let r = ObjectRef::new(obj_id, author);
        prop_assert_eq!(r.object_hash(), obj_id);
        let json = serde_json::to_string(&r).unwrap();
        let decoded: ObjectRef = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, r);
    }
}

#[test]
fn chat_anchor_constants_and_relations_are_exact() {
    assert!(is_chat_anchor_kind(CHAT_ANCHOR_KIND));
    assert!(!is_chat_anchor_kind("chat.anchor.v0"));
    assert_eq!(MAX_IDENTIFIER_BYTES, 128);
    assert_eq!(MAX_REGION_VALUE_BYTES, 1_024);
    assert!(AnchorRelation::AnchoredToPart.needs_part());
    assert!(!AnchorRelation::About.needs_part());
    assert!(!AnchorRelation::DerivedFrom.needs_part());
    assert!(!AnchorRelation::TalkFor.needs_part());
}
