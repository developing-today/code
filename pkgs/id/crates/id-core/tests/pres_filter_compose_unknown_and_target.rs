#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{FilterRef, PartName};
use id_core::presentation_filter::{
    AppliesTo, Authority, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn unknown_filter_and_wrong_target_produce_ordered_issues() {
    let mut reg = FilterRegistry::new();
    reg.register(FilterDef {
        reference: fref("hat-only@1"),
        applies_to: AppliesTo::Parts(BTreeSet::from([PartName::new("hat").unwrap()])),
        capabilities: BTreeSet::new(),
        cost: CostInputs::default(),
        fallback: Rung::Tileset,
        authority: Authority::AssetAuthor,
        disguise: false,
    })
    .unwrap();

    let client = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    let cape = PartName::new("cape").unwrap();

    assert_eq!(
        reg.compose(
            &[fref("ghost@1"), fref("hat-only@1")],
            Target::Whole,
            &client
        ),
        Composition::Falls {
            to: Rung::Tileset,
            issues: vec![
                FilterIssue::Unknown(fref("ghost@1")),
                FilterIssue::WrongTarget(fref("hat-only@1")),
            ],
        }
    );

    assert_eq!(
        reg.compose(&[fref("hat-only@1")], Target::Part(&cape), &client),
        Composition::Falls {
            to: Rung::Tileset,
            issues: vec![FilterIssue::WrongTarget(fref("hat-only@1"))],
        }
    );
}
