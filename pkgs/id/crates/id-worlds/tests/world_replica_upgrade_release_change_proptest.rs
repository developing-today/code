//! Property-based tests for `world::upgrade`, `world::release_change`, and
//! `world::replica` journal admission invariants (`id-worlds`, Refs #20785).

use id_worlds::world::{
    ActivationRecord, DowngradePlan, DowngradeRefusal, JournalEntry, MAX_JOURNAL_VERSION,
    ProgramSnapshot, ReleaseChange, ReleaseId, RunningProgram, SNAPSHOT_FORMAT_CURRENT,
    SNAPSHOT_FORMAT_V1, SNAPSHOT_MAGIC, UpgradeOutcome, classify_release_change,
    parse_replica_journal, plan_downgrade, upgrade_program,
};
use proptest::prelude::*;

fn arb_non_empty_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,23}".prop_map(String::from)
}

fn arb_release_id() -> impl Strategy<Value = ReleaseId> {
    (arb_non_empty_id(), arb_non_empty_id(), arb_non_empty_id()).prop_map(
        |(publisher, content_hash, display_version)| ReleaseId {
            publisher,
            content_hash,
            display_version,
        },
    )
}

proptest! {
    #[test]
    fn program_snapshot_v1_and_v2_roundtrip_and_tamper_detection(
        state in prop::collection::vec(any::<u8>(), 0..=4096),
        flip_pos_raw in any::<usize>(),
        flip_mask in 1_u8..=u8::MAX,
    ) {
        let v1 = ProgramSnapshot {
            format_version: SNAPSHOT_FORMAT_V1,
            state: state.clone(),
        };
        let v1_wire = match v1.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("v1 encode failed: {err}"))),
        };
        prop_assert_eq!(v1_wire.len(), 5 + state.len());
        let v1_decoded = match ProgramSnapshot::decode(&v1_wire) {
            Ok(decoded) => decoded,
            Err(err) => return Err(TestCaseError::fail(format!("v1 decode failed: {err}"))),
        };
        prop_assert_eq!(v1_decoded, v1);

        let v2 = ProgramSnapshot::new(state.clone());
        let v2_wire = match v2.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("v2 encode failed: {err}"))),
        };
        prop_assert_eq!(v2_wire.len(), 14 + state.len());
        let v2_decoded = match ProgramSnapshot::decode(&v2_wire) {
            Ok(decoded) => decoded,
            Err(err) => return Err(TestCaseError::fail(format!("v2 decode failed: {err}"))),
        };
        prop_assert_eq!(v2_decoded, v2);

        // Single-byte tamper anywhere in v2 wire bytes must fail decode.
        let mut tampered = v2_wire.clone();
        let idx = flip_pos_raw % tampered.len();
        tampered[idx] ^= flip_mask;
        // Guard against the single case where flipping byte 4 turns v2's byte (2) into v1 (1),
        // which is syntactically a valid v1 envelope with the remaining bytes as opaque payload.
        if !(idx == 4 && tampered[4] == 1) {
            prop_assert!(ProgramSnapshot::decode(&tampered).is_err());
        }

        // Truncating any non-empty suffix from v2 must fail decode.
        let truncated = &v2_wire[..v2_wire.len() - 1];
        prop_assert!(ProgramSnapshot::decode(truncated).is_err());
    }

    #[test]
    fn program_snapshot_rejects_unsupported_versions_and_bad_magic(
        version in any::<u16>().prop_filter("unsupported version", |v| {
            *v != SNAPSHOT_FORMAT_V1 && *v != SNAPSHOT_FORMAT_CURRENT
        }),
        bad_magic in any::<[u8; 4]>().prop_filter("non-magic header", |m| *m != SNAPSHOT_MAGIC),
        tail in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let snap = ProgramSnapshot {
            format_version: version,
            state: tail.clone(),
        };
        prop_assert!(snap.encode().is_err());

        let mut wire = Vec::with_capacity(4 + tail.len());
        wire.extend_from_slice(&bad_magic);
        wire.extend_from_slice(&tail);
        prop_assert!(ProgramSnapshot::decode(&wire).is_err());
    }

    #[test]
    fn upgrade_program_probe_then_commit_and_atomic_rollback(
        initial_state in prop::collection::vec(any::<u8>(), 0..=1024),
        migrated_suffix in prop::collection::vec(any::<u8>(), 0..=256),
        use_v1_initial in any::<bool>(),
        from_version in any::<u32>(),
        to_version in any::<u32>(),
    ) {
        let init_snap = ProgramSnapshot {
            format_version: if use_v1_initial {
                SNAPSHOT_FORMAT_V1
            } else {
                SNAPSHOT_FORMAT_CURRENT
            },
            state: initial_state.clone(),
        };
        let init_wire = match init_snap.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("initial encode failed: {err}"))),
        };

        // 1. No migrate export: carries state unchanged and refreshes wire format to current.
        let mut carried = RunningProgram {
            version: from_version,
            snapshot: init_wire.clone(),
        };
        let outcome = match upgrade_program(&mut carried, to_version, None) {
            Ok(outcome) => outcome,
            Err(err) => return Err(TestCaseError::fail(format!("carry upgrade failed: {err}"))),
        };
        prop_assert_eq!(outcome, UpgradeOutcome::CarriedUnchanged);
        prop_assert_eq!(carried.version, to_version);
        let decoded = match ProgramSnapshot::decode(&carried.snapshot) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("decode after carry failed: {err}"))),
        };
        prop_assert_eq!(decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
        prop_assert_eq!(decoded.state, initial_state.clone());

        // 2. Succeeding migrate export: migrates iff version changes.
        let mut migrated = RunningProgram {
            version: from_version,
            snapshot: init_wire.clone(),
        };
        let suffix_clone = migrated_suffix.clone();
        let migrate_ok = move |old: &[u8], old_v: u32, new_v: u32| -> anyhow::Result<Vec<u8>> {
            let mut next = Vec::with_capacity(old.len() + suffix_clone.len() + 8);
            next.extend_from_slice(&old_v.to_le_bytes());
            next.extend_from_slice(&new_v.to_le_bytes());
            next.extend_from_slice(old);
            next.extend_from_slice(&suffix_clone);
            Ok(next)
        };
        let outcome_ok = match upgrade_program(&mut migrated, to_version, Some(&migrate_ok)) {
            Ok(outcome) => outcome,
            Err(err) => return Err(TestCaseError::fail(format!("migrate upgrade failed: {err}"))),
        };
        prop_assert_eq!(migrated.version, to_version);
        let migrated_decoded = match ProgramSnapshot::decode(&migrated.snapshot) {
            Ok(snap) => snap,
            Err(err) => return Err(TestCaseError::fail(format!("decode migrated failed: {err}"))),
        };
        prop_assert_eq!(migrated_decoded.format_version, SNAPSHOT_FORMAT_CURRENT);
        if from_version == to_version {
            prop_assert_eq!(outcome_ok, UpgradeOutcome::CarriedUnchanged);
            prop_assert_eq!(migrated_decoded.state, initial_state);
        } else {
            prop_assert_eq!(outcome_ok, UpgradeOutcome::Migrated);
            let mut expected = Vec::with_capacity(initial_state.len() + migrated_suffix.len() + 8);
            expected.extend_from_slice(&from_version.to_le_bytes());
            expected.extend_from_slice(&to_version.to_le_bytes());
            expected.extend_from_slice(&initial_state);
            expected.extend_from_slice(&migrated_suffix);
            prop_assert_eq!(migrated_decoded.state, expected);
        }

        // 3. Failing migrate export when version changes: rolls back bit-for-bit.
        if from_version != to_version {
            let mut rolled_back = RunningProgram {
                version: from_version,
                snapshot: init_wire.clone(),
            };
            let before = rolled_back.clone();
            let migrate_fail = |_: &[u8], _: u32, _: u32| -> anyhow::Result<Vec<u8>> {
                anyhow::bail!("simulated migration refusal")
            };
            prop_assert!(upgrade_program(&mut rolled_back, to_version, Some(&migrate_fail)).is_err());
            prop_assert_eq!(rolled_back, before);
        }
    }

    #[test]
    fn classify_release_change_partition_and_symmetry(
        active in arb_release_id(),
        proposed in arb_release_id(),
    ) {
        prop_assert_eq!(
            classify_release_change(&active, &active),
            ReleaseChange::SameArtifact
        );

        let forward = classify_release_change(&active, &proposed);
        let backward = classify_release_change(&proposed, &active);

        if active.publisher != proposed.publisher {
            prop_assert_eq!(forward, ReleaseChange::PublisherChanged);
            prop_assert_eq!(backward, ReleaseChange::PublisherChanged);
        } else if active.content_hash == proposed.content_hash {
            prop_assert_eq!(forward, ReleaseChange::SameArtifact);
            prop_assert_eq!(backward, ReleaseChange::SameArtifact);
        } else if active.display_version == proposed.display_version {
            prop_assert_eq!(forward, ReleaseChange::NewArtifactSameVersion);
            prop_assert_eq!(backward, ReleaseChange::NewArtifactSameVersion);
        } else {
            prop_assert_eq!(forward, ReleaseChange::NewVersion);
            prop_assert_eq!(backward, ReleaseChange::NewVersion);
        }
    }

    #[test]
    fn plan_downgrade_priority_order_and_refusals(
        active in arb_release_id(),
        prior in prop::option::of(arb_release_id()),
        alt_target in arb_release_id(),
        use_prior_as_target in any::<bool>(),
        activated_at_seq in 0_u64..10_000,
        current_seq in 0_u64..10_000,
        prior_checkpoint_retained in any::<bool>(),
        reverse_migration in any::<bool>(),
    ) {
        let record = ActivationRecord {
            active,
            prior: prior.clone(),
            activated_at_seq,
            prior_checkpoint_retained,
        };
        let target = if use_prior_as_target {
            prior.clone().unwrap_or(alt_target)
        } else {
            alt_target
        };

        let result = plan_downgrade(&record, &target, current_seq, reverse_migration);

        match &record.prior {
            None => {
                prop_assert_eq!(result.clone(), Err(DowngradeRefusal::NoPrior));
            }
            Some(expected_prior) => {
                if classify_release_change(expected_prior, &target) != ReleaseChange::SameArtifact {
                    prop_assert_eq!(result.clone(), Err(DowngradeRefusal::NotPriorRelease));
                } else if current_seq < activated_at_seq {
                    prop_assert_eq!(
                        result.clone(),
                        Err(DowngradeRefusal::JournalBehindActivation {
                            current: current_seq,
                            activated: activated_at_seq,
                        })
                    );
                } else {
                    let since = current_seq - activated_at_seq;
                    if since == 0 && prior_checkpoint_retained {
                        prop_assert_eq!(
                            result.clone(),
                            Ok(DowngradePlan::RestoreCheckpoint {
                                checkpoint_seq: activated_at_seq,
                            })
                        );
                    } else if reverse_migration {
                        prop_assert_eq!(
                            result.clone(),
                            Ok(DowngradePlan::ReverseMigrate {
                                carried_entries: since,
                            })
                        );
                    } else if prior_checkpoint_retained {
                        prop_assert_eq!(
                            result.clone(),
                            Ok(DowngradePlan::RestoreCheckpointAndBranch {
                                checkpoint_seq: activated_at_seq,
                                branch_first_seq: activated_at_seq.saturating_add(1),
                                branch_last_seq: current_seq,
                            })
                        );
                    } else {
                        prop_assert_eq!(
                            result.clone(),
                            Err(DowngradeRefusal::NoSafePath { stranded: since })
                        );
                    }
                }
            }
        }

        // JSON round-trip of ActivationRecord and Result payload.
        let encoded_rec = match serde_json::to_string(&record) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("record serialize failed: {err}"))),
        };
        let decoded_rec: ActivationRecord = match serde_json::from_str(&encoded_rec) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("record deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded_rec, record);

        match result {
            Ok(plan) => {
                let json = match serde_json::to_string(&plan) {
                    Ok(s) => s,
                    Err(err) => return Err(TestCaseError::fail(format!("plan serialize failed: {err}"))),
                };
                let back: DowngradePlan = match serde_json::from_str(&json) {
                    Ok(p) => p,
                    Err(err) => return Err(TestCaseError::fail(format!("plan deserialize failed: {err}"))),
                };
                prop_assert_eq!(back, plan);
            }
            Err(refusal) => {
                let json = match serde_json::to_string(&refusal) {
                    Ok(s) => s,
                    Err(err) => return Err(TestCaseError::fail(format!("refusal serialize failed: {err}"))),
                };
                let back: DowngradeRefusal = match serde_json::from_str(&json) {
                    Ok(r) => r,
                    Err(err) => return Err(TestCaseError::fail(format!("refusal deserialize failed: {err}"))),
                };
                prop_assert_eq!(back, refusal);
            }
        }
    }

    #[test]
    fn parse_replica_journal_valid_header_and_rejection_invariants(
        world_id in arb_non_empty_id(),
        other_world_id in arb_non_empty_id(),
        version in 1_u32..=MAX_JOURNAL_VERSION,
        future_offset in 1_u32..=100,
    ) {
        let header = JournalEntry::Created {
            world_id: world_id.clone(),
            version,
        };
        let line = match serde_json::to_string(&header) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("header serialize failed: {err}"))),
        };
        let valid_bytes = format!("{line}\n");

        // Valid single-line journal parses cleanly.
        let parsed = match parse_replica_journal(valid_bytes.as_bytes(), &world_id) {
            Ok(entries) => entries,
            Err(err) => return Err(TestCaseError::fail(format!("valid journal failed: {err}"))),
        };
        prop_assert_eq!(parsed.len(), 1);

        // Missing trailing newline is refused.
        prop_assert!(parse_replica_journal(line.as_bytes(), &world_id).is_err());

        // Empty journal is refused.
        prop_assert!(parse_replica_journal(b"", &world_id).is_err());

        // Duplicate Created header is refused.
        let doubled = format!("{line}\n{line}\n");
        prop_assert!(parse_replica_journal(doubled.as_bytes(), &world_id).is_err());

        // Mismatched world_id is refused.
        if other_world_id != world_id {
            prop_assert!(parse_replica_journal(valid_bytes.as_bytes(), &other_world_id).is_err());
        }

        // Version 0 and > MAX_JOURNAL_VERSION are refused.
        let v0 = JournalEntry::Created {
            world_id: world_id.clone(),
            version: 0,
        };
        let v0_line = match serde_json::to_string(&v0) {
            Ok(s) => format!("{s}\n"),
            Err(err) => return Err(TestCaseError::fail(format!("v0 serialize failed: {err}"))),
        };
        prop_assert!(parse_replica_journal(v0_line.as_bytes(), &world_id).is_err());

        let v_hi = JournalEntry::Created {
            world_id: world_id.clone(),
            version: MAX_JOURNAL_VERSION.saturating_add(future_offset),
        };
        let v_hi_line = match serde_json::to_string(&v_hi) {
            Ok(s) => format!("{s}\n"),
            Err(err) => return Err(TestCaseError::fail(format!("v_hi serialize failed: {err}"))),
        };
        prop_assert!(parse_replica_journal(v_hi_line.as_bytes(), &world_id).is_err());
    }
}
