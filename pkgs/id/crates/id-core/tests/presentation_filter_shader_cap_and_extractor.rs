//! Integration oracle verifying `FilterDef::shader()` extraction and that
//! `compose` requires the client to hold the declared `Capability::Shader`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::FilterRef;
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, Target, Tier,
};
use id_core::presentation_policy::{Rung, ShaderFormat};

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
fn shader_capability_is_extracted_and_enforced_during_compose() {
    let fmt = ShaderFormat::ShadertoyGlslFragmentV1;
    let shader_def = whole_def("fx/glow@1", &[Capability::Shader(fmt)], Rung::Static);
    assert_eq!(shader_def.shader(), Some(fmt));
    assert_eq!(whole_def("plain@1", &[], Rung::Static).shader(), None);

    let mut reg = FilterRegistry::new();
    reg.register(shader_def).expect("register");

    let without_shader = ClientCaps {
        tier: Tier::Tier1,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[fref("fx/glow@1")], Target::Whole, &without_shader),
        Composition::Falls {
            to: Rung::Static,
            issues: vec![FilterIssue::Missing(
                fref("fx/glow@1"),
                vec![Capability::Shader(fmt)]
            )],
        }
    );

    let with_shader = ClientCaps {
        tier: Tier::Tier1,
        has: std::iter::once(Capability::Shader(fmt)).collect(),
    };
    assert!(matches!(
        reg.compose(&[fref("fx/glow@1")], Target::Whole, &with_shader),
        Composition::Applies(defs) if defs.len() == 1
    ));
}
