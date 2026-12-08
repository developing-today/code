#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::array_order::cmp_bytes;

#[test]
fn cmp_bytes_orders_unsigned_lexicographically_with_prefix_first() {
    let ordered: &[&[u8]] = &[
        b"",
        &[0x00],
        &[0x00, 0x00],
        &[0x00, 0x01],
        &[0x01],
        &[0x7f],
        &[0x80],
        &[0x80, 0x00],
        &[0xff],
        &[0xff, 0xff],
    ];

    for (i, a) in ordered.iter().enumerate() {
        assert_eq!(cmp_bytes(a, a), Ordering::Equal);
        for b in &ordered[i + 1..] {
            assert_eq!(cmp_bytes(a, b), Ordering::Less);
            assert_eq!(cmp_bytes(b, a), Ordering::Greater);
        }
    }
}
