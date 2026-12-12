#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_filter::Tier;

#[test]
fn tier_ordering_and_max_chain_values() {
    assert!(Tier::Tier1 < Tier::Tier2);
    assert!(Tier::Tier2 < Tier::Tier3);

    assert_eq!(Tier::Tier1.max_chain(), 8);
    assert_eq!(Tier::Tier2.max_chain(), 4);
    assert_eq!(Tier::Tier3.max_chain(), 0);
}
