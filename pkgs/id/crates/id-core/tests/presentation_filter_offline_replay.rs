//! Defensive offline-replay verification suite for `id_core::presentation_filter` (Refs #14731).
//!
//! Validates the named filter registry contract: registration invariants
//! (rejecting `Rung::Rich` fallbacks, duplicates, and empty part sets), tier
//! chain-length bounds (`Tier1: 8`, `Tier2: 4`, `Tier3: 0`), ordered composition,
//! poorest-rung degradation without silent no-ops, part-target isolation, and
//! `FilterRegistry::facts` policy bridge integrity.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{FilterRef, PartName};
use id_core::presentation_filter::{
    AppliesTo, Authority, Capability, ClientCaps, Composition, CostInputs, FilterDef, FilterIssue,
    FilterRegistry, RegistryError, Target, Tier,
};
use id_core::presentation_policy::{FilterFacts, Rung, ShaderFormat};

fn fref(s: &str) -> FilterRef {
    s.parse().expect("valid FilterRef")
}

fn part(s: &str) -> PartName {
    PartName::new(s).expect("valid PartName")
}

fn make_def(
    reference: &str,
    applies_to: AppliesTo,
    caps: Vec<Capability>,
    fallback: Rung,
    disguise: bool,
) -> FilterDef {
    FilterDef {
        reference: fref(reference),
        applies_to,
        capabilities: caps.into_iter().collect(),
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
fn register_rejects_rich_fallback_empty_parts_and_duplicates() {
    let mut reg = FilterRegistry::new();

    let rich_err = reg
        .register(make_def(
            "fx/bad@1",
            AppliesTo::Whole,
            vec![Capability::Raster],
            Rung::Rich,
            false,
        ))
        .unwrap_err();
    assert_eq!(rich_err, RegistryError::FallbackIsRich(fref("fx/bad@1")));

    let empty_parts_err = reg
        .register(make_def(
            "fx/noparts@1",
            AppliesTo::Parts(BTreeSet::new()),
            vec![Capability::Raster],
            Rung::Static,
            false,
        ))
        .unwrap_err();
    assert_eq!(
        empty_parts_err,
        RegistryError::NoParts(fref("fx/noparts@1"))
    );

    reg.register(make_def(
        "fx/glow@1",
        AppliesTo::Whole,
        vec![Capability::Raster],
        Rung::Static,
        false,
    ))
    .unwrap();

    let dup_err = reg
        .register(make_def(
            "fx/glow@1",
            AppliesTo::Whole,
            vec![Capability::Animation],
            Rung::Glyph,
            true,
        ))
        .unwrap_err();
    assert_eq!(dup_err, RegistryError::Duplicate(fref("fx/glow@1")));
}

#[test]
fn tier_max_chain_bounds_reject_oversized_chains_outright() {
    assert_eq!(Tier::Tier1.max_chain(), 8);
    assert_eq!(Tier::Tier2.max_chain(), 4);
    assert_eq!(Tier::Tier3.max_chain(), 0);

    let reg = FilterRegistry::new();
    let one = vec![fref("fx/a@1")];
    let five = vec![
        fref("fx/a@1"),
        fref("fx/b@1"),
        fref("fx/c@1"),
        fref("fx/d@1"),
        fref("fx/e@1"),
    ];

    let tier3 = ClientCaps {
        tier: Tier::Tier3,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&[], Target::Whole, &tier3),
        Composition::Applies(Vec::new())
    );
    assert_eq!(
        reg.compose(&one, Target::Whole, &tier3),
        Composition::TooLong { len: 1, max: 0 }
    );

    let tier2 = ClientCaps {
        tier: Tier::Tier2,
        has: BTreeSet::new(),
    };
    assert_eq!(
        reg.compose(&five, Target::Whole, &tier2),
        Composition::TooLong { len: 5, max: 4 }
    );
}

#[test]
fn compose_applies_in_chain_order_when_tier_target_and_caps_match() {
    let mut reg = FilterRegistry::new();
    reg.register(make_def(
        "fx/tint@1",
        AppliesTo::Whole,
        vec![Capability::Raster, Capability::MinTier(Tier::Tier2)],
        Rung::Static,
        false,
    ))
    .unwrap();
    reg.register(make_def(
        "fx/shader@1",
        AppliesTo::Whole,
        vec![Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1)],
        Rung::Tileset,
        false,
    ))
    .unwrap();

    let client = ClientCaps {
        tier: Tier::Tier1,
        has: [
            Capability::Raster,
            Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1),
        ]
        .into_iter()
        .collect(),
    };
    let chain = [fref("fx/tint@1"), fref("fx/shader@1")];

    match reg.compose(&chain, Target::Whole, &client) {
        Composition::Applies(defs) => {
            assert_eq!(defs.len(), 2);
            assert_eq!(defs[0].reference, fref("fx/tint@1"));
            assert_eq!(defs[1].reference, fref("fx/shader@1"));
        }
        other => assert!(
            matches!(other, Composition::Applies(_)),
            "expected Composition::Applies, got {other:?}"
        ),
    }
}

