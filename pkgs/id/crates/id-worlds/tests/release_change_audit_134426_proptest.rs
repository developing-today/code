//! Property-based audit tests for `id_worlds::world::release_change`.
//!
//! Run `20261228-134426` — covers `classify_release_change` equivalence and
//! symmetry invariants, `plan_downgrade` 4-tier priority and refusal paths,
//! and JSON serialization round-trips.

use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use proptest::prelude::*;

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9-]{1,12}"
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `classify_release_change` is symmetric and strictly partitions all
    /// `(active, proposed)` pairs by publisher, content hash, and display
    /// version (ignoring `display_version` when publisher and hash match).
    #[test]
    fn classify_release_change_partitions_and_is_symmetric(
        a in release_id_strategy(),
        b in release_id_strategy(),
    ) {
        let ab = classify_release_change(&a, &b);
        let ba = classify_release_change(&b, &a);
        prop_assert_eq!(ab, ba);

        let expected = if a.publisher != b.publisher {
            ReleaseChange::PublisherChanged
        } else if a.content_hash == b.content_hash {
            ReleaseChange::SameArtifact
        } else if a.display_version == b.display_version {
            ReleaseChange::NewArtifactSameVersion
        } else {
            ReleaseChange::NewVersion
        };
        prop_assert_eq!(ab, expected);

        // Changing only display_version preserves SameArtifact identity.
        let mut relabeled = a.clone();
        relabeled.display_version.push_str("-rc2");
        prop_assert_eq!(
            classify_release_change(&a, &relabeled),
            ReleaseChange::SameArtifact
        );
    }

    /// `plan_downgrade` enforces the exact 4-tier decision order when `target`
    /// matches `prior` and `current_seq >= activated_at_seq`:
    /// 1. `RestoreCheckpoint` if `since == 0 && prior_checkpoint_retained`
    /// 2. `ReverseMigrate` if `reverse_migration`
    /// 3. `RestoreCheckpointAndBranch` if `prior_checkpoint_retained`
    /// 4. `Err(NoSafePath { stranded: since })` otherwise.
    #[test]
    fn plan_downgrade_priority_and_branch_bounds(
        active in release_id_strategy(),
        prior in release_id_strategy(),
        alt_label in token_strategy(),
        activated_at_seq in 0u64..1_000_000u64,
        delta in 0u64..100_000u64,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let current_seq = activated_at_seq.saturating_add(delta);
        let since = current_seq.saturating_sub(activated_at_seq);
        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        // Target matches prior even if display_version label differs.
        let target = ReleaseId {
            publisher: prior.publisher,
            content_hash: prior.content_hash,
            display_version: alt_label,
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
            if since > 0 {
                prop_assert!(activated_at_seq.saturating_add(1) <= current_seq);
            }
        } else {
            prop_assert_eq!(
                result,
                Err(DowngradeRefusal::NoSafePath { stranded: since })
            );
        }
    }

    /// `plan_downgrade` fails closed with `NoPrior`, `NotPriorRelease`, and
    /// `JournalBehindActivation` in strict check order.
    #[test]
    fn plan_downgrade_refusal_paths(
        active in release_id_strategy(),
        prior in release_id_strategy(),
        activated_at_seq in 1u64..1_000_000u64,
        behind_by in 1u64..1_000u64,
        reverse_migration in any::<bool>(),
    ) {
        // 1. No prior release -> NoPrior
        let no_prior = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained: true,
        };
        prop_assert_eq!(
            plan_downgrade(&no_prior, &prior, activated_at_seq, reverse_migration),
            Err(DowngradeRefusal::NoPrior)
        );

        // 2. Different publisher or hash -> NotPriorRelease
        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained: true,
        };
        let mut wrong_hash = prior.clone();
        wrong_hash.content_hash.push('x');
        prop_assert_eq!(
            plan_downgrade(&record, &wrong_hash, activated_at_seq, reverse_migration),
            Err(DowngradeRefusal::NotPriorRelease)
        );

        let mut wrong_pub = prior.clone();
        wrong_pub.publisher.push('y');
        prop_assert_eq!(
            plan_downgrade(&record, &wrong_pub, activated_at_seq, reverse_migration),
            Err(DowngradeRefusal::NotPriorRelease)
        );

        // 3. current_seq < activated_at_seq -> JournalBehindActivation
        let behind_seq = activated_at_seq.saturating_sub(behind_by.min(activated_at_seq));
        if behind_seq < activated_at_seq {
            prop_assert_eq!(
                plan_downgrade(&record, &prior, behind_seq, reverse_migration),
                Err(DowngradeRefusal::JournalBehindActivation {
                    current: behind_seq,
                    activated: activated_at_seq,
                })
            );
        }
    }

    /// JSON round-trip preserves `ActivationRecord` and `DowngradePlan`
    /// verbatim.
    #[test]
    fn json_roundtrip_preserves_activation_and_plan(
        active in release_id_strategy(),
        prior in prop::option::of(release_id_strategy()),
        activated_at_seq in 0u64..100_000u64,
        prior_checkpoint_retained in any::<bool>(),
    ) {
        let record = ActivationRecord {
            active,
            prior,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let Ok(encoded) = serde_json::to_string(&record) else {
            return Err(TestCaseError::fail("ActivationRecord serialize failed"));
        };
        let Ok(decoded) = serde_json::from_str::<ActivationRecord>(&encoded) else {
            return Err(TestCaseError::fail("ActivationRecord deserialize failed"));
        };
        prop_assert_eq!(decoded, record);

        let plan = DowngradePlan::RestoreCheckpointAndBranch {
            checkpoint_seq: activated_at_seq,
            branch_first_seq: activated_at_seq.saturating_add(1),
            branch_last_seq: activated_at_seq.saturating_add(5),
        };
        let Ok(plan_json) = serde_json::to_string(&plan) else {
            return Err(TestCaseError::fail("DowngradePlan serialize failed"));
        };
        let Ok(plan_back) = serde_json::from_str::<DowngradePlan>(&plan_json) else {
            return Err(TestCaseError::fail("DowngradePlan deserialize failed"));
        };
        prop_assert_eq!(plan_back, plan);
    }
}

#[test]
fn deny_unknown_fields_rejects_extra_keys_on_release_id() {
    let raw = r#"{"publisher":"p","content_hash":"h","display_version":"1","extra":true}"#;
    let parsed = serde_json::from_str::<ReleaseId>(raw);
    assert!(parsed.is_err());
}
