//! Integration tests for `id_caps::platform_operand` (IDEA-0526, Refs #22891).

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, RequiredAbsent, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: set(pure),
        impure: set(impure),
        certified: true,
    }
}

fn platform(name: &str, components: &[&str], offered: &[&str]) -> PlatformDeclaration {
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

fn accelerator(fallback: Fallback) -> OptionalSpecialization {
    OptionalSpecialization {
        component: "accelerator".to_owned(),
        profile: profile(&[], &["gpu.compute"]),
        fallback,
    }
}

fn canvas(fallback: Fallback) -> OptionalSpecialization {
    OptionalSpecialization {
        component: "canvas".to_owned(),
        profile: profile(&["canvas.draw"], &[]),
        fallback,
    }
}

#[test]
fn embed_keeps_parent_pure_while_integrate_unifies_backed_specialization()
-> Result<(), Box<dyn Error>> {
    let parent = profile(&["layout.self"], &[]);
    let child = profile(&["Screen"], &[]);
    let desk = platform(
        "desktop",
        &["accelerator", "canvas"],
        &["gpu.compute", "canvas.draw"],
    );
    let specs = [
        accelerator(Fallback::Unspecialized),
        canvas(Fallback::Unspecialized),
    ];

    // Under Embed, backed specializations join the child's sandbox; parent stays isolated.
    let embedded = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &specs,
        &desk,
        &PROVIDER_REGISTRY,
    )?;
    assert_eq!(
        embedded.integrated,
        vec!["accelerator".to_owned(), "canvas".to_owned()]
    );
    assert!(embedded.degraded.is_empty());
    assert_eq!(embedded.outcome.unified, None);
    assert!(!embedded.outcome.allow_direct_ipc);
    assert!(embedded.outcome.parent_effective.impure.is_empty());
    assert!(
        embedded
            .outcome
            .child_effective
            .impure
            .contains("gpu.compute")
    );
    assert!(
        embedded
            .outcome
            .child_effective
            .pure
            .contains("canvas.draw")
    );

    // Under Integrate, backed specializations join the unified profile.
    let integrated = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &specs,
        &desk,
        &PROVIDER_REGISTRY,
    )?;
    assert_eq!(
        integrated.integrated,
        vec!["accelerator".to_owned(), "canvas".to_owned()]
    );
    assert!(integrated.outcome.allow_direct_ipc);
    let unified = integrated.outcome.unified.as_ref();
    assert!(unified.is_some());
    if let Some(u) = unified {
        assert!(u.impure.contains("gpu.compute"));
        assert!(u.pure.contains("canvas.draw"));
        assert!(u.pure.contains("layout.self"));
    }
    Ok(())
}

#[test]
fn unspecialized_fallback_degrades_missing_component_and_missing_capabilities()
-> Result<(), Box<dyn Error>> {
    let parent = profile(&["layout.self"], &[]);
    let child = profile(&["Screen"], &[]);
    // Platform provides "accelerator" component, but omits "gpu.compute"; "canvas" is absent.
    let headless = platform("headless", &["accelerator"], &[]);
    let specs = [
        accelerator(Fallback::Unspecialized),
        canvas(Fallback::Unspecialized),
    ];

    let composed = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &specs,
        &headless,
        &PROVIDER_REGISTRY,
    )?;
    assert!(composed.integrated.is_empty());
    assert_eq!(
        composed.degraded,
        vec![
            Degraded {
                component: "accelerator".to_owned(),
                why: Absence::MissingCapabilities(vec!["gpu.compute".to_owned()]),
            },
            Degraded {
                component: "canvas".to_owned(),
                why: Absence::MissingComponent,
            },
        ]
    );
    if let Some(u) = composed.outcome.unified.as_ref() {
        assert!(u.impure.is_empty());
        assert!(!u.pure.contains("canvas.draw"));
    }
    Ok(())
}

#[test]
fn refuse_fallback_collects_all_missing_required_specializations_and_formats_display() {
    let parent = profile(&["layout.self"], &[]);
    let child = profile(&["Screen"], &[]);
    let minimal = platform("minimal-cli", &["accelerator"], &[]);
    let specs = [accelerator(Fallback::Refuse), canvas(Fallback::Refuse)];

    let err = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &specs,
        &minimal,
        &PROVIDER_REGISTRY,
    );
    assert_eq!(
        err,
        Err(RequiredAbsent {
            platform: "minimal-cli".to_owned(),
            missing: vec![
                Degraded {
                    component: "accelerator".to_owned(),
                    why: Absence::MissingCapabilities(vec!["gpu.compute".to_owned()]),
                },
                Degraded {
                    component: "canvas".to_owned(),
                    why: Absence::MissingComponent,
                },
            ],
        })
    );
    if let Err(required) = err {
        assert_eq!(
            required.to_string(),
            "platform minimal-cli lacks required specialization accelerator, canvas"
        );
    }
}
