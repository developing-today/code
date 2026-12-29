#![forbid(unsafe_code)]
//! Contract tests for `id_caps::platform_operand` (IDEA-0526, Refs #22891).
//!
//! Documents and verifies the platform-operand composition algebra (`evaluate_on_platform`,
//! `OptionalSpecialization`, `Fallback`, `Absence`, `Degraded`, `RequiredAbsent`, and
//! `PlatformComposition`) against `WANTS_PROTOCOL.md` drift audit requirements (Refs #20792,
//! Refs #20785, Refs #28216).

use std::collections::BTreeSet;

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

fn accelerator_spec(fallback: Fallback) -> OptionalSpecialization {
    OptionalSpecialization {
        component: "accelerator".to_owned(),
        profile: make_profile(&[], &["gpu.compute"]),
        fallback,
    }
}

fn canvas_spec(fallback: Fallback) -> OptionalSpecialization {
    OptionalSpecialization {
        component: "canvas".to_owned(),
        profile: make_profile(&["canvas.draw"], &[]),
        fallback,
    }
}

#[test]
fn backed_specialization_integrates_into_unified_profile_and_propagates_impurity()
-> Result<(), String> {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let desk = make_platform("desk", &["accelerator"], &["gpu.compute"]);

    let composed = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &[accelerator_spec(Fallback::Unspecialized)],
        &desk,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| format!("expected backed specialization to succeed, got: {err}"))?;

    if composed.integrated != vec!["accelerator".to_owned()] {
        return Err(format!(
            "expected integrated=[\"accelerator\"], got {:?}",
            composed.integrated
        ));
    }
    if !composed.degraded.is_empty() {
        return Err(format!(
            "expected no degraded entries, got {:?}",
            composed.degraded
        ));
    }
    let unified = composed
        .outcome
        .unified
        .ok_or_else(|| "expected unified profile under Integrate mode".to_owned())?;
    if !unified.pure.contains("layout.self") || !unified.pure.contains("Screen") {
        return Err(format!(
            "unified profile missing base pure caps: {:?}",
            unified.pure
        ));
    }
    if !unified.impure.contains("gpu.compute") {
        return Err(format!(
            "unified profile missing integrated impure cap gpu.compute: {:?}",
            unified.impure
        ));
    }
    if unified.is_pure() {
        return Err("expected impure specialization to make unified integration impure".to_owned());
    }
    Ok(())
}

#[test]
fn embed_mode_isolates_backed_specializations_inside_child_sandbox() -> Result<(), String> {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let desk = make_platform(
        "desk",
        &["canvas", "accelerator"],
        &["canvas.draw", "gpu.compute"],
    );

    let composed = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &[
            canvas_spec(Fallback::Unspecialized),
            accelerator_spec(Fallback::Unspecialized),
        ],
        &desk,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| format!("expected Embed composition to succeed, got: {err}"))?;

    if !composed.outcome.is_isolated() {
        return Err("expected Embed composition outcome to remain isolated".to_owned());
    }
    if composed.outcome.parent_effective != parent {
        return Err(format!(
            "expected parent_effective to remain unchanged, got {:?}",
            composed.outcome.parent_effective
        ));
    }
    if !composed
        .outcome
        .child_effective
        .pure
        .contains("canvas.draw")
    {
        return Err("expected child_effective.pure to contain canvas.draw".to_owned());
    }
    if !composed
        .outcome
        .child_effective
        .impure
        .contains("gpu.compute")
    {
        return Err("expected child_effective.impure to contain gpu.compute".to_owned());
    }
    if composed.outcome.unified.is_some() {
        return Err("expected no unified profile under Embed mode".to_owned());
    }
    Ok(())
}

#[test]
fn missing_component_with_unspecialized_fallback_matches_plain_evaluation() -> Result<(), String> {
    let parent = make_profile(&["layout.self"], &[]);
    let child = make_profile(&["Screen"], &[]);
    let bare = make_platform("bare", &["tls"], &["gpu.compute"]);

    let composed = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &[accelerator_spec(Fallback::Unspecialized)],
        &bare,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| format!("expected Unspecialized fallback to degrade, got: {err}"))?;

    if !composed.integrated.is_empty() {
        return Err(format!(
            "expected no integrated specializations, got {:?}",
            composed.integrated
        ));
    }
    let expected_degraded = vec![Degraded {
        component: "accelerator".to_owned(),
        why: Absence::MissingComponent,
    }];
    if composed.degraded != expected_degraded {
        return Err(format!(
            "expected degraded={expected_degraded:?}, got {:?}",
            composed.degraded
        ));
    }
    let plain = composition_purity::evaluate(
        CompositionMode::Integrate,
        &parent,
        &child,
        &PROVIDER_REGISTRY,
    );
    if composed.outcome != plain {
        return Err(format!(
            "expected degraded outcome to equal plain evaluate, got {:?} vs {:?}",
            composed.outcome, plain
        ));
    }
    Ok(())
}

