//! Integration tests for `id_caps::platform_operand` (#22891): platform-aware
//! embed/integrate composition algebra, optional specialization matching,
//! graceful unspecialized degradation, and required-specialization refusal.

use std::collections::BTreeSet;

use anyhow::Result;
use id_caps::composition_purity::{self, CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, RequiredAbsent, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: cap_set(pure),
        impure: cap_set(impure),
        certified: true,
    }
}

fn declaration(platform: &str, components: &[&str], offered: &[&str]) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: platform.to_owned(),
        identity: ProviderIdentity([0x42; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
        offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
        reserved_extensions: Vec::new(),
    }
}

fn gpu_spec(fallback: Fallback) -> OptionalSpecialization {
    OptionalSpecialization {
        component: "gpu".to_owned(),
        profile: profile(&[], &["gpu.compute"]),
        fallback,
    }
}

fn canvas_spec(fallback: Fallback) -> OptionalSpecialization {
    OptionalSpecialization {
        component: "canvas".to_owned(),
        profile: profile(&["canvas.draw"], &[]),
        fallback,
    }
}

#[test]
fn integrate_and_embed_preserve_isolation_and_fold_backed_specializations() -> Result<()> {
    let parent = profile(&["layout.self"], &[]);
    let child = profile(&["Screen"], &[]);
    let full_host = declaration(
        "roc-desktop",
        &["gpu", "canvas"],
        &["gpu.compute", "canvas.draw"],
    );

    // Under Integrate, a backed impure specialization joins the unified profile.
    let integrated = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &[
            gpu_spec(Fallback::Unspecialized),
            canvas_spec(Fallback::Unspecialized),
        ],
        &full_host,
        &PROVIDER_REGISTRY,
    )?;
    assert_eq!(
        integrated.integrated,
        vec!["gpu".to_owned(), "canvas".to_owned()]
    );
    assert!(integrated.degraded.is_empty());
    let unified = integrated
        .outcome
        .unified
        .ok_or_else(|| anyhow::anyhow!("Integrate mode must yield a unified profile"))?;
    assert!(unified.impure.contains("gpu.compute"));
    assert!(unified.pure.contains("canvas.draw"));
    assert!(!unified.is_pure());

    // Under Embed, the specialization stays inside child_effective while parent_effective is untouched.
    let embedded = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &[canvas_spec(Fallback::Unspecialized)],
        &full_host,
        &PROVIDER_REGISTRY,
    )?;
    assert_eq!(embedded.integrated, vec!["canvas".to_owned()]);
    assert_eq!(embedded.outcome.parent_effective, parent);
    assert!(
        embedded
            .outcome
            .child_effective
            .pure
            .contains("canvas.draw")
    );
    assert!(embedded.outcome.is_isolated());
    Ok(())
}

#[test]
fn unspecialized_fallback_degrades_on_missing_component_or_missing_capability() -> Result<()> {
    let parent = profile(&["layout.self"], &[]);
    let child = profile(&["Screen"], &[]);

    // Host has "gpu" component but lacks "gpu.compute" capability, and lacks "canvas" entirely.
    let partial_host = declaration("roc-cli", &["gpu"], &[]);
    let composed = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &[
            gpu_spec(Fallback::Unspecialized),
            canvas_spec(Fallback::Unspecialized),
        ],
        &partial_host,
        &PROVIDER_REGISTRY,
    )?;

    assert!(composed.integrated.is_empty());
    assert_eq!(
        composed.degraded,
        vec![
            Degraded {
                component: "gpu".to_owned(),
                why: Absence::MissingCapabilities(vec!["gpu.compute".to_owned()]),
            },
            Degraded {
                component: "canvas".to_owned(),
                why: Absence::MissingComponent,
            },
        ]
    );

    let plain = composition_purity::evaluate(
        CompositionMode::Integrate,
        &parent,
        &child,
        &PROVIDER_REGISTRY,
    );
    assert_eq!(composed.outcome, plain);
    Ok(())
}

#[test]
fn refuse_fallback_fails_closed_and_lists_every_missing_required_specialization() -> Result<()> {
    let minimal_host = declaration("roc-headless", &["gpu"], &[]);
    let result = evaluate_on_platform(
        CompositionMode::Embed,
        &profile(&[], &[]),
        &profile(&[], &[]),
        &[gpu_spec(Fallback::Refuse), canvas_spec(Fallback::Refuse)],
        &minimal_host,
        &PROVIDER_REGISTRY,
    );

    match result {
        Err(RequiredAbsent { platform, missing }) => {
            assert_eq!(platform, "roc-headless");
            assert_eq!(missing.len(), 2);
            assert_eq!(missing[0].component, "gpu");
            assert_eq!(
                missing[0].why,
                Absence::MissingCapabilities(vec!["gpu.compute".to_owned()])
            );
            assert_eq!(missing[1].component, "canvas");
            assert_eq!(missing[1].why, Absence::MissingComponent);
            let formatted = RequiredAbsent { platform, missing }.to_string();
            assert_eq!(
                formatted,
                "platform roc-headless lacks required specialization gpu, canvas"
            );
        }
        Ok(other) => anyhow::bail!("expected RequiredAbsent refusal, got {other:?}"),
    }
    Ok(())
}
