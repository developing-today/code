#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, CostInputs, FilterDef, FilterRegistry,
};
use id_core::presentation_policy::{FilterFacts, Rung, ShaderFormat};

#[test]
fn facts_bridges_disguise_and_shader_metadata() {
    let mut reg = FilterRegistry::new();
    let fref = "fx/holo@1".parse().unwrap();
    let def = FilterDef {
        reference: fref,
        applies_to: AppliesTo::Whole,
        capabilities: BTreeSet::from([
            Capability::GpuFragment,
            Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1),
        ]),
        cost: CostInputs {
            target_area: 128,
            channels: 4,
            passes: 2,
        },
        fallback: Rung::Tileset,
        authority: Authority::World,
        disguise: true,
    };
    assert_eq!(def.shader(), Some(ShaderFormat::ShadertoyGlslFragmentV1));
    reg.register(def).unwrap();

    assert_eq!(
        reg.facts(&"fx/holo@1".parse().unwrap()),
        Some(FilterFacts {
            filter: "fx/holo@1".parse().unwrap(),
            disguise: true,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        })
    );
    assert_eq!(reg.facts(&"missing@1".parse().unwrap()), None);
}
