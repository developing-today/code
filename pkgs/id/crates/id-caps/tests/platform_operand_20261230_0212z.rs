//! Integration tests for `id_caps::platform_operand` specialization ordering,
//! degradation invariants, `Fallback::Refuse` aggregation, and Embed vs.
//! Integrate isolation (Refs #22891).

use std::collections::BTreeSet;

use id_caps::composition_purity::{self, CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, RequiredAbsent, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| String::from(*n)).collect()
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
        platform: String::from(name),
        identity: ProviderIdentity([9; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| String::from(*c)).collect(),
        offered_capabilities: offered.iter().map(|c| String::from(*c)).collect(),
        reserved_extensions: Vec::new(),
    }
}

#[test]
fn multiple_backed_specializations_integrate_in_declared_order() {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let platform = make_platform(
        "desktop-gl",
        &["canvas", "audio", "accelerator"],
        &["canvas.draw", "audio.cue", "gpu.compute"],
    );
    let specs = [
        OptionalSpecialization {
            component: String::from("canvas"),
            profile: make_profile(&["canvas.draw"], &[]),
            fallback: Fallback::Unspecialized,
        },
        OptionalSpecialization {
            component: String::from("audio"),
            profile: make_profile(&["audio.cue"], &[]),
            fallback: Fallback::Refuse,
        },
    ];

    let composed = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &specs,
        &platform,
        &PROVIDER_REGISTRY,
    );
    assert!(composed.is_ok());
    if let Ok(result) = composed {
        assert_eq!(
            result.integrated,
            vec![String::from("canvas"), String::from("audio")]
        );
        assert!(result.degraded.is_empty());
        if let Some(unified) = result.outcome.unified {
            assert!(unified.pure.contains("canvas.draw"));
            assert!(unified.pure.contains("audio.cue"));
            assert!(unified.is_pure());
        }
    }
}

#[test]
fn mixed_degradation_preserves_plain_outcome_and_reports_exact_absence_reasons() {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let platform = make_platform("headless-cli", &["stills"], &["stills.encode"]);
    let specs = [
        OptionalSpecialization {
            component: String::from("accelerator"),
            profile: make_profile(&[], &["gpu.compute"]),
            fallback: Fallback::Unspecialized,
        },
        OptionalSpecialization {
            component: String::from("stills"),
            profile: make_profile(&["stills.encode", "stills.raw"], &[]),
            fallback: Fallback::Unspecialized,
        },
    ];

    let composed = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &specs,
        &platform,
        &PROVIDER_REGISTRY,
    );
    assert!(composed.is_ok());
    if let Ok(result) = composed {
        assert!(result.integrated.is_empty());
        assert_eq!(
            result.degraded,
            vec![
                Degraded {
                    component: String::from("accelerator"),
                    why: Absence::MissingComponent,
                },
                Degraded {
                    component: String::from("stills"),
                    why: Absence::MissingCapabilities(vec![String::from("stills.raw")]),
                },
            ]
        );
        let plain = composition_purity::evaluate(
            CompositionMode::Integrate,
            &parent,
            &child,
            &PROVIDER_REGISTRY,
        );
        assert_eq!(result.outcome, plain);
    }
}

#[test]
fn fallback_refuse_collects_all_missing_required_specializations_and_formats_display() {
    let parent = make_profile(&[], &[]);
    let child = make_profile(&["Screen"], &[]);
    let platform = make_platform("minimal-wasm", &["audio"], &[]);
    let specs = [
        OptionalSpecialization {
            component: String::from("accelerator"),
            profile: make_profile(&[], &["gpu.compute"]),
            fallback: Fallback::Refuse,
        },
        OptionalSpecialization {
            component: String::from("audio"),
            profile: make_profile(&["audio.cue"], &[]),
            fallback: Fallback::Refuse,
        },
    ];

    let err = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &specs,
        &platform,
        &PROVIDER_REGISTRY,
    );
    assert_eq!(
        err,
        Err(RequiredAbsent {
            platform: String::from("minimal-wasm"),
            missing: vec![
                Degraded {
                    component: String::from("accelerator"),
                    why: Absence::MissingComponent,
                },
                Degraded {
                    component: String::from("audio"),
                    why: Absence::MissingCapabilities(vec![String::from("audio.cue")]),
                },
            ],
        })
    );
    if let Err(required) = err {
        assert_eq!(
            required.to_string(),
            "platform minimal-wasm lacks required specialization accelerator, audio"
        );
    }
}

#[test]
fn embed_mode_isolates_impure_specialization_to_child_sandbox() {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let platform = make_platform("gpu-host", &["accelerator"], &["gpu.compute"]);
    let specs = [OptionalSpecialization {
        component: String::from("accelerator"),
        profile: make_profile(&[], &["gpu.compute"]),
        fallback: Fallback::Refuse,
    }];

    let embedded = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &specs,
        &platform,
        &PROVIDER_REGISTRY,
    );
    assert!(embedded.is_ok());
    if let Ok(result) = embedded {
        assert_eq!(result.integrated, vec![String::from("accelerator")]);
        assert_eq!(result.outcome.parent_effective, parent);
        assert!(
            result
                .outcome
                .child_effective
                .impure
                .contains("gpu.compute")
        );
        assert!(result.outcome.unified.is_none());
    }
}
