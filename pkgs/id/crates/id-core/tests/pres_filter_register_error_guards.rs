#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_filter::{
    AppliesTo, Authority, CostInputs, FilterDef, FilterRegistry, RegistryError,
};
use id_core::presentation_policy::Rung;

fn base_def(name: &str) -> FilterDef {
    FilterDef {
        reference: name.parse().unwrap(),
        applies_to: AppliesTo::Whole,
        capabilities: BTreeSet::new(),
        cost: CostInputs::default(),
        fallback: Rung::Static,
        authority: Authority::ClientBuiltIn,
        disguise: false,
    }
}

#[test]
fn register_rejects_rich_fallback_empty_parts_and_duplicates() {
    let mut reg = FilterRegistry::new();

    let mut rich_fb = base_def("bad-fb@1");
    rich_fb.fallback = Rung::Rich;
    assert_eq!(
        reg.register(rich_fb),
        Err(RegistryError::FallbackIsRich("bad-fb@1".parse().unwrap()))
    );

    let mut no_parts = base_def("empty-parts@1");
    no_parts.applies_to = AppliesTo::Parts(BTreeSet::new());
    assert_eq!(
        reg.register(no_parts),
        Err(RegistryError::NoParts("empty-parts@1".parse().unwrap()))
    );

    reg.register(base_def("tint@1")).unwrap();
    assert_eq!(
        reg.register(base_def("tint@1")),
        Err(RegistryError::Duplicate("tint@1".parse().unwrap()))
    );
}
