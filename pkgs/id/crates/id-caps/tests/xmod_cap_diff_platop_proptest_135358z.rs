//! Cross-module property-based tests for `cap_diff` x `platform_operand`.
//!
//! Covers:
//! - Subsumption partial-order laws (reflexivity, bottom `cap.none`, layout ladder
//!   transitivity, `net.host.<name> <= net.out` sanitization, and `unknown` isolation).
//! - `maximal_classes` idempotence, anti-chain invariant, and coverage equivalence.
//! - Attenuation and optional-capability exclusion silence under `cap_diff::compare`.
//! - Mode-preserving `evaluate_on_platform` integration, degradation attenuation under
//!   `Fallback::Unspecialized`, and fail-closed `RequiredAbsent` under `Fallback::Refuse`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_APP_IPC, CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_SCREEN,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN, CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{Absence, Fallback, OptionalSpecialization, evaluate_on_platform};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

const KNOWN_CLASSES: &[&str] = &[
    CLASS_NONE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_DEVICE_KEYBOARD,
    CLASS_DEVICE_SCREEN,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    CLASS_APP_IPC,
    CLASS_WORLD_RECORDS,
    CLASS_WORLD_SCHEDULE,
    CLASS_UNKNOWN,
];

const SAMPLE_CAPS: &[&str] = &[
    "time.now",
    "time.tick",
    "random.u64",
    "players",
    "players.list",
    "chat.say",
    "chat.history",
    "records.read",
    "schedule.at",
    "schedule.cancel",
    "world.info",
];

fn arb_class_subset() -> impl Strategy<Value = BTreeSet<&'static str>> {
    proptest::collection::btree_set(proptest::sample::select(KNOWN_CLASSES), 0..=10)
}

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    proptest::collection::btree_set(
        proptest::sample::select(SAMPLE_CAPS).prop_map(str::to_owned),
        0..=8,
    )
}

