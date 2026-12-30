//! Property-based tests for [`id_caps::platform_performance_fixture`] and
//! [`id_caps::cap_diff`].
//!
//! Additive cross-module audit suite (Run 182 / `225851z`) covering:
//! - `EcsWorkloadFixture` constructor bounds (`ZeroWork`, `WorkCountOverflow`),
//!   deterministic SHA-256 `digest()`, exact closed-form `run_batch()` checksum,
//!   and `measure_signed_evidence()` pre-flight input validation guards;
//! - `cap_diff::subsumes` partial-order laws and `net.host.<host>` rules;
//! - `maximal_classes` antichain, idempotence, and coverage preservation;
//! - `message_set` optional exclusion, `cap.none` stripping, and fail-closed
//!   `unknown` resolution;
//! - `compare` silence/monotonicity and `uncomputable_diff` fail-closed trigger.

use std::collections::BTreeSet;
use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::{SignedPlatformDeclaration, gemini_platform_declaration};
use id_caps::platform_performance_fixture::{
    EcsWorkloadFixture, GuestRuntimeProfile, HostProfile, PerformanceFixtureError,
};
use id_caps::world_caps::{CATALOG, PROVIDER_REGISTRY};
use proptest::prelude::*;

const CLASS_UNIVERSE: &[&str] = &[
    CLASS_NONE,
    CLASS_CHAT_READ,
    CLASS_CHAT_WRITE,
    CLASS_FS_SANDBOX,
    CLASS_FS_READ_ARBITRARY,
    CLASS_DEVICE_MICROPHONE,
    CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES,
    CLASS_LAYOUT_BACKGROUND,
    CLASS_NET_OUT,
    "net.host.example.com",
    CLASS_UNKNOWN,
];

fn arb_class() -> impl Strategy<Value = &'static str> {
    (0_usize..CLASS_UNIVERSE.len())
        .prop_map(|idx| CLASS_UNIVERSE.get(idx).copied().unwrap_or(CLASS_UNKNOWN))
}

fn arb_class_set() -> impl Strategy<Value = BTreeSet<&'static str>> {
    prop::collection::btree_set(arb_class(), 0..8)
}

