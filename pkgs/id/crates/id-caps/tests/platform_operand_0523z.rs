//! Additive integration tests for `id_caps::platform_operand` (`IDEA-0526`, `#22891`)
//! covering specialization integration, graceful degradation, and required refusal.

use std::collections::BTreeSet;
use std::error::Error;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Degraded, Fallback, OptionalSpecialization, RequiredAbsent, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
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
        identity: ProviderIdentity([9; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
        offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
        reserved_extensions: Vec::new(),
    }
}

#[test]
fn unspecialized_fallback_integrates_backed_and_degrades_missing_cleanly()
-> Result<(), Box<dyn Error>> {
    let parent = make_profile(&["text.layout"], &[]);
    let child = make_profile(&["math.eval"], &[]);

    let canvas = OptionalSpecialization {
        component: "canvas".to_owned(),
        profile: make_profile(&["canvas.draw"], &[]),
        fallback: Fallback::Unspecialized,
    };
    let stills = OptionalSpecialization {
        component: "stills".to_owned(),
        profile: make_profile(&[], &["camera.capture"]),
        fallback: Fallback::Unspecialized,
    };
    let accel = OptionalSpecialization {
        component: "accelerator".to_owned(),
        profile: make_profile(&[], &["gpu.compute"]),
        fallback: Fallback::Unspecialized,
    };

    // Platform backs canvas fully, declares stills without camera.capture, and lacks accelerator.
    let decl = make_platform("web-lite", &["canvas", "stills"], &["canvas.draw"]);
    let comp = evaluate_on_platform(
        CompositionMode::Embed,
        &parent,
        &child,
        &[canvas, stills, accel],
        &decl,
        &PROVIDER_REGISTRY,
    )?;

    assert_eq!(comp.integrated, vec!["canvas".to_owned()]);
    assert_eq!(
        comp.degraded,
        vec![
            Degraded {
                component: "stills".to_owned(),
                why: Absence::MissingCapabilities(vec!["camera.capture".to_owned()]),
            },
            Degraded {
                component: "accelerator".to_owned(),
                why: Absence::MissingComponent,
            },
        ]
    );
    Ok(())
}

#[test]
fn refuse_fallback_collects_all_missing_required_specializations() {
    let parent = make_profile(&["ui.render"], &[]);
    let child = make_profile(&[], &[]);

    let req_gpu = OptionalSpecialization {
        component: "gpu".to_owned(),
        profile: make_profile(&[], &["gpu.compute"]),
        fallback: Fallback::Refuse,
    };
    let req_audio = OptionalSpecialization {
        component: "audio".to_owned(),
        profile: make_profile(&[], &["audio.dsp"]),
        fallback: Fallback::Refuse,
    };
    let opt_canvas = OptionalSpecialization {
        component: "canvas".to_owned(),
        profile: make_profile(&["canvas.draw"], &[]),
        fallback: Fallback::Unspecialized,
    };

    let decl = make_platform("headless-cli", &["audio"], &[]);
    let err = evaluate_on_platform(
        CompositionMode::Integrate,
        &parent,
        &child,
        &[req_gpu, opt_canvas, req_audio],
        &decl,
        &PROVIDER_REGISTRY,
    );

    assert_eq!(
        err,
        Err(RequiredAbsent {
            platform: "headless-cli".to_owned(),
            missing: vec![
                Degraded {
                    component: "gpu".to_owned(),
                    why: Absence::MissingComponent,
                },
                Degraded {
                    component: "audio".to_owned(),
                    why: Absence::MissingCapabilities(vec!["audio.dsp".to_owned()]),
                },
            ],
        })
    );

    if let Err(refusal) = err {
        let rendered = format!("{refusal}");
        assert!(rendered.contains("headless-cli"));
        assert!(rendered.contains("gpu"));
        assert!(rendered.contains("audio"));
    }
}
