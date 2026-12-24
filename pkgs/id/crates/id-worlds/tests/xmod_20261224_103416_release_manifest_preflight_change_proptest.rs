//! Cross-module property-based tests for `release_manifest`, `release_preflight`,
//! and `world::release_change` (`id-worlds` audit batch `20261224-103416`).

use id_worlds::release_manifest::{
    JournalFormatWindow, check_journal_version, current_release_manifest,
};
use id_worlds::release_preflight::{VerifiedRelease, verify_active_release};
use id_worlds::world::release_change::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
    classify_release_change, plan_downgrade,
};
use proptest::prelude::*;

fn arb_release_id() -> impl Strategy<Value = ReleaseId> {
    (
        "[a-z0-9]{4,12}",
        "[0-9a-f]{16,32}",
        "[0-9]\\.[0-9]\\.[0-9]",
    )
        .prop_map(|(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `JournalFormatWindow::contains` and `check` agree across arbitrary windows
    /// and versions, and `current_release_manifest` serializes cleanly to JSON.
    #[test]
    fn prop_release_manifest_journal_window_invariants(
        min_read in 1u32..=20u32,
        span in 0u32..=20u32,
        version in 0u32..=50u32,
    ) {
        let max_read = min_read.saturating_add(span);
        let window = JournalFormatWindow {
            min_read,
            max_read,
            new_journal_version: min_read,
            max_write: max_read,
        };
        let inside = version >= min_read && version <= max_read;
        prop_assert_eq!(window.contains(version), inside);
        match window.check(version) {
            Ok(()) => prop_assert!(inside),
            Err(err) => {
                prop_assert!(!inside);
                prop_assert_eq!(err.version, version);
                prop_assert_eq!(err.window, window);
            }
        }

        let current = JournalFormatWindow::current();
        prop_assert!(current.min_read <= current.max_read);
        prop_assert!(check_journal_version(current.min_read).is_ok());
        prop_assert!(check_journal_version(current.max_read).is_ok());
        if current.max_read < u32::MAX {
            prop_assert!(check_journal_version(current.max_read.saturating_add(1)).is_err());
        }

        let manifest = current_release_manifest();
        let json = manifest
            .to_json()
            .map_err(|err| TestCaseError::fail(format!("manifest to_json failed: {err}")))?;
        prop_assert!(json.contains("journal_format"));
    }

    /// `verify_active_release` fails closed when provenance is absent, and
    /// `VerifiedRelease` matching helpers enforce exact identity equality.
    #[test]
    fn prop_release_preflight_fail_closed_and_join_matching(
        module_hash in "[0-9a-f]{16,64}",
        release_identity in "[0-9a-f]{16,64}",
        publisher in "[0-9a-f]{16,64}",
        other_hash in "[0-9a-f]{16,64}",
    ) {
        let err = verify_active_release(&module_hash, None);
        prop_assert!(err.is_err());
        if let Err(unverified) = err {
            prop_assert!(!unverified.reason().is_empty());
            prop_assert!(format!("{unverified}").contains("release unavailable:"), "expected match");
        }

        let verified = VerifiedRelease {
            module_hash: module_hash.clone(),
            release_identity: release_identity.clone(),
            publisher: publisher.clone(),
        };
        prop_assert!(verified.matches_join(&module_hash, &release_identity));
        prop_assert!(verified.is_published_by(&publisher));
        if other_hash != module_hash {
            prop_assert!(!verified.matches_join(&other_hash, &release_identity));
        }
    }

    /// `classify_release_change` partitions pairs of `ReleaseId` into 4 exact
    /// categories, and `ReleaseId` round-trips through JSON.
    #[test]
    fn prop_classify_release_change_partition(
        active in arb_release_id(),
        proposed in arb_release_id(),
    ) {
        let class = classify_release_change(&active, &proposed);
        if active.publisher != proposed.publisher {
            prop_assert_eq!(class, ReleaseChange::PublisherChanged);
        } else if active.content_hash == proposed.content_hash {
            prop_assert_eq!(class, ReleaseChange::SameArtifact);
        } else if active.display_version == proposed.display_version {
            prop_assert_eq!(class, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(class, ReleaseChange::NewVersion);
        }

        let json = serde_json::to_string(&active)
            .map_err(|err| TestCaseError::fail(format!("ReleaseId serialize failed: {err}")))?;
        let decoded: ReleaseId = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("ReleaseId deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, active);
    }

    /// `plan_downgrade` enforces prior-release identity, monotonic journal sequence,
    /// and safe downgrade paths without stranding entries.
    #[test]
    fn prop_plan_downgrade_state_machine(
        active in arb_release_id(),
        prior in arb_release_id(),
        activated_at_seq in 10u64..=10_000u64,
        delta in 0u64..=500u64,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        // Missing prior must refuse with NoPrior.
        let no_prior_rec = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained,
        };
        prop_assert_eq!(
            plan_downgrade(&no_prior_rec, &prior, activated_at_seq, reverse_migration),
            Err(DowngradeRefusal::NoPrior)
        );

        let rec = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained,
        };

        // Sequence behind activation must refuse with JournalBehindActivation.
        let behind_seq = activated_at_seq.saturating_sub(1);
        prop_assert_eq!(
            plan_downgrade(&rec, &prior, behind_seq, reverse_migration),
            Err(DowngradeRefusal::JournalBehindActivation {
                current: behind_seq,
                activated: activated_at_seq,
            })
        );

        // Valid target at current_seq >= activated_at_seq.
        let current_seq = activated_at_seq.saturating_add(delta);
        let plan = plan_downgrade(&rec, &prior, current_seq, reverse_migration);
        if delta == 0 && prior_checkpoint_retained {
            prop_assert_eq!(
                plan,
                Ok(DowngradePlan::RestoreCheckpoint {
                    checkpoint_seq: activated_at_seq,
                })
            );
        } else if reverse_migration {
            prop_assert_eq!(
                plan,
                Ok(DowngradePlan::ReverseMigrate {
                    carried_entries: delta,
                })
            );
        } else if prior_checkpoint_retained {
            prop_assert_eq!(
                plan,
                Ok(DowngradePlan::RestoreCheckpointAndBranch {
                    checkpoint_seq: activated_at_seq,
                    branch_first_seq: activated_at_seq.saturating_add(1),
                    branch_last_seq: current_seq,
                })
            );
        } else {
            prop_assert_eq!(plan, Err(DowngradeRefusal::NoSafePath { stranded: delta }));
        }
    }
}
