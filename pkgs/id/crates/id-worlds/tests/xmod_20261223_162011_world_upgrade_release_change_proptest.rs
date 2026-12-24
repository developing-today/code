#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests pairing `world::upgrade` and
//! `world::release_change` (`pkgs/id/crates/id-worlds`).
//!
//! Verifies transactional probe-then-commit program upgrades (both with and
//! without guest `migrate` exports, including legacy v1 snapshot promotion and
//! rollback on failure) composed with release identity classification
//! (`classify_release_change`) and post-commit downgrade planning
//! (`plan_downgrade`).

use anyhow::bail;
use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, MAX_PROGRAM_STATE_BYTES, ProgramSnapshot,
    ReleaseChange, ReleaseId, RunningProgram, SNAPSHOT_FORMAT_CURRENT, SNAPSHOT_FORMAT_V1,
    UpgradeOutcome, classify_release_change, plan_downgrade, upgrade_program,
};
use proptest::prelude::*;

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn arb_release() -> impl Strategy<Value = ReleaseId> {
    (arb_ident(), arb_ident(), arb_ident()).prop_map(
        |(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        },
    )
}

proptest! {
    /// Both legacy v1 and current v2 `ProgramSnapshot` encodings round-trip
    /// losslessly, and any single-byte corruption of a current-format snapshot
    /// is rejected by `ProgramSnapshot::decode` and rolls back `upgrade_program`
    /// leaving `RunningProgram` bit-for-bit untouched.
    #[test]
    fn snapshot_roundtrip_and_corruption_rollback(
        state in prop::collection::vec(any::<u8>(), 0..512),
        use_v1 in any::<bool>(),
        corrupt_idx_raw in 0usize..600,
        flip_mask in 1u8..=255u8,
        old_ver in 1u32..100,
        new_ver in 101u32..200,
    ) {
        let format_version = if use_v1 {
            SNAPSHOT_FORMAT_V1
        } else {
            SNAPSHOT_FORMAT_CURRENT
        };
        let snap = ProgramSnapshot {
            format_version,
            state: state.clone(),
        };
        let wire = snap
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = ProgramSnapshot::decode(&wire)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(decoded.format_version, format_version);
        prop_assert_eq!(decoded.state, state);

        // Corrupt a current-format wire buffer and confirm upgrade_program
        // fails without mutating RunningProgram.
        let v2_wire = ProgramSnapshot::new(snap.state)
            .encode()
            .map_err(|err| TestCaseError::fail(format!("v2 encode failed: {err}")))?;
        let idx = corrupt_idx_raw % v2_wire.len();
        let mut corrupted = v2_wire;
        corrupted[idx] ^= flip_mask;
        // Guard against the degenerate case where flipping byte 4 turns a v2
        // header (2) into v1 (1), which is a valid v1 envelope with arbitrary
        // trailing bytes.
        if !(idx == 4 && corrupted[4] == 1) {
            prop_assert!(ProgramSnapshot::decode(&corrupted).is_err());
            let mut program = RunningProgram {
                version: old_ver,
                snapshot: corrupted.clone(),
            };
            let before = program.clone();
            prop_assert!(upgrade_program(&mut program, new_ver, None).is_err());
            prop_assert_eq!(program, before);
        }
    }

    /// Upgrading a running program with a failing `migrate` export or an
    /// oversized migrated output rolls back completely, leaving `version` and
    /// `snapshot` identical to before the attempt; a succeeding `migrate`
    /// commits current-format bytes that decode to the exact migrated payload.
    #[test]
    fn upgrade_probe_then_commit_or_atomic_rollback(
        initial_state in prop::collection::vec(any::<u8>(), 0..256),
        suffix in prop::collection::vec(any::<u8>(), 1..64),
        old_ver in 1u32..500,
        delta in 1u32..50,
        should_fail in any::<bool>(),
    ) {
        let new_ver = old_ver + delta;
        let wire = ProgramSnapshot::new(initial_state.clone())
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let mut program = RunningProgram {
            version: old_ver,
            snapshot: wire,
        };
        let before = program.clone();

        if should_fail {
            let failing_migrate = |_state: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
                bail!("simulated guest migration rejection")
            };
            prop_assert!(upgrade_program(&mut program, new_ver, Some(&failing_migrate)).is_err());
            prop_assert_eq!(program, before);
        } else {
            let suffix_ref = &suffix;
            let ok_migrate = |state: &[u8], from: u32, to: u32| -> anyhow::Result<Vec<u8>> {
                anyhow::ensure!(from == old_ver && to == new_ver, "unexpected versions");
                let mut out = Vec::with_capacity(state.len() + suffix_ref.len());
                out.extend_from_slice(state);
                out.extend_from_slice(suffix_ref);
                Ok(out)
            };
            let outcome = upgrade_program(&mut program, new_ver, Some(&ok_migrate))
                .map_err(|err| TestCaseError::fail(format!("upgrade failed: {err}")))?;
            prop_assert_eq!(outcome, UpgradeOutcome::Migrated);
            prop_assert_eq!(program.version, new_ver);
            let decoded = ProgramSnapshot::decode(&program.snapshot)
                .map_err(|err| TestCaseError::fail(format!("decode committed failed: {err}")))?;
            prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
            let mut expected = initial_state;
            expected.extend_from_slice(&suffix);
            prop_assert_eq!(decoded.state, expected);
        }
    }

    /// Upgrading without a `migrate` export (or when `target_version == version`)
    /// carries state byte-for-byte and promotes legacy v1 snapshots to
    /// `SNAPSHOT_FORMAT_CURRENT`, while `classify_release_change` treats
    /// `(publisher, content_hash)` as the sole artifact identity regardless of
    /// `display_version`.
    #[test]
    fn release_change_classification_and_v1_carry_upgrade(
        state in prop::collection::vec(any::<u8>(), 0..256),
        active in arb_release(),
        proposed in arb_release(),
        old_ver in 1u32..500,
        new_ver in 1u32..500,
    ) {
        let v1_wire = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        }
        .encode()
        .map_err(|err| TestCaseError::fail(format!("v1 encode failed: {err}")))?;
        let mut program = RunningProgram {
            version: old_ver,
            snapshot: v1_wire,
        };
        let outcome = upgrade_program(&mut program, new_ver, None)
            .map_err(|err| TestCaseError::fail(format!("carry upgrade failed: {err}")))?;
        prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
        prop_assert_eq!(program.version, new_ver);
        let decoded = ProgramSnapshot::decode(&program.snapshot)
            .map_err(|err| TestCaseError::fail(format!("decode promoted failed: {err}")))?;
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
        prop_assert_eq!(decoded.state, state);

        let change = classify_release_change(&active, &proposed);
        let expected = if active.publisher != proposed.publisher {
            ReleaseChange::PublisherChanged
        } else if active.content_hash == proposed.content_hash {
            ReleaseChange::SameArtifact
        } else if active.display_version == proposed.display_version {
            ReleaseChange::NewArtifactSameVersion
        } else {
            ReleaseChange::NewVersion
        };
        prop_assert_eq!(change, expected);
    }

    /// Post-commit `plan_downgrade` follows the strict 4-tier safety precedence:
    /// (1) exact checkpoint restore when `since == 0 && prior_checkpoint_retained`,
    /// (2) reverse migration when `reverse_migration == true`,
    /// (3) checkpoint restore + branch when `prior_checkpoint_retained == true`,
    /// (4) refusal with exact `stranded == since` count otherwise.
    #[test]
    fn post_commit_downgrade_plan_precedence_and_upgrade_roundtrip(
        state_a in prop::collection::vec(any::<u8>(), 0..128),
        activated_at_seq in 0u64..10_000,
        entries_since in 0u64..1_000,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let release_a = ReleaseId {
            publisher: "pub-alpha".to_owned(),
            content_hash: "hash-a".to_owned(),
            display_version: "1.0.0".to_owned(),
        };
        let release_b = ReleaseId {
            publisher: "pub-alpha".to_owned(),
            content_hash: "hash-b".to_owned(),
            display_version: "2.0.0".to_owned(),
        };
        let current_seq = activated_at_seq + entries_since;
        let record = ActivationRecord {
            active: release_b,
            prior: Some(release_a.clone()),
            activated_at_seq,
            prior_checkpoint_retained,
        };

        // First perform a real upgrade_program A -> B with reversible XOR tag.
        let mut program = RunningProgram {
            version: 1,
            snapshot: ProgramSnapshot::new(state_a.clone())
                .encode()
                .map_err(|err| TestCaseError::fail(format!("encode a failed: {err}")))?,
        };
        let fwd = |s: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
            Ok(s.iter().map(|b| b ^ 0x5A).collect())
        };
        upgrade_program(&mut program, 2, Some(&fwd))
            .map_err(|err| TestCaseError::fail(format!("fwd upgrade failed: {err}")))?;

        let plan = plan_downgrade(&record, &release_a, current_seq, reverse_migration);
        match (entries_since == 0, prior_checkpoint_retained, reverse_migration) {
            (true, true, _) => {
                prop_assert_eq!(
                    plan,
                    Ok(DowngradePlan::RestoreCheckpoint {
                        checkpoint_seq: activated_at_seq,
                    })
                );
            }
            (_, _, true) => {
                prop_assert_eq!(
                    plan,
                    Ok(DowngradePlan::ReverseMigrate {
                        carried_entries: entries_since,
                    })
                );
                // Executing the reverse migration via upgrade_program restores state_a.
                let rev = |s: &[u8], _from: u32, _to: u32| -> anyhow::Result<Vec<u8>> {
                    Ok(s.iter().map(|b| b ^ 0x5A).collect())
                };
                upgrade_program(&mut program, 1, Some(&rev))
                    .map_err(|err| TestCaseError::fail(format!("rev upgrade failed: {err}")))?;
                let decoded = ProgramSnapshot::decode(&program.snapshot)
                    .map_err(|err| TestCaseError::fail(format!("decode rev failed: {err}")))?;
                prop_assert_eq!(decoded.state, state_a);
            }
            (false, true, false) => {
                prop_assert_eq!(
                    plan,
                    Ok(DowngradePlan::RestoreCheckpointAndBranch {
                        checkpoint_seq: activated_at_seq,
                        branch_first_seq: activated_at_seq + 1,
                        branch_last_seq: current_seq,
                    })
                );
            }
            (_, false, false) => {
                prop_assert_eq!(
                    plan,
                    Err(DowngradeRefusal::NoSafePath {
                        stranded: entries_since,
                    })
                );
            }
        }
    }

    /// `plan_downgrade` refuses whenever `prior` is `None`, when `target` does
    /// not match `prior`'s `(publisher, content_hash)` (even if `display_version`
    /// matches), or when `current_seq < activated_at_seq`. Also verifies that
    /// `MAX_PROGRAM_STATE_BYTES` rejects oversized snapshots cleanly.
    #[test]
    fn downgrade_refusal_guards_on_prior_identity_and_journal_order(
        prior in arb_release(),
        active in arb_release(),
        other_hash in arb_ident(),
        activated_at_seq in 1u64..10_000,
        behind_delta in 1u64..100,
    ) {
        let no_prior = ActivationRecord {
            active: active.clone(),
            prior: None,
            activated_at_seq,
            prior_checkpoint_retained: true,
        };
        prop_assert_eq!(
            plan_downgrade(&no_prior, &prior, activated_at_seq, true),
            Err(DowngradeRefusal::NoPrior)
        );

        let record = ActivationRecord {
            active,
            prior: Some(prior.clone()),
            activated_at_seq,
            prior_checkpoint_retained: true,
        };

        // Journal behind activation always refuses with JournalBehindActivation.
        let behind_seq = activated_at_seq.saturating_sub(behind_delta);
        if behind_seq < activated_at_seq {
            prop_assert_eq!(
                plan_downgrade(&record, &prior, behind_seq, true),
                Err(DowngradeRefusal::JournalBehindActivation {
                    current: behind_seq,
                    activated: activated_at_seq,
                })
            );
        }

        // Different content hash with identical publisher and display_version
        // must refuse as NotPriorRelease.
        if other_hash != prior.content_hash {
            let spoofed = ReleaseId {
                publisher: prior.publisher.clone(),
                content_hash: other_hash,
                display_version: prior.display_version,
            };
            prop_assert_eq!(
                plan_downgrade(&record, &spoofed, activated_at_seq, true),
                Err(DowngradeRefusal::NotPriorRelease)
            );
        }

        // Oversized snapshot state (> MAX_PROGRAM_STATE_BYTES) is rejected.
        let oversized = ProgramSnapshot::new(vec![0u8; MAX_PROGRAM_STATE_BYTES + 1]);
        prop_assert!(oversized.encode().is_err());
    }
}
