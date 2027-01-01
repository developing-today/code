//! Integration tests for `id_caps::platform_operand` (Refs #22891).

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, RequiredAbsent, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn make_profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: cap_set(pure),
        impure: cap_set(impure),
        certified: true,
    }
}

fn make_platform(name: &str, components: &[&str], offered: &[&str]) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: name.to_owned(),
        identity: ProviderIdentity([7; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
        offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
        reserved_extensions: Vec::new(),
    }
}

fn make_spec(
    component: &str,
    pure: &[&str],
    impure: &[&str],
    fallback: Fallback,
) -> OptionalSpecialization {
    OptionalSpecialization {
        component: component.to_owned(),
        profile: make_profile(pure, impure),
        fallback,
    }
}

#[test]
fn embed_keeps_parent_pure_while_folding_backed_specialization_into_child() {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let decl = make_platform("workstation", &["accelerator"], &["gpu.compute"]);
    let spec = make_spec(
        "accelerator",
        &[],
        &["gpu.compute"],
        Fallback::Unspecialized,
    );

    let res = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &[spec],
        &decl,
        &PROVIDER_REGISTRY,
    );
    assert!(res.is_ok());
    if let Ok(composed) = res {
        assert_eq!(composed.integrated, vec!["accelerator".to_owned()]);
        assert!(composed.degraded.is_empty());
        assert!(composed.outcome.is_isolated());
        assert!(!composed.outcome.is_unified());
        assert!(composed.outcome.unified.is_none());
        assert!(composed.outcome.parent_effective.impure.is_empty());
        assert!(
            composed
                .outcome
                .child_effective
                .impure
                .contains("gpu.compute")
        );
    }
}

#[test]
fn integrate_merges_backed_specializations_and_degrades_missing_ones_without_adding_caps() {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let decl = make_platform("portable", &["canvas", "stills"], &["canvas.draw"]);
    let specs = vec![
        make_spec("canvas", &["canvas.draw"], &[], Fallback::Unspecialized),
        make_spec(
            "accelerator",
            &[],
            &["gpu.compute"],
            Fallback::Unspecialized,
        ),
        make_spec("stills", &[], &["camera.capture"], Fallback::Unspecialized),
    ];

    let res = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &specs,
        &decl,
        &PROVIDER_REGISTRY,
    );
    assert!(res.is_ok());
    if let Ok(composed) = res {
        assert_eq!(composed.integrated, vec!["canvas".to_owned()]);
        assert_eq!(
            composed.degraded,
            vec![
                Degraded {
                    component: "accelerator".to_owned(),
                    why: Absence::MissingComponent,
                },
                Degraded {
                    component: "stills".to_owned(),
                    why: Absence::MissingCapabilities(vec!["camera.capture".to_owned()]),
                },
            ]
        );
        assert!(composed.outcome.is_unified());
        assert!(!composed.outcome.is_isolated());
        if let Some(unified) = composed.outcome.unified {
            assert!(unified.pure.contains("canvas.draw"));
            assert!(!unified.impure.contains("gpu.compute"));
            assert!(!unified.impure.contains("camera.capture"));
        }
    }
}

#[test]
fn refuse_fallback_collects_every_missing_required_specialization_and_formats_display() {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let decl = make_platform("headless", &["stills"], &[]);
    let specs = vec![
        make_spec("accelerator", &[], &["gpu.compute"], Fallback::Refuse),
        make_spec("canvas", &["canvas.draw"], &[], Fallback::Unspecialized),
        make_spec("stills", &[], &["camera.capture"], Fallback::Refuse),
    ];

    let err = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &specs,
        &decl,
        &PROVIDER_REGISTRY,
    );
    let expected = RequiredAbsent {
        platform: "headless".to_owned(),
        missing: vec![
            Degraded {
                component: "accelerator".to_owned(),
                why: Absence::MissingComponent,
            },
            Degraded {
                component: "stills".to_owned(),
                why: Absence::MissingCapabilities(vec!["camera.capture".to_owned()]),
            },
        ],
    };
    assert_eq!(err, Err(expected.clone()));
    assert_eq!(
        expected.to_string(),
        "platform headless lacks required specialization accelerator, stills"
    );
}