fn make_platform(components: Vec<String>, offered: Vec<String>) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "proptest-platform".to_owned(),
        identity: ProviderIdentity([7u8; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components,
        offered_capabilities: offered,
        reserved_extensions: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_subsumes_reflexive_bottom_and_unknown_isolation(
        c in proptest::sample::select(KNOWN_CLASSES),
    ) {
        prop_assert!(subsumes(c, c));
        prop_assert!(subsumes(c, CLASS_NONE));
        if c != CLASS_UNKNOWN && c != CLASS_NONE {
            prop_assert!(!subsumes(CLASS_UNKNOWN, c));
            prop_assert!(!subsumes(c, CLASS_UNKNOWN));
        }
    }

    #[test]
    fn prop_net_host_subsumption_enforces_sanitization(
        host in "[a-z0-9.-]{1,24}",
        bad_char in proptest::sample::select(&['*', ' ', '\t', '\n', '\r']),
    ) {
        let valid_class = format!("net.host.{host}");
        prop_assert!(subsumes(CLASS_NET_OUT, &valid_class));
        prop_assert!(!subsumes(&valid_class, CLASS_NET_OUT));

        let bad_class = format!("net.host.{host}{bad_char}x");
        prop_assert!(!subsumes(CLASS_NET_OUT, &bad_class));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
    }

    #[test]
    fn prop_maximal_classes_is_idempotent_antichain_and_coverage_equivalent(
        classes in arb_class_subset(),
    ) {
        let max1 = maximal_classes(&classes);
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(&max1, &max2);

        // Anti-chain: no two distinct elements in max1 subsume each other.
        for a in &max1 {
            for b in &max1 {
                if a != b {
                    prop_assert!(!subsumes(a, b));
                }
            }
        }

        // Coverage equivalence in both directions.
        prop_assert!(compare(&classes, &max1).is_silent());
        prop_assert!(compare(&max1, &classes).is_silent());
        for c in &classes {
            prop_assert!(covered_by(&max1, c));
        }
    }

    #[test]
    fn prop_attenuation_and_optional_exclusion_never_trigger_diff(
        declared in arb_cap_subset(),
        optional in arb_cap_subset(),
    ) {
        let empty_opt = BTreeSet::new();
        let baseline = message_set(&PROVIDER_REGISTRY, &declared, &empty_opt);
        let with_optional = message_set(&PROVIDER_REGISTRY, &declared, &optional);

        // Marking any declared capabilities optional can only narrow or preserve the message set.
        let diff = compare(&baseline, &with_optional);
        prop_assert!(diff.is_silent());
        prop_assert!(!diff.triggers());
        prop_assert_eq!(diff.len(), 0);
        prop_assert!(!with_optional.contains(CLASS_NONE));
    }

    #[test]
    fn prop_embed_mode_platform_specialization_never_widens_parent_disclosure(
        parent_caps in arb_cap_subset(),
        child_caps in arb_cap_subset(),
        spec_caps in arb_cap_subset(),
        provide_component in any::<bool>(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let spec_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &spec_caps);

        let components = if provide_component {
            vec!["canvas".to_owned()]
        } else {
            Vec::new()
        };
        let offered: Vec<String> = SAMPLE_CAPS.iter().map(|s| (*s).to_owned()).collect();
        let decl = make_platform(components, offered);

        let specs = vec![OptionalSpecialization {
            component: "canvas".to_owned(),
            profile: spec_profile,
            fallback: Fallback::Unspecialized,
        }];

        let comp = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        )
        .expect("Unspecialized fallback never refuses");

        let parent_baseline = parent.message_set(&PROVIDER_REGISTRY, &BTreeSet::new());
        let parent_diff = compare(&parent_baseline, &comp.outcome.parent_disclosure);
        prop_assert!(parent_diff.is_silent());
        prop_assert_eq!(&comp.outcome.parent_effective, &parent);
        prop_assert!(comp.outcome.unified.is_none());
        prop_assert!(!comp.outcome.allow_direct_ipc);

        if provide_component {
            prop_assert_eq!(comp.integrated, vec!["canvas".to_owned()]);
            prop_assert!(comp.degraded.is_empty());
        } else {
            prop_assert!(comp.integrated.is_empty());
            prop_assert_eq!(comp.degraded.len(), 1);
            prop_assert_eq!(&comp.degraded[0].why, &Absence::MissingComponent);
        }
    }

    #[test]
    fn prop_degradation_attenuates_disclosure_and_refuse_fails_closed(
        parent_caps in arb_cap_subset(),
        child_caps in arb_cap_subset(),
        spec_caps in proptest::collection::btree_set(
            proptest::sample::select(SAMPLE_CAPS).prop_map(str::to_owned),
            1..=5,
        ),
        mode_is_integrate in any::<bool>(),
    ) {
        let mode = if mode_is_integrate {
            CompositionMode::Integrate
        } else {
            CompositionMode::Embed
        };
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let spec_profile = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &spec_caps);

        let all_offered: Vec<String> = SAMPLE_CAPS.iter().map(|s| (*s).to_owned()).collect();
        let backed_decl = make_platform(vec!["accel".to_owned()], all_offered);
        let empty_decl = make_platform(vec!["accel".to_owned()], Vec::new());

        let unspec = vec![OptionalSpecialization {
            component: "accel".to_owned(),
            profile: spec_profile.clone(),
            fallback: Fallback::Unspecialized,
        }];
        let backed = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &unspec,
            &backed_decl,
            &PROVIDER_REGISTRY,
        )
        .expect("backed platform succeeds");
        let degraded = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &unspec,
            &empty_decl,
            &PROVIDER_REGISTRY,
        )
        .expect("Unspecialized fallback degrades cleanly");

        // Degradation never introduces new disclosure classes beyond the backed composition.
        prop_assert!(compare(&backed.outcome.child_disclosure, &degraded.outcome.child_disclosure).is_silent());
        if let (Some(b_uni), Some(d_uni)) = (
            &backed.outcome.unified_disclosure,
            &degraded.outcome.unified_disclosure,
        ) {
            prop_assert!(compare(b_uni, d_uni).is_silent());
        }
        prop_assert_eq!(degraded.degraded.len(), 1);
        match &degraded.degraded[0].why {
            Absence::MissingCapabilities(missing) => {
                prop_assert_eq!(missing.len(), spec_caps.len());
            }
            Absence::MissingComponent => prop_assert!(false, "expected MissingCapabilities"),
        }

        // Same absence with Fallback::Refuse must fail closed with RequiredAbsent.
        let required = vec![OptionalSpecialization {
            component: "accel".to_owned(),
            profile: spec_profile,
            fallback: Fallback::Refuse,
        }];
        let err = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &required,
            &empty_decl,
            &PROVIDER_REGISTRY,
        )
        .expect_err("Refuse fallback must fail closed when capabilities are absent");
        prop_assert_eq!(&err.platform, "proptest-platform");
        prop_assert_eq!(err.missing.len(), 1);
        prop_assert_eq!(&err.missing[0].component, "accel");
        let rendered = err.to_string();
        prop_assert!(rendered.contains("proptest-platform"));
        prop_assert!(rendered.contains("accel"));
    }
}

#[test]
fn uncomputable_diff_and_ladder_transitivity_hold() {
    let diff = uncomputable_diff();
    assert!(diff.triggers());
    assert!(!diff.is_silent());
    assert!(diff.has_unknown());
    assert_eq!(diff.len(), 1);

    // 4-tier layout ladder transitivity & asymmetry.
    assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
    assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));
    assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
    assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
    assert!(subsumes(
        CLASS_DEVICE_MICROPHONE_CAPTURE,
        CLASS_DEVICE_MICROPHONE
    ));
    assert!(!subsumes(
        CLASS_DEVICE_MICROPHONE,
        CLASS_DEVICE_MICROPHONE_CAPTURE
    ));
}


// ---- fix-forward r11 content-compare union (published/id-caps-cap-diff-platop-proptest-20261225-135358z-v2) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

use id_caps::cap_diff::{compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff};

use id_caps::cap_diff::{compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff};

#[test]
fn uncomputable_diff_and_ladder_transitivity_hold_cc11() {
    let diff = uncomputable_diff();
    assert!(diff.triggers());
    assert!(!diff.is_silent());
    assert!(diff.has_unknown());
    assert_eq!(diff.len(), 1);

    // 4-tier layout ladder transitivity & asymmetry.
    assert!(subsumes(CLASS_LAYOUT_PAGES, CLASS_LAYOUT_PAGE));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
    assert!(!subsumes(CLASS_LAYOUT_PAGE, CLASS_LAYOUT_BACKGROUND));
    assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
    assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
    assert!(subsumes(CLASS_DEVICE_MICROPHONE_CAPTURE, CLASS_DEVICE_MICROPHONE));
    assert!(!subsumes(CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE));
}