#[test]
fn present_component_without_all_capabilities_degrades_with_missing_list() -> Result<(), String> {
    let stills = OptionalSpecialization {
        component: "stills".to_owned(),
        profile: make_profile(&["camera.read", "camera.raw"], &["storage.write"]),
        fallback: Fallback::Unspecialized,
    };
    let partial = make_platform("mobile", &["stills"], &["camera.read"]);

    let composed = evaluate_on_platform(
        CompositionMode::Embed,
        &make_profile(&[], &[]),
        &make_profile(&["Screen"], &[]),
        &[stills],
        &partial,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| format!("expected Unspecialized fallback to degrade, got: {err}"))?;

    if !composed.integrated.is_empty() {
        return Err(format!(
            "expected partially backed component not to integrate, got {:?}",
            composed.integrated
        ));
    }
    if composed.degraded.len() != 1 {
        return Err(format!(
            "expected 1 degraded entry, got {:?}",
            composed.degraded
        ));
    }
    let entry = &composed.degraded[0];
    if entry.component != "stills" {
        return Err(format!(
            "expected component \"stills\", got {}",
            entry.component
        ));
    }
    match &entry.why {
        Absence::MissingCapabilities(missing) => {
            if !missing.iter().any(|c| c == "camera.raw")
                || !missing.iter().any(|c| c == "storage.write")
            {
                return Err(format!(
                    "expected missing capabilities to include camera.raw and storage.write, got {missing:?}"
                ));
            }
            if missing.iter().any(|c| c == "camera.read") {
                return Err(format!(
                    "offered capability camera.read must not appear in missing list: {missing:?}"
                ));
            }
        }
        other => {
            return Err(format!(
                "expected Absence::MissingCapabilities, got {other:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn refuse_fallback_collects_all_missing_required_specializations_and_formats_error()
-> Result<(), String> {
    let optional_telemetry = OptionalSpecialization {
        component: "telemetry".to_owned(),
        profile: make_profile(&["metrics.emit"], &[]),
        fallback: Fallback::Unspecialized,
    };
    let edge = make_platform("edge-node", &["canvas"], &[]);

    let err: RequiredAbsent = match evaluate_on_platform(
        CompositionMode::Integrate,
        &make_profile(&[], &[]),
        &make_profile(&[], &[]),
        &[
            optional_telemetry,
            accelerator_spec(Fallback::Refuse),
            canvas_spec(Fallback::Refuse),
        ],
        &edge,
        &PROVIDER_REGISTRY,
    ) {
        Ok(composed) => {
            return Err(format!(
                "expected RequiredAbsent error, got Ok({composed:?})"
            ));
        }
        Err(refusal) => refusal,
    };

    if err.platform != "edge-node" {
        return Err(format!(
            "expected platform \"edge-node\", got {}",
            err.platform
        ));
    }
    let expected_missing = vec![
        Degraded {
            component: "accelerator".to_owned(),
            why: Absence::MissingComponent,
        },
        Degraded {
            component: "canvas".to_owned(),
            why: Absence::MissingCapabilities(vec!["canvas.draw".to_owned()]),
        },
    ];
    if err.missing != expected_missing {
        return Err(format!(
            "expected missing={expected_missing:?}, got {:?}",
            err.missing
        ));
    }
    let rendered = err.to_string();
    let expected_display = "platform edge-node lacks required specialization accelerator, canvas";
    if rendered != expected_display {
        return Err(format!(
            "expected Display \"{expected_display}\", got \"{rendered}\""
        ));
    }
    let as_std_error: &dyn std::error::Error = &err;
    if as_std_error.to_string() != expected_display {
        return Err("std::error::Error Display mismatch on RequiredAbsent".to_owned());
    }
    Ok(())
}

#[test]
fn mixed_specializations_preserve_input_order_and_only_fold_backed_profiles() -> Result<(), String>
{
    let stills = OptionalSpecialization {
        component: "stills".to_owned(),
        profile: make_profile(&["stills.capture"], &[]),
        fallback: Fallback::Unspecialized,
    };
    let audio = OptionalSpecialization {
        component: "audio".to_owned(),
        profile: make_profile(&[], &["audio.dsp"]),
        fallback: Fallback::Unspecialized,
    };
    let workstation = make_platform(
        "workstation",
        &["canvas", "accelerator", "audio"],
        &["canvas.draw", "gpu.compute"],
    );

    let composed = evaluate_on_platform(
        CompositionMode::Embed,
        &make_profile(&["layout.self"], &[]),
        &make_profile(&["Screen"], &[]),
        &[
            canvas_spec(Fallback::Unspecialized),
            stills,
            accelerator_spec(Fallback::Unspecialized),
            audio,
        ],
        &workstation,
        &PROVIDER_REGISTRY,
    )
    .map_err(|err| format!("expected mixed Unspecialized composition to succeed, got: {err}"))?;

    let expected_integrated = vec!["canvas".to_owned(), "accelerator".to_owned()];
    if composed.integrated != expected_integrated {
        return Err(format!(
            "expected integrated={expected_integrated:?}, got {:?}",
            composed.integrated
        ));
    }
    let expected_degraded = vec![
        Degraded {
            component: "stills".to_owned(),
            why: Absence::MissingComponent,
        },
        Degraded {
            component: "audio".to_owned(),
            why: Absence::MissingCapabilities(vec!["audio.dsp".to_owned()]),
        },
    ];
    if composed.degraded != expected_degraded {
        return Err(format!(
            "expected degraded={expected_degraded:?}, got {:?}",
            composed.degraded
        ));
    }
    let child_eff = &composed.outcome.child_effective;
    if !child_eff.pure.contains("canvas.draw") || !child_eff.impure.contains("gpu.compute") {
        return Err(format!(
            "expected backed specialization caps in child_effective: {child_eff:?}"
        ));
    }
    if child_eff.pure.contains("stills.capture") || child_eff.impure.contains("audio.dsp") {
        return Err(format!(
            "degraded specialization caps leaked into child_effective: {child_eff:?}"
        ));
    }
    Ok(())
}
