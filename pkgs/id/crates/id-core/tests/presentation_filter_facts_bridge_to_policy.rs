//! Integration oracle verifying `FilterRegistry::facts` returns exact
//! `FilterFacts` for registered filters and `None` for unregistered refs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, CostInputs, FilterDef, FilterRegistry,
};
use id_core::presentation_policy::{FilterFacts, Rung, ShaderFormat};

#[test]
fn registry_facts_exposes_disguise_and_shader_metadata() {
    let mut reg = FilterRegistry::new();
    let r: FilterRef = "mask/cloak@1".parse().expect("ref");
    let fmt = ShaderFormat::ShadertoyGlslFragmentV1;
    reg.register(FilterDef {
        reference: r.clone(),
        applies_to: AppliesTo::Whole,
        capabilities: std::iter::once(Capability::Shader(fmt)).collect(),
        cost: CostInputs::default(),
        fallback: Rung::Static,
        authority: Authority::World,
        disguise: true,
    })
    .expect("register");

    assert_eq!(
        reg.facts(&r),
        Some(FilterFacts {
            filter: r,
            disguise: true,
            shader: Some(fmt),
        })
    );
    let missing: FilterRef = "unknown@1".parse().expect("ref");
    assert_eq!(reg.facts(&missing), None);
}
