#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::array_shorthand::{PrefixFill, ShorthandPolicy, TextEncoding};

#[test]
fn policy_accessors_report_configured_slot_and_fixed_v2_defaults() {
    for slot in [0usize, 1, 2, 7] {
        let policy = ShorthandPolicy::new(slot);
        assert_eq!(policy.default_slot(), slot);
        assert_eq!(policy.prefix_fill(), PrefixFill::Null);
        assert_eq!(policy.text_encoding(), TextEncoding::Utf8);
    }
}

#[test]
fn policy_expand_fills_preceding_slots_with_null_and_places_utf8_at_default_slot() {
    let at_zero = ShorthandPolicy::new(0).expand("name").unwrap();
    assert_eq!(at_zero, ArrayAddress::new(vec![Some(b"name".to_vec())]));

    let at_two = ShorthandPolicy::new(2).expand("name").unwrap();
    assert_eq!(
        at_two,
        ArrayAddress::new(vec![None, None, Some(b"name".to_vec())])
    );

    let at_five = ShorthandPolicy::new(5).expand("item").unwrap();
    assert_eq!(at_five.len(), 6);
    assert!(at_five.slots()[..5].iter().all(Option::is_none));
    assert_eq!(at_five.slots()[5], Some(b"item".to_vec()));
}
