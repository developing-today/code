#![forbid(unsafe_code)]
//! Integration tests for `id_core::array_order` (#10202).
//!
//! Covers unsigned lexicographic byte ordering, null-before-empty-bytes slot
//! ordering, prefix-before-extension address ordering, and exact equivalence
//! with Rust's standard `Ord` over `Vec<Option<Vec<u8>>>`.

use std::cmp::Ordering;

use id_core::array_order::{cmp_address, cmp_bytes, cmp_slot};

#[test]
fn cmp_bytes_uses_unsigned_lexicographic_order_and_prefix_precedence() {
    let ordered: [&[u8]; 7] = [
        b"",
        &[0x00],
        &[0x00, 0x00],
        &[0x00, 0x01],
        &[0x7f],
        &[0x80],
        &[0xff],
    ];

    for (i, a) in ordered.iter().enumerate() {
        for (j, b) in ordered.iter().enumerate() {
            assert_eq!(cmp_bytes(a, b), i.cmp(&j));
        }
    }
}

#[test]
fn cmp_slot_orders_null_before_empty_bytes_and_nonempty_bytes() {
    let slots: [Option<Vec<u8>>; 6] = [
        None,
        Some(Vec::new()),
        Some(vec![0x00]),
        Some(vec![0x00, 0x00]),
        Some(vec![0x7f]),
        Some(vec![0x80]),
    ];

    for (i, a) in slots.iter().enumerate() {
        for (j, b) in slots.iter().enumerate() {
            assert_eq!(cmp_slot(a.as_ref(), b.as_ref()), i.cmp(&j));
        }
    }
}

#[test]
fn cmp_address_orders_slotwise_with_shorter_prefix_first_and_matches_vec_ord() {
    let addresses: Vec<Vec<Option<Vec<u8>>>> = vec![
        vec![],
        vec![None],
        vec![None, None],
        vec![None, Some(vec![])],
        vec![None, Some(vec![0x00])],
        vec![Some(vec![])],
        vec![Some(vec![]), None],
        vec![Some(vec![]), Some(vec![])],
        vec![Some(vec![0x00])],
        vec![Some(vec![0x00]), None],
        vec![Some(vec![0x00, 0x00])],
        vec![Some(vec![0x7f])],
        vec![Some(vec![0x80])],
        vec![Some(vec![0xff])],
    ];

    for (i, a) in addresses.iter().enumerate() {
        assert_eq!(cmp_address(a, a), Ordering::Equal);
        for (j, b) in addresses.iter().enumerate() {
            let ord = cmp_address(a, b);
            assert_eq!(ord, i.cmp(&j));
            assert_eq!(ord, a.cmp(b));
            assert_eq!(cmp_address(b, a), ord.reverse());
        }
    }
}
