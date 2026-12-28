//! Spec-derived test table for `id_core::presentation_filter` (Refs #20793, #20785).

use std::collections::BTreeSet;

use id_core::presentation_asset::{FilterRef, PartName};
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, RegistryError, Target, Tier,
};
use id_core::presentation_policy::{Rung, ShaderFormat};

fn fref(s: &str) -> FilterRef {
    s.parse().expect("valid FilterRef")
}

fn part(s: &str) -> PartName {
    s.parse().expect("valid PartName")
}

fn caps(items: &[Capability]) -> BTreeSet<Capability> {
    items.iter().cloned().collect()
}

fn make_def(
    name: &str,
    applies_to: AppliesTo,
    capabilities: &[Capability],
    fallback: Rung,
    disguise: bool,
) -> FilterDef {
    FilterDef {
        reference: fref(name),
        applies_to,
        capabilities: caps(capabilities),
        cost: CostInputs {
            target_area: 64,
            channels: 4,
            passes: 1,
        },
        fallback,
        authority: Authority::ClientBuiltIn,
        disguise,
    }
}

#[test]
fn presentation_filter_tier_bounds_and_capability_display_table() {
    let tier_cases: &[(Tier, usize)] = &[
        (Tier::Tier1, 8),
        (Tier::Tier2, 4),
        (Tier::Tier3, 0),
    ];
    for &(tier, max_chain) in tier_cases {
        assert_eq!(tier.max_chain(), max_chain);
    }
    assert!(Tier::Tier1 < Tier::Tier2);
    assert!(Tier::Tier2 < Tier::Tier3);

    let cap_cases: &[(Capability, &str)] = &[
        (Capability::Raster, "raster"),
        (Capability::GpuFragment, "gpu-fragment"),
        (Capability::Animation, "animation"),
        (Capability::BlendMode("add".to_owned()), "blend-mode:add"),
        (Capability::MinTier(Tier::Tier2), "min-tier:Tier2"),
        (
            Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1),
            "shader:shadertoy.glsl.fragment/v1",
        ),
    ];
    for (cap, expected) in cap_cases {
        assert_eq!(cap.to_string(), *expected);
    }
}

#[test]
fn presentation_filter_registry_validation_and_facts_table() {
    let mut reg = FilterRegistry::new();

    // Rich fallback is rejected.
    let rich_fb = make_def("fx/bad-rich@1", AppliesTo::Whole, &[], Rung::Rich, false);
    assert_eq!(
        reg.register(rich_fb),
        Err(RegistryError::FallbackIsRich(fref("fx/bad-rich@1")))
    );

    // Empty part set is rejected.
    let no_parts = make_def(
        "fx/no-parts@1",
        AppliesTo::Parts(BTreeSet::new()),
        &[],
        Rung::Static,
        false,
    );
    assert_eq!(
        reg.register(no_parts),
        Err(RegistryError::NoParts(fref("fx/no-parts@1")))
    );

    // Valid shader + disguise filter registers once and exposes facts.
    let shader_def = make_def(
        "fx/cloak@1",
        AppliesTo::Whole,
        &[
            Capability::GpuFragment,
            Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1),
        ],
        Rung::Tileset,
        true,
    );
    reg.register(shader_def.clone()).expect("register cloak");
    assert_eq!(
        reg.register(shader_def),
        Err(RegistryError::Duplicate(fref("fx/cloak@1")))
    );

    let facts = reg.facts(&fref("fx/cloak@1")).expect("facts present");
    assert_eq!(facts.filter, fref("fx/cloak@1"));
    assert!(facts.disguise);
    assert_eq!(facts.shader, Some(ShaderFormat::ShadertoyGlslFragmentV1));
    assert!(reg.facts(&fref("fx/missing@1")).is_none());
}

#[test]
fn presentation_filter_compose_decision_table() {
    let mut reg = FilterRegistry::new();
    let f_tint = fref("fx/tint@1");
    let f_glow = fref("fx/glow@1");
    let f_cape = fref("fx/cape-wave@1");
    let f_unknown = fref("fx/unknown@1");

    reg.register(make_def(
        "fx/tint@1",
        AppliesTo::Whole,
        &[Capability::Raster, Capability::MinTier(Tier::Tier2)],
        Rung::Static,
        false,
    ))
    .expect("tint");
    reg.register(make_def(
        "fx/glow@1",
        AppliesTo::Whole,
        &[Capability::GpuFragment, Capability::Animation],
        Rung::Tileset,
        false,
    ))
    .expect("glow");
    let mut cape_parts = BTreeSet::new();
    cape_parts.insert(part("cape"));
    reg.register(make_def(
        "fx/cape-wave@1",
        AppliesTo::Parts(cape_parts),
        &[Capability::Animation],
        Rung::Glyph,
        false,
    ))
    .expect("cape-wave");

    let rich_client = ClientCaps {
        tier: Tier::Tier1,
        has: caps(&[
            Capability::Raster,
            Capability::GpuFragment,
            Capability::Animation,
        ]),
    };
    let tier2_basic = ClientCaps {
        tier: Tier::Tier2,
        has: caps(&[Capability::Raster]),
    };
    let tier3_line = ClientCaps {
        tier: Tier::Tier3,
        has: BTreeSet::new(),
    };

    // Tier3 rejects any non-empty chain as TooLong (max = 0).
    assert_eq!(
        reg.compose(std::slice::from_ref(&f_tint), Target::Whole, &tier3_line),
        Composition::TooLong { len: 1, max: 0 }
    );

    // Tier2 rejects 5-filter chain as TooLong (max = 4).
    let five = vec![
        f_tint.clone(),
        f_tint.clone(),
        f_tint.clone(),
        f_tint.clone(),
        f_tint.clone(),
    ];
    assert_eq!(
        reg.compose(&five, Target::Whole, &tier2_basic),
        Composition::TooLong { len: 5, max: 4 }
    );

    // Rich client applies whole-asset chain in order.
    match reg.compose(&[f_tint.clone(), f_glow.clone()], Target::Whole, &rich_client) {
        Composition::Applies(defs) => {
            assert_eq!(defs.len(), 2);
            assert_eq!(defs[0].reference, f_tint);
            assert_eq!(defs[1].reference, f_glow);
        }
        other => panic!("expected Applies, got {other:?}"),
    }

    // Part-scoped filter applies only to matching part.
    let cape_part = part("cape");
    match reg.compose(
        std::slice::from_ref(&f_cape),
        Target::Part(&cape_part),
        &rich_client,
    ) {
        Composition::Applies(defs) => {
            assert_eq!(defs.len(), 1);
            assert_eq!(defs[0].reference, f_cape);
        }
        other => panic!("expected Applies for cape part, got {other:?}"),
    }

    // Mixed failure chain collects Unknown, WrongTarget, and Missing in order and picks poorest rung.
    let mixed = vec![f_unknown.clone(), f_cape.clone(), f_glow.clone()];
    assert_eq!(
        reg.compose(&mixed, Target::Whole, &tier2_basic),
        Composition::Falls {
            to: Rung::Glyph,
            issues: vec![
                FilterIssue::Unknown(f_unknown),
                FilterIssue::WrongTarget(f_cape),
                FilterIssue::Missing(
                    f_glow,
                    vec![Capability::GpuFragment, Capability::Animation],
                ),
            ],
        }
    );
}
