//! Integration oracle verifying that `FilterRegistry::register` refuses a
//! duplicate `name@version` and preserves the original definition.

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
fn duplicate_filter_registration_fails_and_keeps_original() {
    let mut reg = FilterRegistry::new();
    let first = whole_def("tint@1", &[], Rung::Static);
    let second = whole_def("tint@1", &[], Rung::Glyph);

    reg.register(first.clone()).expect("first register");
    assert_eq!(
        reg.register(second),
        Err(RegistryError::Duplicate(fref("tint@1")))
    );
    assert_eq!(reg.get(&fref("tint@1")), Some(&first));
}
