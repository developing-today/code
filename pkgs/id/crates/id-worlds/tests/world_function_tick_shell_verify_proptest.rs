#![cfg(feature = "sandbox-exec")]
//! Property-based invariants for `world_function_tick` and `shell_listing::verification`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::sandbox::SandboxLimits;
use id_worlds::shell_listing::{
    ListingArtifact, ListingContractPin, ListingError, REPRODUCED_OUTCOME,
    SHELL_VERIFICATION_PROFILE, SHELL_VERIFICATION_PROFILE_VERSION, ShellVerification,
    publish_verification, read_verification,
};
use id_worlds::world_function_host::FunctionHost;
use id_worlds::world_function_tick::{
    BindingRecord, DEFAULT_STRIKE_LIMIT, FunctionTickDriver, OutcomeRow, TickIntent,
};
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    proptest::collection::vec(0u8..=255u8, 32).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    })
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn function_tick_driver_binding_rotation_and_checkpoint_roundtrip(
        pairs in proptest::collection::vec((ident_strategy(), ident_strategy()), 1..8),
        tick in 0u64..10_000u64,
        raw_limit in 0u32..8u32,
    ) {
        let mut driver = FunctionTickDriver::new(FunctionHost::new(SandboxLimits::default()));
        driver.set_strike_limit(raw_limit);

        let mut unique: BTreeSet<(String, String)> = BTreeSet::new();
        for (user, name) in &pairs {
            driver.bind(user, name);
            // Re-binding an already bound key must preserve its record.
            driver.bind(user, name);
            unique.insert((user.clone(), name.clone()));
        }

        let log = driver.step(tick, |_user, _name| Vec::new());
        prop_assert_eq!(log.tick, tick);
        prop_assert_eq!(log.bindings.len(), unique.len());

        let mut expected_order: Vec<(String, String)> = unique.iter().cloned().collect();
        let len_u64 = u64::try_from(expected_order.len()).unwrap_or(1);
        let start = usize::try_from(tick % len_u64).unwrap_or(0);
        expected_order.rotate_left(start);

        let actual_order: Vec<(String, String)> = log
            .bindings
            .iter()
            .map(|b| (b.user.clone(), b.name.clone()))
            .collect();
        prop_assert_eq!(actual_order, expected_order);

        for entry in &log.bindings {
            prop_assert_eq!(&entry.row, &OutcomeRow::NotPublished);
            prop_assert_eq!(&entry.intent, &TickIntent::Default);
            prop_assert_eq!(entry.strikes, 0);
            prop_assert!(!entry.suspended);
            prop_assert_eq!(
                driver.record(&entry.user, &entry.name),
                Some(BindingRecord {
                    strikes: 0,
                    suspended: false,
                })
            );
        }

        let checkpoint = driver.checkpoint();
        let restored = FunctionTickDriver::from_checkpoint(
            SandboxLimits::default(),
            checkpoint.clone(),
            |_hash| None,
        );
        prop_assert!(restored.is_ok());
        if let Ok(mut restored) = restored {
            prop_assert_eq!(restored.checkpoint(), checkpoint);
            if let Some((first_user, first_name)) = unique.iter().next() {
                prop_assert!(restored.resume(first_user, first_name));
                prop_assert!(restored.unbind(first_user, first_name));
                prop_assert!(!restored.unbind(first_user, first_name));
                prop_assert!(!restored.resume(first_user, first_name));
                prop_assert_eq!(restored.record(first_user, first_name), None);
            }
        }
        prop_assert!(DEFAULT_STRIKE_LIMIT >= 1);
    }

    #[test]
    fn shell_verification_publish_and_read_roundtrip_is_tamper_evident(
        name in ident_strategy(),
        version_str in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
        bundle_version in 1u64..1000u64,
        contract_version in 1u32..10u32,
        contract_revision in 0u32..50u32,
        artifact_hex in hex64_strategy(),
        contract_hex in hex64_strategy(),
        report_hex in hex64_strategy(),
        key_seed in proptest::array::uniform32(any::<u8>()),
        flip_offset in 0usize..512usize,
    ) {
        let verification = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version: version_str,
                digest: format!("blake3:{artifact_hex}"),
            },
            contract: ListingContractPin {
                version: contract_version,
                revision: contract_revision,
                digest: format!("blake3:{contract_hex}"),
            },
            report: format!("blake3:{report_hex}"),
            outcome: REPRODUCED_OUTCOME.to_owned(),
        };

        let signing_key = SigningKey::from_bytes(&key_seed);
        let bundle = publish_verification(&verification, bundle_version, &signing_key);
        prop_assert!(bundle.is_ok());
        if let Ok(bundle) = bundle {
            let encoded = bundle.to_bytes();
            let decoded = read_verification(&encoded);
            prop_assert!(decoded.is_ok());
            if let Ok(signed) = decoded {
                prop_assert_eq!(signed.verification, verification);
                prop_assert_eq!(signed.verifier.len(), 64);
            }

            let mut tampered = encoded;
            if !tampered.is_empty() {
                let idx = flip_offset % tampered.len();
                tampered[idx] ^= 0x01;
                prop_assert!(read_verification(&tampered).is_err());
            }
        }
    }

    #[test]
    fn shell_verification_parse_rejects_invalid_profile_outcome_and_digests(
        name in ident_strategy(),
        version_str in "[0-9]{1,2}\\.[0-9]{1,2}",
        artifact_hex in hex64_strategy(),
        contract_hex in hex64_strategy(),
        report_hex in hex64_strategy(),
        bad_version in 2u32..100u32,
        bad_outcome in "[a-z]{3,10}".prop_filter("must not equal reproduced", |s| s != REPRODUCED_OUTCOME),
    ) {
        let base = ShellVerification {
            profile: SHELL_VERIFICATION_PROFILE.to_owned(),
            profile_version: SHELL_VERIFICATION_PROFILE_VERSION,
            artifact: ListingArtifact {
                name,
                version: version_str,
                digest: format!("blake3:{artifact_hex}"),
            },
            contract: ListingContractPin {
                version: 1,
                revision: 0,
                digest: format!("blake3:{contract_hex}"),
            },
            report: format!("blake3:{report_hex}"),
            outcome: REPRODUCED_OUTCOME.to_owned(),
        };

        let valid_bytes = base.to_bytes();
        prop_assert!(valid_bytes.is_ok());
        if let Ok(bytes) = valid_bytes {
            prop_assert_eq!(ShellVerification::parse(&bytes).ok(), Some(base.clone()));
        }

        let mut wrong_ver = base.clone();
        wrong_ver.profile_version = bad_version;
        if let Ok(bytes) = wrong_ver.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }

        let mut wrong_outcome = base.clone();
        wrong_outcome.outcome = bad_outcome;
        if let Ok(bytes) = wrong_outcome.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }

        let mut upper_digest = base;
        upper_digest.report = format!("blake3:{}", report_hex.to_ascii_uppercase());
        if let Ok(bytes) = upper_digest.to_bytes() {
            prop_assert!(matches!(
                ShellVerification::parse(&bytes),
                Err(ListingError::Malformed(_))
            ));
        }
    }
}
