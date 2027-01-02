//! Offline-replay defensive verification tests for `id_bevy_presenter::provider`.
//!
//! Locks capability-ceiling enforcement, wildcard and legacy `speech.synthesize`
//! revocation semantics, deterministic grant replay, strict label/name rejection,
//! and v1 device manifest round-tripping (`Refs #13705`, `Refs #5781`).

use std::collections::BTreeSet;
use std::error::Error;

use id_bevy_presenter::provider::{Surface, SurfaceGrants, device_manifest};
use id_caps::cap_class::{CLASS_DEVICE_KEYBOARD, CLASS_DEVICE_SCREEN, CLASS_DEVICE_SPEAKER};
use id_caps::world_caps::{CapLedger, DEVICE_MANIFEST_VERSION, DeviceManifest, PROVIDER_REGISTRY};

type TestResult = Result<(), Box<dyn Error>>;

fn set_of(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn vec_of(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

#[test]
fn offline_replay_from_ledger_is_deterministic_across_repeated_evaluations() {
    let ledger = CapLedger::new(set_of(&["Screen", "Key"]), false);

    let first = SurfaceGrants::from_ledger(&ledger);
    let second = SurfaceGrants::from_ledger(&ledger);

    assert_eq!(first, second);
    assert!(first.allows(Surface::Render));
    assert!(first.allows(Surface::Input));
    assert!(!first.allows(Surface::AudioOut));
    assert_eq!(first.labels(), vec!["render", "input"]);
    assert_eq!(first.len(), 2);
    assert!(!first.is_full());
    assert_eq!(first.missing(), vec![Surface::AudioOut]);
    // Pure inspection must never record synthetic capability usage.
    assert!(ledger.usage().is_empty());
}

#[test]
fn offline_replay_from_granted_names_is_order_and_duplicate_invariant() -> TestResult {
    let ordered = SurfaceGrants::from_granted_names(&vec_of(&["Screen", "Key", "AudioOut"]))
        .map_err(|err| format!("{err:?}"))?;
    let reversed_with_dups = SurfaceGrants::from_granted_names(&vec_of(&[
        "AudioOut", "Key", "Screen", "AudioOut", "Screen",
    ]))
    .map_err(|err| format!("{err:?}"))?;

    assert_eq!(ordered, SurfaceGrants::all());
    assert_eq!(ordered, reversed_with_dups);
    assert_eq!(
        reversed_with_dups.labels(),
        vec!["render", "input", "audio_out"]
    );
    assert!(reversed_with_dups.is_full());
    assert!(reversed_with_dups.missing().is_empty());
    Ok(())
}

#[test]
fn offline_replay_wildcard_ceiling_exclusion_and_legacy_speech_coupling() {
    // Wildcard grants do not add AudioOut to the default world ceiling, yet
    // legacy speech.synthesize remains in the default ceiling and satisfies AudioOut.
    let mut ledger = CapLedger::new(set_of(&["*"]), false);
    assert!(!ledger.allowed().contains("AudioOut"));
    assert!(ledger.allowed().contains("speech.synthesize"));
    assert!(SurfaceGrants::from_ledger(&ledger).allows(Surface::AudioOut));

    // Removing only AudioOut (already absent) does not revoke AudioOut while
    // speech.synthesize stays in the ceiling.
    let mut without_audio = ledger.allowed().clone();
    without_audio.remove("AudioOut");
    ledger.set_allowed(without_audio);
    assert!(SurfaceGrants::from_ledger(&ledger).allows(Surface::AudioOut));

    // Revoking both AudioOut and speech.synthesize closes the legacy fallback
    // while preserving Render and Input.
    let mut without_both = ledger.allowed().clone();
    without_both.remove("AudioOut");
    without_both.remove("speech.synthesize");
    ledger.set_allowed(without_both);

    let grants = SurfaceGrants::from_ledger(&ledger);
    assert!(grants.allows(Surface::Render));
    assert!(grants.allows(Surface::Input));
    assert!(!grants.allows(Surface::AudioOut));
    assert_eq!(grants.missing(), vec![Surface::AudioOut]);
}

#[test]
fn offline_replay_explicit_audio_out_asymmetry_between_world_ledger_and_startup_config()
-> TestResult {
    // World ledger path: AudioOut is outside default ceiling and fails closed.
    let world_ledger = CapLedger::new(set_of(&["AudioOut"]), false);
    let from_world = SurfaceGrants::from_ledger(&world_ledger);
    assert!(from_world.is_empty());
    assert!(!from_world.allows(Surface::AudioOut));
    assert_eq!(from_world.missing(), Surface::ALL.to_vec());

    // Trusted local startup config path: explicit AudioOut widens only the local ceiling.
    let from_startup = SurfaceGrants::from_granted_names(&vec_of(&["AudioOut"]))
        .map_err(|err| format!("{err:?}"))?;
    assert!(from_startup.allows(Surface::AudioOut));
    assert!(!from_startup.allows(Surface::Render));
    assert!(!from_startup.allows(Surface::Input));
    assert_eq!(from_startup.len(), 1);
    assert_eq!(from_startup.labels(), vec!["audio_out"]);
    Ok(())
}

#[test]
fn offline_replay_ceiling_revocation_and_regrant_sequence_converges() {
    let mut ledger = CapLedger::new(set_of(&["Screen", "Key", "AudioOut"]), false);
    ledger.set_allowed(set_of(&["Screen", "Key", "AudioOut"]));
    assert_eq!(SurfaceGrants::from_ledger(&ledger), SurfaceGrants::all());

    // Step 1: tighten ceiling to Screen only.
    ledger.set_allowed(set_of(&["Screen"]));
    let after_step1 = SurfaceGrants::from_ledger(&ledger);
    assert_eq!(after_step1.labels(), vec!["render"]);
    assert_eq!(
        after_step1.missing(),
        vec![Surface::Input, Surface::AudioOut]
    );

    // Step 2: revoke entire ceiling -> empty grants.
    ledger.set_allowed(BTreeSet::new());
    let after_step2 = SurfaceGrants::from_ledger(&ledger);
    assert!(after_step2.is_empty());
    assert_eq!(after_step2.missing(), Surface::ALL.to_vec());

    // Step 3: restore Key and AudioOut ceiling -> matches fresh ledger at final state.
    ledger.set_allowed(set_of(&["Key", "AudioOut"]));
    let mut fresh = CapLedger::new(set_of(&["Screen", "Key", "AudioOut"]), false);
    fresh.set_allowed(set_of(&["Key", "AudioOut"]));
    assert_eq!(
        SurfaceGrants::from_ledger(&ledger),
        SurfaceGrants::from_ledger(&fresh)
    );
    assert_eq!(
        SurfaceGrants::from_ledger(&ledger).labels(),
        vec!["input", "audio_out"]
    );
}

#[test]
fn offline_replay_rejects_unknown_case_mismatched_and_whitespace_grant_names() {
    let rejected_inputs: [&[&str]; 8] = [
        &[""],
        &[" Screen"],
        &["Screen "],
        &["screen"],
        &["KEY"],
        &["audioout"],
        &["Screne"],
        &["Screen", "evil.provider"],
    ];

    for names in rejected_inputs {
        let result = SurfaceGrants::from_granted_names(&vec_of(names));
        assert!(
            result.is_err(),
            "expected grant names {names:?} to be rejected"
        );
    }
}

#[test]
fn offline_replay_surface_label_parsing_is_strict_and_case_sensitive() {
    for surface in Surface::ALL {
        assert_eq!(Surface::from_label(surface.label()), Some(surface));
    }

    let rejected = [
        "",
        "Render",
        "INPUT",
        "AUDIO_OUT",
        "audio-out",
        " render",
        "render ",
        "Screen",
        "Key",
        "AudioOut",
    ];
    for label in rejected {
        assert_eq!(
            Surface::from_label(label),
            None,
            "expected label {label:?} to fail strict parsing"
        );
    }
}

#[test]
fn offline_replay_device_manifest_json_round_trip_and_zero_engine_leakage() -> TestResult {
    for (width, height) in [(0_u32, 0_u32), (640, 480), (u32::MAX, u32::MAX)] {
        let manifest = device_manifest(width, height);
        let wire = manifest.to_json();
        assert_eq!(wire["manifest"]["v"], DEVICE_MANIFEST_VERSION);
        assert_eq!(wire["display"]["width"], width);
        assert_eq!(wire["display"]["height"], height);
        assert_eq!(wire["sensors"]["microphone"], false);
        assert_eq!(wire["sensors"]["camera"], false);
        assert!(wire["sensors"]["gnss"].is_null());
        assert!(!wire.to_string().to_lowercase().contains("bevy"));

        let decoded = DeviceManifest::from_json(&wire).map_err(|err| format!("{err:?}"))?;
        assert_eq!(decoded, manifest);
    }
    Ok(())
}

#[test]
fn offline_replay_provider_registry_class_bindings_remain_immutable() -> TestResult {
    let expected = [
        (Surface::Render, CLASS_DEVICE_SCREEN),
        (Surface::Input, CLASS_DEVICE_KEYBOARD),
        (Surface::AudioOut, CLASS_DEVICE_SPEAKER),
    ];
    for (surface, class) in expected {
        let manifest = PROVIDER_REGISTRY
            .get(surface.provider())
            .ok_or_else(|| format!("missing provider {} in registry", surface.provider()))?;
        assert_eq!(manifest.class, class);
    }

    let default_ceiling = PROVIDER_REGISTRY.default_ceiling_names();
    assert!(default_ceiling.contains("Screen"));
    assert!(default_ceiling.contains("Key"));
    assert!(!default_ceiling.contains("AudioOut"));
    Ok(())
}
