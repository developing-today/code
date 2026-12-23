//! Integration oracle verifying that an unregistered filter never no-ops:
//! it falls to `Rung::Static` with `FilterIssue::Unknown`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    ClientCaps, Composition, FilterIssue, FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::Rung;

#[test]
fn unknown_filter_falls_to_static_with_unknown_issue() {
    let reg = FilterRegistry::new();
    let missing: FilterRef = "ghost@1".parse().expect("ref");
    let client = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[missing.clone()], Target::Whole, &client),
        Composition::Falls {
            to: Rung::Static,
            issues: vec![FilterIssue::Unknown(missing)],
        }
    );
}
