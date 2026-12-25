#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::array_order::cmp_address;

#[test]
fn cmp_address_matches_array_address_ord_on_all_pairs() {
    let samples = vec![
        vec![],
        vec![None],
        vec![None, None],
        vec![None, Some(vec![])],
        vec![None, Some(vec![0x00])],
        vec![Some(vec![])],
        vec![Some(vec![]), None],
        vec![Some(vec![0x00])],
        vec![Some(vec![0x7f])],
        vec![Some(vec![0x80])],
        vec![Some(vec![0xff, 0x00])],
    ];

    for a in &samples {
        let addr_a = ArrayAddress::new(a.clone());
        for b in &samples {
            let addr_b = ArrayAddress::new(b.clone());
            let by_fn = cmp_address(a, b);
            let by_ord = addr_a.cmp(&addr_b);
            let by_vec = a.cmp(b);
            assert_eq!(by_fn, by_ord);
            assert_eq!(by_fn, by_vec);
        }
    }
}
