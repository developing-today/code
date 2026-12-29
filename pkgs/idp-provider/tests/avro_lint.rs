//! Integration tests for `avro_lint` (issue #25398).
//!
//! Oracle: the Apache Avro specification — a `null` default is read
//! against the first union branch, and single-object encoding is
//! the `C3 01` magic plus the 8-byte CRC-64-AVRO schema fingerprint
//! ahead of the binary record.

use idp_provider::avro_lint::{
    AvroField, AvroProducer, AvroRule, lint_field, lint_producer, parse_single_object_header,
    wrap_single_object,
};

fn field(union: Option<Vec<&str>>, has_null_default: bool) -> AvroField {
    AvroField {
        name: "maybe".to_string(),
        union: union.map(|u| u.into_iter().map(str::to_string).collect()),
        has_null_default,
    }
}

#[test]
fn null_default_with_null_first_passes() {
    assert!(lint_field(&field(Some(vec!["null", "string"]), true)).is_empty());
    // No null default: branch order is not this rule's business.
    assert!(lint_field(&field(Some(vec!["string", "null"]), false)).is_empty());
}

#[test]
fn null_default_not_first_is_flagged() {
    let found = lint_field(&field(Some(vec!["string", "null"]), true));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, AvroRule::NullDefaultNotFirstBranch);
}

#[test]
fn null_default_without_null_branch_is_flagged() {
    let found = lint_field(&field(Some(vec!["string", "long"]), true));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, AvroRule::NullDefaultWithoutNullBranch);
    let found = lint_field(&field(None, true));
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, AvroRule::NullDefaultWithoutNullBranch);
}

#[test]
fn unframed_standalone_producer_is_flagged() {
    let producer = AvroProducer {
        name: "exporter".to_string(),
        standalone_binary: true,
        single_object_framed: false,
    };
    let found = lint_producer(&producer);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].rule, AvroRule::UnframedStandaloneRecord);
    let framed = AvroProducer {
        single_object_framed: true,
        ..producer.clone()
    };
    assert!(lint_producer(&framed).is_empty());
    let container = AvroProducer {
        standalone_binary: false,
        ..producer
    };
    assert!(lint_producer(&container).is_empty());
}

#[test]
fn single_object_frame_roundtrips_and_rejects_bad_frames() {
    let fingerprint = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let framed = wrap_single_object(&fingerprint, b"record");
    assert_eq!(&framed[..2], &[0xC3, 0x01]);
    assert_eq!(parse_single_object_header(&framed).unwrap(), fingerprint);
    assert_eq!(&framed[10..], b"record");
    assert!(parse_single_object_header(&framed[..9]).is_err());
    let mut bad_magic = framed.clone();
    bad_magic[0] = 0xC2;
    assert!(parse_single_object_header(&bad_magic).is_err());
}
