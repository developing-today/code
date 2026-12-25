#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::array_order::cmp_slot;

#[test]
fn cmp_slot_places_null_strictly_before_empty_and_nonempty_bytes() {
    let slots = vec![
        None,
        Some(Vec::new()),
        Some(vec![0x00]),
        Some(vec![0x00, 0xff]),
        Some(vec![0x80]),
        Some(vec![0xff]),
    ];

    for i in 0..slots.len() {
        assert_eq!(cmp_slot(&slots[i], &slots[i]), Ordering::Equal);
        for j in (i + 1)..slots.len() {
            assert_eq!(cmp_slot(&slots[i], &slots[j]), Ordering::Less);
            assert_eq!(cmp_slot(&slots[j], &slots[i]), Ordering::Greater);
        }
    }
}
