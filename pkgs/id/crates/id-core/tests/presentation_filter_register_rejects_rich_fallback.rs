//! Integration oracle verifying that `FilterRegistry::register` rejects a
//! filter whose `fallback` is `Rung::Rich` with `RegistryError::FallbackIsRich`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, CostInputs, FilterDef, FilterRegistry, RegistryError,
};
use id_core::presentation_policy::Rung;

fn fref(s: &str) -> FilterRef {
    s.parse().expect("valid filter ref")
}

fn whole_def(name: &str, caps: &[Capability], fallback: Rung) -> FilterDef {
    FilterDef {
        reference: fref(name),
        applies_to: AppliesTo::Whole,
        capabilities: caps.iter().cloned().collect(),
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
fn registering_rich_fallback_returns_fallback_is_rich_error() {
    let mut reg = FilterRegistry::new();
    let r = fref("bad@1");
    assert_eq!(
        reg.register(whole_def("bad@1", &[], Rung::Rich)),
        Err(RegistryError::FallbackIsRich(r))
    );
}
