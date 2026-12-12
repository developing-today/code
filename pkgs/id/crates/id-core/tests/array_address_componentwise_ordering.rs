#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cmp::Ordering;

use id_core::array_address::ArrayAddress;

#[test]
fn total_order_matches_s4_25_rules() {
    let ordered = vec![
        ArrayAddress::empty(),
        ArrayAddress::new(vec![None]),
        ArrayAddress::new(vec![None, None]),
        ArrayAddress::new(vec![None, Some(Vec::new())]),
        ArrayAddress::new(vec![Some(Vec::new())]),
        ArrayAddress::new(vec![Some(vec![0x00])]),
        ArrayAddress::new(vec![Some(vec![0x00, 0x00])]),
        ArrayAddress::new(vec![Some(vec![0x7f])]),
        ArrayAddress::new(vec![Some(vec![0x80])]),
        ArrayAddress::new(vec![Some(vec![0xff])]),
        ArrayAddress::new(vec![Some(vec![0xff]), None]),
    ];

    for i in 0..ordered.len() {
        assert_eq!(ordered[i].cmp(&ordered[i]), Ordering::Equal);
        assert_eq!(ordered[i].partial_cmp(&ordered[i]), Some(Ordering::Equal));
        for j in (i + 1)..ordered.len() {
            assert_eq!(ordered[i].cmp(&ordered[j]), Ordering::Less);
            assert_eq!(ordered[j].cmp(&ordered[i]), Ordering::Greater);
        }
    }
}