proptest! {
    #[test]
    fn ecs_workload_fixture_validation_and_bounds(
        nonzero in 1_u64..=1_000_u64,
        entities in 1_u64..=512_u64,
        updates in 1_u64..=64_u64,
    ) {
        prop_assert_eq!(
            EcsWorkloadFixture::new(0, nonzero),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(nonzero, 0),
            Err(PerformanceFixtureError::ZeroWork)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(u64::MAX, 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );
        prop_assert_eq!(
            EcsWorkloadFixture::new(1, u64::MAX / 17 + 1),
            Err(PerformanceFixtureError::WorkCountOverflow)
        );

        let fixture = EcsWorkloadFixture::new(entities, updates)
            .map_err(|err| TestCaseError::fail(format!("valid fixture failed: {err:?}")))?;
        prop_assert_eq!(fixture.entity_count(), entities);
        prop_assert_eq!(fixture.updates_per_batch(), updates);
        prop_assert_eq!(fixture.update_operations_per_batch(), entities * updates);
    }

    #[test]
    fn ecs_workload_fixture_digest_and_run_batch_determinism(
        entities in 1_u64..=64_u64,
        updates in 1_u64..=16_u64,
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates)
            .map_err(|err| TestCaseError::fail(format!("fixture new failed: {err:?}")))?;
        let d1 = fixture.digest();
        let d2 = fixture.digest();
        prop_assert_eq!(&d1, &d2);
        prop_assert_eq!(d1.len(), 64);
        prop_assert!(d1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let alt = EcsWorkloadFixture::new(entities + 1, updates)
            .map_err(|err| TestCaseError::fail(format!("alt fixture failed: {err:?}")))?;
        prop_assert_ne!(d1, alt.digest());

        let checksum_a = fixture
            .run_batch()
            .map_err(|err| TestCaseError::fail(format!("run_batch failed: {err:?}")))?;
        let checksum_b = fixture
            .run_batch()
            .map_err(|err| TestCaseError::fail(format!("run_batch repeat failed: {err:?}")))?;
        prop_assert_eq!(checksum_a, checksum_b);

        // Closed-form verification: position_final(id) = id + updates * ((id % 17) + 1).
        let mut expected = 0_u64;
        for id in 0..entities {
            let vel = (id % 17) + 1;
            expected = expected.wrapping_add(id.wrapping_add(updates.wrapping_mul(vel)));
        }
        prop_assert_eq!(checksum_a, expected);
    }

    #[test]
    fn ecs_workload_fixture_measure_signed_evidence_input_guards(
        seed in any::<[u8; 32]>(),
        sub_ms_micros in 0_u64..1_000_u64,
        zero_cores in any::<bool>(),
    ) {
        let fixture = EcsWorkloadFixture::new(4, 2)
            .map_err(|err| TestCaseError::fail(format!("fixture failed: {err:?}")))?;
        let key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&key.verifying_key());
        let decl = gemini_platform_declaration(identity, 1, 1_700_000_000);
        let signed_decl = SignedPlatformDeclaration::sign(decl, &key);

        let guest = GuestRuntimeProfile {
            guest: "demo-app".to_owned(),
            guest_version: "1.0.0".to_owned(),
            runtime: "wasmtime".to_owned(),
            runtime_version: "25.0.0".to_owned(),
        };
        let host = HostProfile {
            name: "ci-runner".to_owned(),
            cpu_model: "x86_64".to_owned(),
            cpu_cores: 4,
            memory_bytes: 1_073_741_824,
            os_release: "linux-6.8".to_owned(),
        };

        // Zero samples refused.
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &signed_decl,
                &key,
                &guest,
                &host,
                0,
                Duration::from_millis(5),
            ),
            Err(PerformanceFixtureError::ZeroSamples)
        );

        // Sub-millisecond window refused.
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &signed_decl,
                &key,
                &guest,
                &host,
                1,
                Duration::from_micros(sub_ms_micros),
            ),
            Err(PerformanceFixtureError::WindowTooShort)
        );

        // Zero cores or zero memory refused.
        let mut bad_host = host;
        if zero_cores {
            bad_host.cpu_cores = 0;
        } else {
            bad_host.memory_bytes = 0;
        }
        prop_assert_eq!(
            fixture.measure_signed_evidence(
                &signed_decl,
                &key,
                &guest,
                &bad_host,
                1,
                Duration::from_millis(5),
            ),
            Err(PerformanceFixtureError::InvalidHostProfile)
        );
    }

    #[test]
    fn cap_diff_subsumes_partial_order_and_net_host_rules(
        a in arb_class(),
        b in arb_class(),
        c in arb_class(),
        host_label in "[a-z0-9.-]{1,16}",
    ) {
        // Reflexivity and bottom element CLASS_NONE.
        prop_assert!(subsumes(a, a));
        prop_assert!(subsumes(a, CLASS_NONE));

        // Antisymmetry and transitivity.
        if subsumes(a, b) && subsumes(b, a) {
            prop_assert_eq!(a, b);
        }
        if subsumes(a, b) && subsumes(b, c) {
            prop_assert!(subsumes(a, c));
        }

        // CLASS_UNKNOWN is incomparable with every disclosing class except itself.
        if a != CLASS_UNKNOWN && a != CLASS_NONE {
            prop_assert!(!subsumes(CLASS_UNKNOWN, a));
            prop_assert!(!subsumes(a, CLASS_UNKNOWN));
        }

        // net.host.<host> subsumed by net.out iff non-empty without '*' or whitespace/control.
        let valid_net = format!("net.host.{host_label}");
        prop_assert!(subsumes(CLASS_NET_OUT, &valid_net));
        let wildcard_net = format!("net.host.*.{host_label}");
        prop_assert!(!subsumes(CLASS_NET_OUT, &wildcard_net));
        prop_assert!(!subsumes(CLASS_NET_OUT, "net.host."));
    }

    #[test]
    fn cap_diff_maximal_classes_antichain_and_idempotence(
        classes in arb_class_set(),
    ) {
        let max_set = maximal_classes(&classes);

        // Subset + idempotence.
        for item in &max_set {
            prop_assert!(classes.contains(item));
        }
        prop_assert_eq!(maximal_classes(&max_set), max_set.clone());

        // Coverage preservation: every original class is covered by maximal_classes.
        for item in &classes {
            prop_assert!(covered_by(&max_set, item));
        }

        // Antichain: no two distinct elements in max_set subsume each other.
        for x in &max_set {
            for y in &max_set {
                if x != y {
                    prop_assert!(!subsumes(x, y));
                }
            }
        }
    }

    #[test]
    fn cap_diff_message_set_optional_exclusion_and_none_removal(
        cap_indices in prop::collection::vec(0_usize..200_usize, 0..8),
        opt_indices in prop::collection::vec(0_usize..200_usize, 0..4),
        unknown_suffix in "[a-z0-9]{1,8}",
    ) {
        let mut declared = BTreeSet::new();
        let mut optional = BTreeSet::new();
        if !CATALOG.is_empty() {
            for idx in cap_indices {
                if let Some(name) = CATALOG.get(idx % CATALOG.len()) {
                    declared.insert((*name).to_owned());
                }
            }
            for idx in opt_indices {
                if let Some(name) = CATALOG.get(idx % CATALOG.len()) {
                    optional.insert((*name).to_owned());
                }
            }
        }

        let msgs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
        prop_assert!(!msgs.contains(CLASS_NONE));
        prop_assert_eq!(maximal_classes(&msgs), msgs.clone());

        // An unregistered non-optional capability fails closed to CLASS_UNKNOWN.
        let bogus = format!("unregistered.diff.{unknown_suffix}");
        let mut declared_with_bogus = declared;
        declared_with_bogus.insert(bogus);
        let msgs_with_bogus = message_set(&PROVIDER_REGISTRY, &declared_with_bogus, &optional);
        prop_assert!(msgs_with_bogus.contains(CLASS_UNKNOWN));
    }

    #[test]
    fn cap_diff_compare_silence_monotonicity_and_uncomputable(
        baseline in arb_class_set(),
        new_set in arb_class_set(),
        extra in arb_class_set(),
    ) {
        // Identical baseline and new is always silent.
        let same = compare(&baseline, &baseline);
        prop_assert!(same.is_silent());
        prop_assert!(!same.triggers());
        prop_assert_eq!(same.len(), 0);

        let diff = compare(&baseline, &new_set);
        prop_assert_eq!(diff.triggers(), !diff.is_silent());
        prop_assert_eq!(diff.len(), diff.new_classes.len());
        prop_assert_eq!(diff.has_unknown(), diff.contains(CLASS_UNKNOWN));

        // Expanding baseline never introduces new uncovered classes.
        let mut wider_baseline = baseline;
        wider_baseline.extend(extra);
        let wider_diff = compare(&wider_baseline, &new_set);
        for cls in &wider_diff.new_classes {
            prop_assert!(diff.contains(cls));
        }

        // Uncomputable diff always triggers with CLASS_UNKNOWN.
        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(!uncomp.is_silent());
        prop_assert_eq!(uncomp.len(), 1);
        prop_assert!(uncomp.has_unknown());
    }

    #[test]
    fn cross_module_fixture_digest_and_cap_diff_fail_closed(
        entities in 1_u64..=32_u64,
        updates in 1_u64..=8_u64,
        baseline in arb_class_set(),
    ) {
        let fixture = EcsWorkloadFixture::new(entities, updates)
            .map_err(|err| TestCaseError::fail(format!("fixture failed: {err:?}")))?;
        let digest = fixture.digest();
        let unknown_cap = format!("fixture.cap.{digest}");

        let mut declared = BTreeSet::new();
        declared.insert(unknown_cap);
        let msgs = message_set(&PROVIDER_REGISTRY, &declared, &BTreeSet::new());
        prop_assert!(msgs.contains(CLASS_UNKNOWN));

        let mut known_baseline = baseline;
        known_baseline.remove(CLASS_UNKNOWN);
        let diff = compare(&known_baseline, &msgs);
        prop_assert!(diff.triggers());
        prop_assert!(diff.has_unknown());
    }
}
