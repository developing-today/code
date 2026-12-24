#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;

use id_core::array_address::ArrayAddress;

#[test]
fn empty_and_default_are_identical_zero_length_addresses() {
    let empty = ArrayAddress::empty();
    let def = ArrayAddress::default();
    let from_new = ArrayAddress::new(Vec::new());

    assert_eq!(empty, def);
    assert_eq!(empty, from_new);
    assert!(empty.is_empty());
    assert_eq!(empty.len(), 0);
    assert!(empty.slots().is_empty());
}

#[test]
fn null_slot_and_empty_bytes_slot_and_omitted_slot_are_distinct() {
    let omitted = ArrayAddress::empty();
    let one_null = ArrayAddress::new(vec![None]);
    let one_empty_bytes = ArrayAddress::new(vec![Some(Vec::new())]);
    let trailing_null = ArrayAddress::new(vec![Some(b"a".to_vec()), None]);
    let without_trailing = ArrayAddress::new(vec![Some(b"a".to_vec())]);

    assert_ne!(omitted, one_null);
    assert_ne!(omitted, one_empty_bytes);
    assert_ne!(one_null, one_empty_bytes);
    assert_ne!(trailing_null, without_trailing);

    assert_eq!(one_null.len(), 1);
    assert!(!one_null.is_empty());
    assert_eq!(one_empty_bytes.len(), 1);
    assert!(!one_empty_bytes.is_empty());
    assert_eq!(one_null.slots(), &[None]);
    assert_eq!(one_empty_bytes.slots(), &[Some(Vec::new())]);

    let mut set = HashSet::new();
    set.insert(omitted);
    set.insert(one_null);
    set.insert(one_empty_bytes);
    set.insert(trailing_null);
    set.insert(without_trailing);
    assert_eq!(set.len(), 5);
}
