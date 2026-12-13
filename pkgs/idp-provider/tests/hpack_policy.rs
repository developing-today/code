//! Conformance tests for the HPACK representation policy.
//! Oracle: RFC 7541 (HPACK), as named in #25089.

use idp_provider::hpack_policy::{
    audit_header_block, classify_first_byte, entry_size, must_never_index, DynamicTable,
    LiteralForm, PolicyError, ENTRY_OVERHEAD_OCTETS,
};

#[test]
fn sensitive_fields_are_recognised_case_insensitively() {
    assert!(must_never_index("authorization"));
    assert!(must_never_index("Authorization"));
    assert!(must_never_index("AUTHORIZATION"));
    assert!(must_never_index("cookie"));
    assert!(must_never_index("Cookie"));
    assert!(must_never_index("proxy-authorization"));
    assert!(!must_never_index(":path"));
    assert!(!must_never_index("content-type"));
    assert!(!must_never_index("x-authorization-copy"));
}

#[test]
fn first_byte_classification_matches_rfc7541_section6() {
    // 1xxxxxxx — Indexed.
    assert_eq!(classify_first_byte(0x80), LiteralForm::Indexed);
    assert_eq!(classify_first_byte(0xFF), LiteralForm::Indexed);
    // 01xxxxxx — Literal, Incremental Indexing.
    assert_eq!(
        classify_first_byte(0x40),
        LiteralForm::LiteralIncrementalIndexing
    );
    assert_eq!(
        classify_first_byte(0x7F),
        LiteralForm::LiteralIncrementalIndexing
    );
    // 001xxxxx — Dynamic Table Size Update.
    assert_eq!(
        classify_first_byte(0x20),
        LiteralForm::DynamicTableSizeUpdate
    );
    assert_eq!(
        classify_first_byte(0x3F),
        LiteralForm::DynamicTableSizeUpdate
    );
    // 0001xxxx — Literal, Never Indexed.
    assert_eq!(
        classify_first_byte(0x10),
        LiteralForm::LiteralNeverIndexed
    );
    assert_eq!(
        classify_first_byte(0x1F),
        LiteralForm::LiteralNeverIndexed
    );
    // 0000xxxx — Literal, Without Indexing.
    assert_eq!(
        classify_first_byte(0x00),
        LiteralForm::LiteralWithoutIndexing
    );
    assert_eq!(
        classify_first_byte(0x0F),
        LiteralForm::LiteralWithoutIndexing
    );
}

#[test]
fn sensitive_fields_pass_only_as_never_indexed() {
    // Never Indexed first byte (0001xxxx) passes for sensitive fields.
    assert!(idp_provider::hpack_policy::validate_field("authorization", 0x1F).is_ok());
    assert!(idp_provider::hpack_policy::validate_field("cookie", 0x10).is_ok());
    // Every other representation is a violation for sensitive fields.
    for first in [0x00u8, 0x0F, 0x40, 0x7F, 0x80, 0xFF] {
        let err = idp_provider::hpack_policy::validate_field("authorization", first)
            .expect_err("sensitive field in non-never-indexed form must fail");
        assert!(matches!(err, PolicyError::SensitiveFieldIndexed { .. }));
    }
    // Non-sensitive fields pass in any literal/indexed form.
    for first in [0x00u8, 0x10, 0x40, 0x80] {
        assert!(idp_provider::hpack_policy::validate_field(":path", first).is_ok());
    }
    // A size update is never a valid field representation.
    assert_eq!(
        idp_provider::hpack_policy::validate_field(":path", 0x20),
        Err(PolicyError::SizeUpdateAsField)
    );
}

#[test]
fn audit_reports_every_violation_in_order() {
    let block = [
        (":method", 0x82u8),        // indexed, fine
        ("authorization", 0x47u8),  // incremental indexing: violation
        ("cookie", 0x10u8),         // never indexed, fine
        ("cookie", 0x00u8),         // without indexing: violation
    ];
    let errs = audit_header_block(&block);
    assert_eq!(errs.len(), 2);
    assert!(matches!(
        &errs[0],
        PolicyError::SensitiveFieldIndexed { name, .. } if name == "authorization"
    ));
    assert!(matches!(
        &errs[1],
        PolicyError::SensitiveFieldIndexed { name, .. } if name == "cookie"
    ));
    assert!(audit_header_block(&[("authorization", 0x1F), (":path", 0x84)]).is_empty());
}

#[test]
fn entry_size_uses_the_32_octet_overhead() {
    assert_eq!(ENTRY_OVERHEAD_OCTETS, 32);
    // RFC 7541 §4.1: name + value + 32.
    assert_eq!(entry_size("a", "b"), 34);
    assert_eq!(entry_size(":path", "/sample"), 5 + 7 + 32);
    assert_eq!(entry_size("", ""), 32);
}

#[test]
fn insertion_evicts_oldest_until_the_entry_fits() {
    // Max 128: three 34-octet entries fit (102); the fourth evicts
    // the oldest (still 102, newest three remain).
    let mut table = DynamicTable::new(128);
    assert!(table.insert("a", "1"));
    assert!(table.insert("b", "2"));
    assert!(table.insert("c", "3"));
    assert_eq!(table.size(), 102);
    assert_eq!(table.len(), 3);
    assert!(table.insert("d", "4"));
    assert_eq!(table.size(), 102);
    assert_eq!(table.len(), 3);
    // Index 1 is the newest; the oldest ("a") was evicted (§4.4).
    assert_eq!(table.get(1), Some(("d", "4")));
    assert_eq!(table.get(3), Some(("b", "2")));
    assert_eq!(table.get(4), None);
    assert!(table.size() <= table.max_size());
}

#[test]
fn oversized_entry_empties_the_table_and_is_not_added() {
    // RFC 7541 §4.4: an entry larger than the maximum size evicts
    // every entry and is itself not added.
    let mut table = DynamicTable::new(64);
    assert!(table.insert("a", "1"));
    assert_eq!(table.len(), 1);
    let big_value = "x".repeat(64); // 1 + 64 + 32 = 97 > 64
    assert!(!table.insert("b", &big_value));
    assert!(table.is_empty());
    assert_eq!(table.size(), 0);
}

#[test]
fn shrinking_the_maximum_evicts_from_the_oldest_end() {
    // RFC 7541 §4.3.
    let mut table = DynamicTable::new(128);
    assert!(table.insert("a", "1"));
    assert!(table.insert("b", "2"));
    assert!(table.insert("c", "3"));
    assert_eq!(table.size(), 102);
    table.set_max_size(40);
    // Only the newest 34-octet entry survives.
    assert_eq!(table.len(), 1);
    assert_eq!(table.size(), 34);
    assert_eq!(table.get(1), Some(("c", "3")));
}
