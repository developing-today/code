//! Property-based tests for [`id_worlds::world::classify_release_change`]
//! and [`id_worlds::world::plan_downgrade`] (audited in Wave 95, Refs #20785).

use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,24}"
}

fn release_id_strategy() -> impl Strategy<Value = ReleaseId> {
    (token_strategy(), token_strategy(), token_strategy()).prop_map(
        |(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        },
    )
}

proptest! {
    #[test]
    fn classify_release_change_respects_publisher_and_hash_precedence(
        active in release_id_strategy(),
        proposed in release_id_strategy(),
    ) {
        let change = classify_release_change(&active, &proposed);
        if active.publisher != proposed.publisher {
            prop_assert_eq!(change, ReleaseChange::PublisherChanged);
        } else if active.content_hash == proposed.content_hash {
            prop_assert_eq!(change, ReleaseChange::SameArtifact);
        } else if active.display_version == proposed.display_version {
            prop_assert_eq!(change, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(change, ReleaseChange::NewVersion);
        }
    }

    #[test]
    fn classify_release_change_is_reflexive_and_display_version_invariant(
        publisher in token_strategy(),
        content_hash in token_strategy(),
        ver_a in token_strategy(),
        ver_b in token_strategy(),
    ) {
        let a = ReleaseId {
            publisher: publisher.clone(),
            content_hash: content_hash.clone(),
            display_version: ver_a,
        };
        let b = ReleaseId {
            publisher,
            content_hash,
            display_version: ver_b,
        };
        prop_assert_eq!(classify_release_change(&a, &a), ReleaseChange::SameArtifact);
        prop_assert_eq!(classify_release_change(&a, &b), ReleaseChange::SameArtifact);
        prop_assert_eq!(classify_release_change(&b, &a), ReleaseChange::SameArtifact);
    }

    #[test]
    fn plan_downgrade_refuses_when_no_prior_release(
        active in release_id_strategy(),
        target in release_id_strategy(),
        activated_at_seq in any::<u64>(),
        current_seq in any::<u64>(),
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let record = ActivationRecord {
            active,
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let result = plan_downgrade(&record, &target, current_seq, reverse_migration);
        prop_assert_eq!(result, Err(DowngradeRefusal::NoPrior));
    }

    #[test]
    fn plan_downgrade_refuses_non_matching_prior_target(
        active in release_id_strategy(),
        prior in release_id_strategy(),
        target in release_id_strategy(),
        activated_at_seq in any::<u64>(),
        current_seq in any::<u64>(),
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        prop_assume!(classify_release_change(&prior, &target) != ReleaseChange::SameArtifact);
        let record = ActivationRecord {
            active,
            prior: Some(prior),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let result = plan_downgrade(&record, &target, current_seq, reverse_migration);
        prop_assert_eq!(result, Err(DowngradeRefusal::NotPriorRelease));
    }

    #[test]
    fn plan_downgrade_refuses_when_journal_behind_activation(
        active in release_id_strategy(),
        prior in release_id_strategy(),
        alt_display in token_strategy(),
        activated_at_seq in 1_u64..=u64::MAX,
        delta in 1_u64..=10_000_u64,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let current_seq = activated_at_seq.saturating_sub(delta);
        prop_assume!(current_seq < activated_at_seq);
        let target = ReleaseId {
            publisher: prior.publisher.clone(),
            content_hash: prior.content_hash.clone(),
            display_version: alt_display,
        };
        let record = ActivationRecord {
            active,
            prior: Some(prior),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let result = plan_downgrade(&record, &target, current_seq, reverse_migration);
        prop_assert_eq!(
            result,
            Err(DowngradeRefusal::JournalBehindActivation {
                current: current_seq,
                activated: activated_at_seq,
            })
        );
    }

    #[test]
    fn plan_downgrade_selects_highest_priority_safe_path_or_refuses(
        active in release_id_strategy(),
        prior in release_id_strategy(),
        alt_display in token_strategy(),
        activated_at_seq in any::<u64>(),
        since in 0_u64..=100_000_u64,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let Some(current_seq) = activated_at_seq.checked_add(since) else {
            return Ok(());
        };
        let target = ReleaseId {
            publisher: prior.publisher.clone(),
            content_hash: prior.content_hash.clone(),
            display_version: alt_display,
        };
        let record = ActivationRecord {
            active,
            prior: Some(prior),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let result = plan_downgrade(&record, &target, current_seq, reverse_migration);
        if since == 0 && prior_checkpoint_retained {
            prop_assert_eq!(
                result,
                Ok(DowngradePlan::RestoreCheckpoint {
                    checkpoint_seq: activated_at_seq,
                })
            );
        } else if reverse_migration {
            prop_assert_eq!(
                result,
                Ok(DowngradePlan::ReverseMigrate {
                    carried_entries: since,
                })
            );
        } else if prior_checkpoint_retained {
            prop_assert_eq!(
                result,
                Ok(DowngradePlan::RestoreCheckpointAndBranch {
                    checkpoint_seq: activated_at_seq,
                    branch_first_seq: activated_at_seq.saturating_add(1),
                    branch_last_seq: current_seq,
                })
            );
        } else {
            prop_assert_eq!(
                result,
                Err(DowngradeRefusal::NoSafePath { stranded: since })
            );
        }
    }

    #[test]
    fn release_change_types_round_trip_through_json(
        active in release_id_strategy(),
        prior in proptest::option::of(release_id_strategy()),
        activated_at_seq in any::<u64>(),
        prior_checkpoint_retained in any::<bool>(),
        extra_entries in 0_u64..=1_000_u64,
    ) {
        let record = ActivationRecord {
            active,
            prior,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let Ok(record_json) = serde_json::to_string(&record) else {
            return Err(TestCaseError::fail("ActivationRecord serialization failed"));
        };
        let Ok(record_back) = serde_json::from_str::<ActivationRecord>(&record_json) else {
            return Err(TestCaseError::fail("ActivationRecord deserialization failed"));
        };
        prop_assert_eq!(record_back, record);

        let plan = DowngradePlan::RestoreCheckpointAndBranch {
            checkpoint_seq: activated_at_seq,
            branch_first_seq: activated_at_seq.saturating_add(1),
            branch_last_seq: activated_at_seq.saturating_add(extra_entries),
        };
        let Ok(plan_json) = serde_json::to_string(&plan) else {
            return Err(TestCaseError::fail("DowngradePlan serialization failed"));
        };
        let Ok(plan_back) = serde_json::from_str::<DowngradePlan>(&plan_json) else {
            return Err(TestCaseError::fail("DowngradePlan deserialization failed"));
        };
        prop_assert_eq!(plan_back, plan);

        let refusal = DowngradeRefusal::NoSafePath {
            stranded: extra_entries,
        };
        let Ok(refusal_json) = serde_json::to_string(&refusal) else {
            return Err(TestCaseError::fail("DowngradeRefusal serialization failed"));
        };
        let Ok(refusal_back) = serde_json::from_str::<DowngradeRefusal>(&refusal_json) else {
            return Err(TestCaseError::fail("DowngradeRefusal deserialization failed"));
        };
        prop_assert_eq!(refusal_back, refusal);
    }
}