#[test]
fn compose_falls_to_poorest_rung_across_unknown_wrong_target_and_missing_caps() {
    let mut reg = FilterRegistry::new();
    let mut head_only = BTreeSet::new();
    head_only.insert(part("head"));

    reg.register(make_def(
        "fx/hat@1",
        AppliesTo::Parts(head_only),
        vec![Capability::Raster],
        Rung::Tileset,
        false,
    ))
    .unwrap();
    reg.register(make_def(
        "fx/gpu@1",
        AppliesTo::Whole,
        vec![Capability::GpuFragment],
        Rung::Glyph,
        false,
    ))
    .unwrap();

    let client = ClientCaps {
        tier: Tier::Tier1,
        has: [Capability::Raster].into_iter().collect(),
    };
    let chain = [fref("fx/unknown@1"), fref("fx/hat@1"), fref("fx/gpu@1")];

    assert_eq!(
        reg.compose(&chain, Target::Whole, &client),
        Composition::Falls {
            to: Rung::Glyph,
            issues: vec![
                FilterIssue::Unknown(fref("fx/unknown@1")),
                FilterIssue::WrongTarget(fref("fx/hat@1")),
                FilterIssue::Missing(fref("fx/gpu@1"), vec![Capability::GpuFragment]),
            ],
        }
    );
}

#[test]
fn part_scoped_filter_isolates_declared_parts_from_undeclared_parts() {
    let mut reg = FilterRegistry::new();
    let head = part("head");
    let torso = part("torso");
    let mut parts = BTreeSet::new();
    parts.insert(head.clone());

    reg.register(make_def(
        "fx/visor@1",
        AppliesTo::Parts(parts),
        vec![Capability::Raster],
        Rung::Static,
        false,
    ))
    .unwrap();

    let client = ClientCaps {
        tier: Tier::Tier2,
        has: [Capability::Raster].into_iter().collect(),
    };
    let chain = [fref("fx/visor@1")];

    assert!(matches!(
        reg.compose(&chain, Target::Part(&head), &client),
        Composition::Applies(ref defs) if defs.len() == 1
    ));
    assert_eq!(
        reg.compose(&chain, Target::Part(&torso), &client),
        Composition::Falls {
            to: Rung::Static,
            issues: vec![FilterIssue::WrongTarget(fref("fx/visor@1"))],
        }
    );
    assert_eq!(
        reg.compose(&chain, Target::Whole, &client),
        Composition::Falls {
            to: Rung::Static,
            issues: vec![FilterIssue::WrongTarget(fref("fx/visor@1"))],
        }
    );
}

#[test]
fn facts_bridge_preserves_disguise_and_shader_metadata_and_capability_display() {
    let mut reg = FilterRegistry::new();
    reg.register(make_def(
        "fx/cloak@1",
        AppliesTo::Whole,
        vec![
            Capability::Raster,
            Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1),
        ],
        Rung::Glyph,
        true,
    ))
    .unwrap();

    assert_eq!(
        reg.facts(&fref("fx/cloak@1")),
        Some(FilterFacts {
            filter: fref("fx/cloak@1"),
            disguise: true,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        })
    );
    assert_eq!(reg.facts(&fref("fx/missing@1")), None);

    assert_eq!(Capability::Raster.to_string(), "raster");
    assert_eq!(Capability::GpuFragment.to_string(), "gpu-fragment");
    assert_eq!(Capability::Animation.to_string(), "animation");
    assert_eq!(
        Capability::BlendMode("multiply".to_owned()).to_string(),
        "blend-mode:multiply"
    );
    assert!(
        Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1)
            .to_string()
            .starts_with("shader:")
    );
}
