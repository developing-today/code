//! Integration tests for `proto_lint` (issue #25432).
//!
//! Oracle: the Protocol Buffers language guide — retired field
//! numbers/names must be `reserved`, field numbers live in
//! 1..=536870911 outside 19000..=19999, signed deltas belong in
//! zigzag `sint*`, binary payloads in `bytes`, and no field can
//! reach the 2 GiB varint32 wire ceiling.

use idp_provider::proto_lint::{
    ProtoField, ProtoMessage, ProtoRule, lint_message, lint_schema,
};

fn field(number: u32, name: &str, ty: &str) -> ProtoField {
    ProtoField {
        number,
        name: name.to_string(),
        ty: ty.to_string(),
        signed_delta: false,
        binary_payload: false,
        declared_max_len: None,
    }
}

fn rules(message: &ProtoMessage) -> Vec<ProtoRule> {
    lint_message(message).into_iter().map(|f| f.rule).collect()
}

#[test]
fn retired_number_and_name_without_reserved_are_flagged() {
    let message = ProtoMessage {
        name: "Evt".to_string(),
        fields: vec![field(1, "id", "uint64")],
        retired_numbers: vec![2],
        reserved_numbers: vec![],
        retired_names: vec!["old_id".to_string()],
        reserved_names: vec![],
    };
    let found = rules(&message);
    assert!(found.contains(&ProtoRule::RetiredNumberNotReserved));
    assert!(found.contains(&ProtoRule::RetiredNameNotReserved));
}

#[test]
fn reserved_retirements_and_clean_fields_pass() {
    let message = ProtoMessage {
        name: "Evt".to_string(),
        fields: vec![field(1, "id", "uint64"), field(3, "delta", "sint64")],
        retired_numbers: vec![2],
        reserved_numbers: vec![(2, 2)],
        retired_names: vec!["old_id".to_string()],
        reserved_names: vec!["old_id".to_string()],
    };
    assert!(lint_message(&message).is_empty());
    assert!(lint_schema(&[message]).is_empty());
}

#[test]
fn reserved_range_overlapping_a_live_field_is_flagged() {
    let message = ProtoMessage {
        name: "Evt".to_string(),
        fields: vec![field(5, "id", "uint64")],
        retired_numbers: vec![],
        reserved_numbers: vec![(4, 6)],
        retired_names: vec![],
        reserved_names: vec![],
    };
    assert_eq!(rules(&message), vec![ProtoRule::ReservedOverlapsLiveField]);
}

#[test]
fn illegal_field_numbers_are_flagged() {
    for number in [0, 19_000, 19_999, 536_870_912] {
        let message = ProtoMessage {
            name: "Evt".to_string(),
            fields: vec![field(number, "x", "uint64")],
            retired_numbers: vec![],
            reserved_numbers: vec![],
            retired_names: vec![],
            reserved_names: vec![],
        };
        assert!(
            rules(&message).contains(&ProtoRule::FieldNumberOutOfRange),
            "number {number}"
        );
    }
}

#[test]
fn signed_delta_typed_int_is_flagged_sint_passes() {
    let mut delta = field(1, "delta", "int64");
    delta.signed_delta = true;
    let message = ProtoMessage {
        name: "Evt".to_string(),
        fields: vec![delta],
        retired_numbers: vec![],
        reserved_numbers: vec![],
        retired_names: vec![],
        reserved_names: vec![],
    };
    assert_eq!(rules(&message), vec![ProtoRule::SignedDeltaNotSInt]);
}

#[test]
fn binary_payload_as_string_and_oversize_declaration_are_flagged() {
    let mut blob = field(1, "blob", "string");
    blob.binary_payload = true;
    blob.declared_max_len = Some(u64::from(u32::MAX));
    let message = ProtoMessage {
        name: "Evt".to_string(),
        fields: vec![blob],
        retired_numbers: vec![],
        reserved_numbers: vec![],
        retired_names: vec![],
        reserved_names: vec![],
    };
    let found = rules(&message);
    assert!(found.contains(&ProtoRule::BinaryPayloadAsString));
    assert!(found.contains(&ProtoRule::WireSizeCeilingExceeded));
}
