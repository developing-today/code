//! Property-based tests for `id_worlds::program_update` line checks,
//! update-envelope policy decisions, install record preservation,
//! and verified candidate discovery (#20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::program_update::{
    EnvelopeBreach, MigrationProbe, NO_CHANGELOG, RequiredCapabilities, UpdateDecision,
    UpdateRefusal, check_line, decide_update, discover, updated_install_record,
};
use id_worlds::world::InstallPolicy;
use proptest::prelude::*;

const PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 proptest payload";

fn make_bundle(
    name: &str,
    version: u64,
    key_byte: u8,
) -> Result<ProgramBundle, TestCaseError> {
    let key = SigningKey::from_bytes(&[key_byte; 32]);
    let mut payload = PAYLOAD.to_vec();
    payload.extend_from_slice(&version.to_le_bytes());
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &key,
    )
    .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))
}

fn policy_strategy() -> impl Strategy<Value = InstallPolicy> {
    prop_oneof![Just(InstallPolicy::Tracking), Just(InstallPolicy::Pinned)]
}

fn cap_set_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("http\\.fetch:[a-z]{2,8}", 0..=4)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn check_line_rejects_wrong_author_wrong_name_and_non_newer_versions(
        installed_ver in 2_u64..1000,
        older_delta in 0_u64..2,
        newer_delta in 1_u64..50,
    ) {
        let installed = make_bundle("world-app", installed_ver, 1)?.provenance();

        // Different author key -> WrongLine
        let other_author = make_bundle("world-app", installed_ver + newer_delta, 2)?;
        prop_assert!(matches!(
            check_line(&installed, other_author.manifest()),
            Err(UpdateRefusal::WrongLine { .. })
        ), "expected UpdateRefusal::WrongLine");

        // Different program name -> WrongLine
        let other_name = make_bundle("other-app", installed_ver + newer_delta, 1)?;
        prop_assert!(matches!(
            check_line(&installed, other_name.manifest()),
            Err(UpdateRefusal::WrongLine { .. })
        ), "expected UpdateRefusal::WrongLine");

        // Same or older version on same line -> NotNewer
        let non_newer_ver = installed_ver - older_delta;
        let non_newer = make_bundle("world-app", non_newer_ver, 1)?;
        prop_assert_eq!(
            check_line(&installed, non_newer.manifest()),
            Err(UpdateRefusal::NotNewer {
                installed: installed_ver,
                offered: non_newer_ver,
            })
        );

        // Strictly newer version on same line -> Ok
        let newer = make_bundle("world-app", installed_ver + newer_delta, 1)?;
        prop_assert_eq!(check_line(&installed, newer.manifest()), Ok(()));
    }

    #[test]
    fn decide_update_enforces_policy_and_envelope_breaches(
        policy in policy_strategy(),
        installed_caps in cap_set_strategy(),
        candidate_caps in cap_set_strategy(),
        migration_failed in any::<bool>(),
        installed_ver in 1_u64..500,
        bump in 1_u64..50,
    ) {
        let mut installed = make_bundle("tracker", installed_ver, 3)?.provenance();
        installed.policy = policy;
        let candidate = make_bundle("tracker", installed_ver + bump, 3)?;

        let migration = if migration_failed {
            MigrationProbe::Failed("state schema mismatch".to_owned())
        } else {
            MigrationProbe::Passed
        };

        let decision = decide_update(
            &installed,
            candidate.manifest(),
            RequiredCapabilities {
                installed: &installed_caps,
                candidate: &candidate_caps,
            },
            &migration,
        )
        .map_err(|err| TestCaseError::fail(format!("decide_update failed: {err}")))?;

        let widened: BTreeSet<String> = candidate_caps
            .difference(&installed_caps)
            .cloned()
            .collect();
        let expected_in_envelope = widened.is_empty() && !migration_failed;

        let summary = decision.summary();
        prop_assert_eq!(&summary.from, &installed.program);
        prop_assert_eq!(&summary.to, &candidate.identity());
        prop_assert_eq!(&summary.changelog, NO_CHANGELOG);
        prop_assert_eq!(summary.policy, policy);

        if policy == InstallPolicy::Tracking && expected_in_envelope {
            prop_assert!(matches!(decision, UpdateDecision::Applies(_)));
            prop_assert!(summary.breaches.is_empty());
        } else {
            prop_assert!(matches!(decision, UpdateDecision::ApprovalRequired(_)));
            let has_cap_breach = summary
                .breaches
                .iter()
                .any(|b| matches!(b, EnvelopeBreach::CapabilitiesWidened { added } if added == &widened) && b.term() == "capability_widening");
            prop_assert_eq!(has_cap_breach, !widened.is_empty());

            let has_mig_breach = summary
                .breaches
                .iter()
                .any(|b| matches!(b, EnvelopeBreach::MigrationFailed { .. }) && b.term() == "migration_failure");
            prop_assert_eq!(has_mig_breach, migration_failed);
        }

        // Applying an update preserves the owner's policy while adopting candidate provenance.
        let updated = updated_install_record(&installed, &candidate);
        prop_assert_eq!(updated.policy, policy);
        prop_assert_eq!(updated.program, candidate.identity());
    }

    #[test]
    fn discover_orders_deduplicates_and_filters_newer_same_line_records(
        base_ver in 5_u64..100,
        d1 in 1_u64..20,
        d2 in 21_u64..40,
        policy in policy_strategy(),
    ) {
        let mut installed = make_bundle("catalog", base_ver, 4)?.provenance();
        installed.policy = policy;

        let older = make_bundle("catalog", base_ver - 1, 4)?.record();
        let same = make_bundle("catalog", base_ver, 4)?.record();
        let wrong_author = make_bundle("catalog", base_ver + d1, 5)?.record();
        let wrong_name = make_bundle("other", base_ver + d2, 4)?.record();
        let newer_hi = make_bundle("catalog", base_ver + d2, 4)?.record();
        let newer_lo = make_bundle("catalog", base_ver + d1, 4)?.record();

        let offered = [
            newer_hi.clone(),
            older,
            same,
            wrong_author,
            wrong_name,
            newer_lo.clone(),
            newer_hi,
        ];

        let discovery = discover(&installed, &offered);
        prop_assert!(discovery.unverified.is_empty());
        let versions: Vec<u64> = discovery.candidates.iter().map(|c| c.version).collect();
        prop_assert_eq!(versions, vec![base_ver + d1, base_ver + d2]);
    }
}
