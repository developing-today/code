//! Cross-module property-based tests for `program_bundle` and `program_update`
//! signing, discovery, and envelope-policy invariants.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export, is_portable_category};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, RequiredCapabilities, UpdateDecision, check_line,
    decide_update, discover,
};
use id_worlds::world::InstallPolicy;
use proptest::prelude::*;

fn wasm_payload(extra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + extra.len());
    out.extend_from_slice(b"\0asm\x01\x00\x00\x00");
    out.extend_from_slice(extra);
    out
}

fn spec_for<'a>(name: &'a str, version: u64, cats: &'a [&'a str]) -> ProgramSpec<'a> {
    ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: Some("proptest world program"),
        categories: cats,
        http_fetch_sources: &[],
        level: None,
    }
}

proptest! {
    #[test]
    fn bundle_export_decode_and_record_verify_roundtrip(
        key_bytes in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,20}",
        version in 1u64..=10_000u64,
        category in "[a-z][a-z0-9-]{1,12}",
        extra in prop::collection::vec(any::<u8>(), 0..=48)
    ) {
        prop_assert!(is_portable_category(&category));
        let author = SigningKey::from_bytes(&key_bytes);
        let cats = [category.as_str()];
        let payload = wasm_payload(&extra);
        let exported = export(payload.clone(), spec_for(&name, version, &cats), &author);
        prop_assert!(exported.is_ok());

        if let Ok(bundle) = exported {
            let encoded = bundle.to_bytes();
            let decoded = ProgramBundle::decode(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(decoded) = decoded {
                prop_assert_eq!(decoded.identity(), bundle.identity());
                prop_assert_eq!(decoded.payload(), payload.as_slice());
                prop_assert_eq!(decoded.bundle_signature(), bundle.bundle_signature());

                let record = bundle.record();
                prop_assert!(record.describes(&decoded));
                let verified = record.verify();
                prop_assert!(verified.is_ok());
                if let Ok(manifest) = verified {
                    prop_assert_eq!(manifest.identity(), bundle.identity());
                }
            }
        }
    }

    #[test]
    fn discover_returns_only_same_line_newer_versions_sorted_ascending(
        author_a_bytes in any::<[u8; 32]>(),
        author_b_bytes in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        base_ver in 1u64..=5_000u64,
        d1 in 1u64..=50u64,
        d2 in 1u64..=50u64
    ) {
        prop_assume!(author_a_bytes != author_b_bytes);
        let author_a = SigningKey::from_bytes(&author_a_bytes);
        let author_b = SigningKey::from_bytes(&author_b_bytes);

        let v0 = export(wasm_payload(&[0]), spec_for(&name, base_ver, &[]), &author_a);
        let v1 = export(wasm_payload(&[1]), spec_for(&name, base_ver + d1, &[]), &author_a);
        let v2 = export(wasm_payload(&[2]), spec_for(&name, base_ver + d1 + d2, &[]), &author_a);
        let other = export(wasm_payload(&[3]), spec_for(&name, base_ver + d1 + d2 + 1, &[]), &author_b);

        prop_assert!(v0.is_ok() && v1.is_ok() && v2.is_ok() && other.is_ok());
        if let (Ok(v0), Ok(v1), Ok(v2), Ok(other)) = (v0, v1, v2, other) {
            let installed = v0.provenance();
            let r0 = v0.record();
            let r1 = v1.record();
            let r2 = v2.record();
            let r_other = other.record();
            let offered = vec![r2.clone(), r0, r_other, r1.clone(), r2];

            let found = discover(&installed, &offered);
            prop_assert!(found.unverified.is_empty());
            prop_assert_eq!(found.candidates.len(), 2);
            prop_assert_eq!(&found.candidates[0], &v1.identity());
            prop_assert_eq!(&found.candidates[1], &v2.identity());
            prop_assert!(found.candidates[0].version < found.candidates[1].version);
        }
    }

    #[test]
    fn decide_update_enforces_capability_widening_migration_and_policy(
        key_bytes in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9-]{1,16}",
        base_ver in 1u64..=5_000u64,
        delta in 1u64..=100u64,
        new_cap in "[a-z]{2,8}\\.[a-z]{2,8}",
        tracking in any::<bool>()
    ) {
        let author = SigningKey::from_bytes(&key_bytes);
        let v0 = export(wasm_payload(&[0]), spec_for(&name, base_ver, &[]), &author);
        let v1 = export(wasm_payload(&[1]), spec_for(&name, base_ver + delta, &[]), &author);
        prop_assert!(v0.is_ok() && v1.is_ok());

        if let (Ok(v0), Ok(v1)) = (v0, v1) {
            let mut installed = v0.provenance();
            installed.policy = if tracking {
                InstallPolicy::Tracking
            } else {
                InstallPolicy::Pinned
            };
            prop_assert!(check_line(&installed, v1.manifest()).is_ok());

            // In-envelope update (no new caps, passing migration).
            let empty_caps = BTreeSet::new();
            let clean = decide_update(
                &installed,
                v1.manifest(),
                RequiredCapabilities {
                    installed: &empty_caps,
                    candidate: &empty_caps,
                },
                &MigrationProbe::Passed,
            );
            prop_assert!(clean.is_ok());
            if let Ok(decision) = clean {
                if tracking {
                    prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
                } else {
                    prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
                }
            }

            // Widened capabilities must always require approval.
            let widened_caps = BTreeSet::from([new_cap]);
            let widened = decide_update(
                &installed,
                v1.manifest(),
                RequiredCapabilities {
                    installed: &empty_caps,
                    candidate: &widened_caps,
                },
                &MigrationProbe::Passed,
            );
            prop_assert!(widened.is_ok());
            if let Ok(decision) = widened {
                prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
                let widened_breach = decision
                    .summary()
                    .breaches
                    .iter()
                    .any(|b| matches!(b, EnvelopeBreach::CapabilitiesWidened { .. }));
                prop_assert!(widened_breach);
            }

            // Failed migration probe must always require approval.
            let failed_mig = decide_update(
                &installed,
                v1.manifest(),
                RequiredCapabilities {
                    installed: &empty_caps,
                    candidate: &empty_caps,
                },
                &MigrationProbe::Failed("state schema mismatch".to_owned()),
            );
            prop_assert!(failed_mig.is_ok());
            if let Ok(decision) = failed_mig {
                prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
                let mig_breach = decision
                    .summary()
                    .breaches
                    .iter()
                    .any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. }));
                prop_assert!(mig_breach);
            }
        }
    }
}
