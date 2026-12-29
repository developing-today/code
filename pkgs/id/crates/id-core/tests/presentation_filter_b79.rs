#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{FilterRef, PartName};
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, RegistryError, Target, Tier,
};
use id_core::presentation_policy::Rung;

fn make_filter(name: &str, caps: BTreeSet<Capability>, fallback: Rung) -> FilterDef {
    FilterDef {
        reference: name.parse().unwrap(),
        applies_to: AppliesTo::Whole,
        capabilities: caps,
        cost: CostInputs {
            target_area: 64,
            channels: 4,
            passes: 1,
        },
        fallback,
        authority: Authority::ClientBuiltIn,
        disguise: false,
    }
}

#[test]
fn registry_rejects_rich_fallback_and_duplicates() {
    let mut reg = FilterRegistry::new();
    let bad = make_filter("bad@1", BTreeSet::new(), Rung::Rich);
    assert!(matches!(
        reg.register(bad),
        Err(RegistryError::FallbackIsRich(_))
    ));

    let good = make_filter("tint@1", BTreeSet::from([Capability::Raster]), Rung::Static);
    reg.register(good.clone()).unwrap();
    assert!(matches!(
        reg.register(good),
        Err(RegistryError::Duplicate(_))
    ));
}

#[test]
fn compose_applies_supported_chain_and_falls_back_on_missing_cap_or_wrong_target() {
    let mut reg = FilterRegistry::new();
    let tint: FilterRef = "tint@1".parse().unwrap();
    reg.register(make_filter(
        "tint@1",
        BTreeSet::from([Capability::Raster]),
        Rung::Static,
    ))
    .unwrap();

    let cap_client = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::from([Capability::Raster]),
    };
    assert!(matches!(
        reg.compose(&[tint.clone()], Target::Whole, &cap_client),
        Composition::Applies(v) if v.len() == 1
    ));

    let part = PartName::new("hat").unwrap();
    assert!(matches!(
        reg.compose(&[tint.clone()], Target::Part(&part), &cap_client),
        Composition::Falls { to: Rung::Static, issues }
            if matches!(issues.as_slice(), [FilterIssue::WrongTarget(_)])
    ));

    let empty_client = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    assert!(matches!(
        reg.compose(&[tint], Target::Whole, &empty_client),
        Composition::Falls {
            to: Rung::Static,
            ..
        }
    ));
    // Tiers are richest-first: the richest client composes the longest
    // chains (Tier1 8, Tier2 4, line-mode Tier3 none).
    assert_eq!(
        (
            Tier::Tier1.max_chain(),
            Tier::Tier2.max_chain(),
            Tier::Tier3.max_chain()
        ),
        (8, 4, 0)
    );
}
