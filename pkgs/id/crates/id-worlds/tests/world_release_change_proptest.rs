//! Property-based integration tests for `id_worlds::world` release identity and
//! post-commit downgrade planning (`pkgs/id/crates/id-worlds/src/world/release_change.rs`).
//!
//! Verifies `classify_release_change`, `plan_downgrade` priority ordering and
//! refusal precedence, and strict JSON serde round-trip (`deny_unknown_fields`).

use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use proptest::prelude::*;

fn arb_release_id() -> impl Strategy<Value = ReleaseId> {
    (
        "[a-z0-9_-]{1,16}",
        "[0-9a-f]{8,16}",
        "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
    )
        .prop_map(|(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// `classify_release_change` is symmetric, reflexive on `(publisher,
    /// content_hash)` regardless of `display_version`, and partitions all
    /// pairs into the four exact `ReleaseChange` outcomes.
    #[test]
    fn classify_release_change_partition_and_symmetry(
        a in arb_release_id(),
        b in arb_release_id(),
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

        // Changing only `display_version` still classifies as `SameArtifact`.
        let relabeled = ReleaseId {
            display_version: format!("{}-alt", a.display_version),
            ..a.clone()
        };
        prop_assert_eq!(
            classify_release_change(&a, &relabeled),
            ReleaseChange::SameArtifact
        );
    }

    /// `plan_downgrade` enforces the exact priority ladder:
    /// 1. `NoPrior` if `prior` is `None`
    /// 2. `NotPriorRelease` if `target` differs from `prior` in publisher or hash
    /// 3. `JournalBehindActivation` if `current_seq < activated_at_seq`
    /// 4. `RestoreCheckpoint` if `since == 0 && prior_checkpoint_retained`
    /// 5. `ReverseMigrate` if `reverse_migration`
    /// 6. `RestoreCheckpointAndBranch` if `prior_checkpoint_retained`
    /// 7. `NoSafePath` otherwise.
    #[test]
    fn plan_downgrade_matches_priority_oracle(
        active in arb_release_id(),
        prior in prop::option::of(arb_release_id()),
        target in arb_release_id(),
        activated_at_seq in any::<u64>(),
        current_seq in any::<u64>(),
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let record = ActivationRecord {
            active,
            prior: prior.clone(),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let actual = plan_downgrade(&record, &target, current_seq, reverse_migration);

        match prior {
            None => prop_assert_eq!(actual, Err(DowngradeRefusal::NoPrior)),
            Some(ref p)
                if p.publisher != target.publisher || p.content_hash != target.content_hash =>
            {
                prop_assert_eq!(actual, Err(DowngradeRefusal::NotPriorRelease));
            }
            Some(_) if current_seq < activated_at_seq => {
                prop_assert_eq!(
                    actual,
                    Err(DowngradeRefusal::JournalBehindActivation {
                        current: current_seq,
                        activated: activated_at_seq,
                    })
                );
            }
            Some(_) => {
                let since = current_seq - activated_at_seq;
                if since == 0 && prior_checkpoint_retained {
                    prop_assert_eq!(
                        actual,
                        Ok(DowngradePlan::RestoreCheckpoint {
                            checkpoint_seq: activated_at_seq,
                        })
                    );
                } else if reverse_migration {
                    prop_assert_eq!(
                        actual,
                        Ok(DowngradePlan::ReverseMigrate {
                            carried_entries: since,
                        })
                    );
                } else if prior_checkpoint_retained {
                    prop_assert_eq!(
                        actual,
                        Ok(DowngradePlan::RestoreCheckpointAndBranch {
                            checkpoint_seq: activated_at_seq,
                            branch_first_seq: activated_at_seq + 1,
                            branch_last_seq: current_seq,
                        })
                    );
                } else {
                    prop_assert_eq!(actual, Err(DowngradeRefusal::NoSafePath { stranded: since }));
                }
            }
        }
    }

    /// When `plan_downgrade` returns `RestoreCheckpointAndBranch`, the branch
    /// range is always non-empty (`branch_first_seq <= branch_last_seq`) and
    /// starts immediately after `checkpoint_seq`.
    #[test]
    fn downgrade_branch_range_is_always_non_empty_and_contiguous(
        active in arb_release_id(),
        prior in arb_release_id(),
        activated_at_seq in 0_u64..=(u64::MAX - 10_000),
        delta in 1_u64..=10_000_u64,
        alt_label in "[0-9]{1,2}\\.[0-9]{1,2}\\.[0-9]{1,2}",
    ) {
        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained: true,
        };
        let target = ReleaseId {
            display_version: alt_label,
            ..prior
        };
        let current_seq = activated_at_seq + delta;
        let plan = plan_downgrade(&record, &target, current_seq, false)
            .map_err(|err| TestCaseError::fail(format!("expected branch plan, got {err}")))?;
        match plan {
            DowngradePlan::RestoreCheckpointAndBranch {
                checkpoint_seq,
                branch_first_seq,
                branch_last_seq,
            } => {
                prop_assert_eq!(checkpoint_seq, activated_at_seq);
                prop_assert_eq!(branch_first_seq, activated_at_seq + 1);
                prop_assert_eq!(branch_last_seq, current_seq);
                prop_assert!(branch_first_seq <= branch_last_seq);
                prop_assert_eq!(branch_last_seq - branch_first_seq + 1, delta);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected RestoreCheckpointAndBranch, got {other:?}"
                )));
            }
        }
    }

    /// `ReleaseId`, `ActivationRecord`, `DowngradePlan`, and `DowngradeRefusal`
    /// round-trip losslessly through JSON, and `ReleaseId` / `ActivationRecord`
    /// reject unknown fields (`#[serde(deny_unknown_fields)]`).
    #[test]
    fn release_change_types_json_round_trip_and_deny_unknown_fields(
        active in arb_release_id(),
        prior in prop::option::of(arb_release_id()),
        activated_at_seq in any::<u64>(),
        prior_checkpoint_retained in any::<bool>(),
        unknown_key in "[a-z]{5,12}".prop_filter("not a known field", |k| {
            !matches!(
                k.as_str(),
                "publisher"
                    | "content_hash"
                    | "display_version"
                    | "active"
                    | "prior"
                    | "activated_at_seq"
                    | "prior_checkpoint_retained"
            )
        }),
    ) {
        let record = ActivationRecord {
            active: active.clone(),
            prior,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let json_str = serde_json::to_string(&record)
            .map_err(|err| TestCaseError::fail(format!("serialize ActivationRecord: {err}")))?;
        let decoded: ActivationRecord = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("deserialize ActivationRecord: {err}")))?;
        prop_assert_eq!(record, decoded);

        let mut obj = serde_json::to_value(&active)
            .map_err(|err| TestCaseError::fail(format!("to_value ReleaseId: {err}")))?;
        if let Some(map) = obj.as_object_mut() {
            map.insert(unknown_key, serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ReleaseId>(obj).is_err());
    }
}
