//! Property-based audit tests for `id_worlds::world` release-change planning
//! (`pkgs/id/crates/id-worlds/src/world/release_change.rs`, Refs #20785).
//!
//! Exercises `classify_release_change` equivalence/precedence laws,
//! `plan_downgrade` 4-tier decision matrix and refusal guards, saturating
//! branch bounds, and `serde(deny_unknown_fields)` round-trip invariants.

#![allow(missing_docs)]

use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9._-]{1,16}"
}

fn arb_release_id() -> impl Strategy<Value = ReleaseId> {
    (arb_ident(), arb_ident(), arb_ident()).prop_map(
        |(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `classify_release_change` is symmetric, treats display_version strictly
    /// as a label when publisher and content_hash match, and prioritizes
    /// publisher changes over content changes.
    #[test]
    fn classify_release_change_partition_and_symmetry(
        a in arb_release_id(),
        b in arb_release_id(),
    ) {
        let ab = classify_release_change(&a, &b);
        let ba = classify_release_change(&b, &a);
        prop_assert_eq!(ab, ba);
        prop_assert_eq!(classify_release_change(&a, &a), ReleaseChange::SameArtifact);

        if a.publisher != b.publisher {
            prop_assert_eq!(ab, ReleaseChange::PublisherChanged);
        } else if a.content_hash == b.content_hash {
            prop_assert_eq!(ab, ReleaseChange::SameArtifact);
        } else if a.display_version == b.display_version {
            prop_assert_eq!(ab, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(ab, ReleaseChange::NewVersion);
        }
    }

    /// `plan_downgrade` enforces `NoPrior`, `NotPriorRelease`, and
    /// `JournalBehindActivation` before evaluating downgrade paths.
    #[test]
    fn plan_downgrade_refuses_no_prior_wrong_target_and_behind_journal(
        active in arb_release_id(),
        prior in arb_release_id(),
        other in arb_release_id(),
        activated_at_seq in 1_u64..=10_000_u64,
        behind_delta in 1_u64..=100_u64,
        reverse_migration in any::<bool>(),
        retained in any::<bool>(),
    ) {
        // No prior -> NoPrior.
        let rec_no_prior = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained: retained,
        };
        prop_assert_eq!(
            plan_downgrade(&rec_no_prior, &prior, activated_at_seq, reverse_migration),
            Err(DowngradeRefusal::NoPrior)
        );

        let rec = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained: retained,
        };

        // Wrong target (publisher or content_hash differs) -> NotPriorRelease.
        if prior.publisher != other.publisher || prior.content_hash != other.content_hash {
            prop_assert_eq!(
                plan_downgrade(&rec, &other, activated_at_seq, reverse_migration),
                Err(DowngradeRefusal::NotPriorRelease)
            );
        }

        // Journal behind activation -> JournalBehindActivation.
        let current = activated_at_seq.saturating_sub(behind_delta);
        if current < activated_at_seq {
            prop_assert_eq!(
                plan_downgrade(&rec, &prior, current, reverse_migration),
                Err(DowngradeRefusal::JournalBehindActivation {
                    current,
                    activated: activated_at_seq,
                })
            );
        }
    }

    /// `plan_downgrade` follows the exact 4-tier priority order across all
    /// combinations of `since`, `prior_checkpoint_retained`, and `reverse_migration`,
    /// even when `target.display_version` differs from `prior.display_version`.
    #[test]
    fn plan_downgrade_precedence_and_branch_bounds(
        active in arb_release_id(),
        prior in arb_release_id(),
        alt_display in arb_ident(),
        activated_at_seq in 0_u64..=1_000_000_u64,
        since in 0_u64..=10_000_u64,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let current_seq = activated_at_seq.saturating_add(since);
        let actual_since = current_seq.saturating_sub(activated_at_seq);
        let rec = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let target = ReleaseId {
            publisher: prior.publisher,
            content_hash: prior.content_hash,
            display_version: alt_display,
        };

        let got = plan_downgrade(&rec, &target, current_seq, reverse_migration);
        let expected = if actual_since == 0 && prior_checkpoint_retained {
            Ok(DowngradePlan::RestoreCheckpoint {
                checkpoint_seq: activated_at_seq,
            })
        } else if reverse_migration {
            Ok(DowngradePlan::ReverseMigrate {
                carried_entries: actual_since,
            })
        } else if prior_checkpoint_retained {
            Ok(DowngradePlan::RestoreCheckpointAndBranch {
                checkpoint_seq: activated_at_seq,
                branch_first_seq: activated_at_seq.saturating_add(1),
                branch_last_seq: current_seq,
            })
        } else {
            Err(DowngradeRefusal::NoSafePath {
                stranded: actual_since,
            })
        };
        prop_assert_eq!(got, expected);
    }

    /// `ReleaseId` and `ActivationRecord` round-trip through JSON and reject
    /// unknown fields (`#[serde(deny_unknown_fields)]`).
    #[test]
    fn serde_roundtrip_and_deny_unknown_fields(
        active in arb_release_id(),
        prior in prop::option::of(arb_release_id()),
        activated_at_seq in any::<u64>(),
        prior_checkpoint_retained in any::<bool>(),
    ) {
        let rec = ActivationRecord {
            active,
            prior,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let encoded = serde_json::to_vec(&rec)
            .map_err(|err| TestCaseError::fail(format!("encode ActivationRecord: {err}")))?;
        let decoded: ActivationRecord = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode ActivationRecord: {err}")))?;
        prop_assert_eq!(&decoded, &rec);

        let mut val: serde_json::Value = serde_json::from_slice(&encoded)
            .map_err(|err| TestCaseError::fail(format!("parse json: {err}")))?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unexpected_field".to_owned(), serde_json::Value::Bool(true));
        }
        prop_assert!(serde_json::from_value::<ActivationRecord>(val).is_err());
    }
}
