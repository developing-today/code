//! Cross-module property-based tests for `world_functions`, `world_function_tick`,
//! and `world_export` (Run 20261224-195251, Refs #20785).

use id_worlds::world::{ModuleProvenance, ReplicationCursor};
use id_worlds::world_cache::artifact_hash;
use id_worlds::world_compile::{
    FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape,
};
use id_worlds::world_export::{
    CustodySet, EXPORT_FORMAT, ExportManifest, ExportSetKind, VerifiedExportSet, check_set_chain,
    prune_export_sets,
};
use id_worlds::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, RejectionReason, RestoreOutcome,
};
use proptest::prelude::*;

fn make_interface(name: &str, schema: &str) -> FunctionInterface {
    FunctionInterface::new(
        name.to_owned(),
        FunctionShape {
            input: "Str".to_owned(),
            output: "Str".to_owned(),
            state_schema: schema.to_owned(),
        },
        vec!["Clock".to_owned()],
    )
}

fn make_artifact(interface: FunctionInterface, module_bytes: &[u8]) -> FunctionArtifact {
    FunctionArtifact {
        function: interface.function().to_owned(),
        module: module_bytes.to_vec(),
        diagnostics: String::new(),
        provenance: ModuleProvenance::Artifact,
        module_hash: artifact_hash(module_bytes),
        interface_hash: interface.interface_hash(),
        interface,
    }
}

fn make_verified_set(
    world: &str,
    source: &str,
    header_version: u32,
    set_kind: ExportSetKind,
    base_ordinal: u64,
    entries: u64,
    before_digest: [u8; 32],
    after_digest: [u8; 32],
) -> VerifiedExportSet {
    VerifiedExportSet {
        manifest: ExportManifest {
            format: EXPORT_FORMAT.to_owned(),
            world: world.to_owned(),
            source: source.to_owned(),
            header_version,
            entries,
            journal_digest: "0".repeat(64),
            nonce: "1".repeat(32),
            set_kind,
            base_ordinal,
        },
        cursor_before: ReplicationCursor {
            ordinal: base_ordinal,
            digest: before_digest,
        },
        cursor_after: ReplicationCursor {
            ordinal: entries,
            digest: after_digest,
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn function_registry_version_monotonicity_and_active_isolation(
        user in "[a-z]{3,10}",
        name in "[a-z]{3,10}",
        ops in proptest::collection::vec((0u8..=4u8, any::<u8>()), 1..24),
    ) {
        let iface_v1 = make_interface(&name, "schema-v1");
        let iface_bad = make_interface(&name, "schema-mismatch");
        let mut reg = FunctionRegistry::new();

        // Publish before expectation must fail without consuming a version.
        let pre_err = reg.publish(
            &user,
            &name,
            &make_artifact(iface_v1.clone(), b"\0asm-pre"),
            InstantiateOutcome::Ready,
        );
        prop_assert!(matches!(pre_err, Err(RejectionReason::NoExpectation { .. })), "assertion failed");
        prop_assert!(reg.published(&user, &name).is_empty());

        prop_assert_eq!(reg.set_expectation(&user, FunctionBinding::expecting(&iface_v1)), 1);

        let mut prior_published_len = 0usize;
        for (step, (kind, payload_byte)) in ops.into_iter().enumerate() {
            let bytes = [0u8, b'a', b's', b'm', step as u8, payload_byte];
            match kind {
                0 => {
                    let art = make_artifact(iface_v1.clone(), &bytes);
                    let res = reg.publish(&user, &name, &art, InstantiateOutcome::Ready);
                    prop_assert!(res.is_ok());
                    prop_assert_eq!(reg.published(&user, &name).len(), prior_published_len + 1);
                    prior_published_len += 1;
                }
                1 => {
                    let prev_active = reg.resolve(&user, &name).cloned();
                    let prev_pending = reg.pending(&user, &name).cloned();
                    let art = make_artifact(iface_bad.clone(), &bytes);
                    let res = reg.publish(&user, &name, &art, InstantiateOutcome::Ready);
                    prop_assert!(res.is_err());
                    prop_assert_eq!(reg.published(&user, &name).len(), prior_published_len);
                    prop_assert_eq!(reg.resolve(&user, &name).cloned(), prev_active);
                    prop_assert_eq!(reg.pending(&user, &name).cloned(), prev_pending);
                }
                2 => {
                    let prev_active = reg.resolve(&user, &name).cloned();
                    let art = make_artifact(iface_v1.clone(), &bytes);
                    let res = reg.publish(
                        &user,
                        &name,
                        &art,
                        InstantiateOutcome::Trapped {
                            message: "init trap".to_owned(),
                        },
                    );
                    prop_assert!(matches!(res, Err(RejectionReason::InitTrap { .. })), "assertion failed");
                    prop_assert_eq!(reg.published(&user, &name).len(), prior_published_len);
                    prop_assert_eq!(reg.resolve(&user, &name).cloned(), prev_active);
                }
                3 => {
                    let outcome = reg.tick_boundary(&user, &name, |_| RestoreOutcome::Restored);
                    prop_assert!(matches!(outcome, BoundaryOutcome::NothingPending | BoundaryOutcome::Activated { .. }), "assertion failed");
                    prop_assert!(reg.pending(&user, &name).is_none());
                }
                _ => {
                    let prev_active = reg.resolve(&user, &name).cloned();
                    let had_active = prev_active.is_some();
                    let had_pending = reg.pending(&user, &name).is_some();
                    let outcome = reg.tick_boundary(&user, &name, |_| RestoreOutcome::Failed {
                        message: "restore failed".to_owned(),
                    });
                    if had_active && had_pending {
                        prop_assert!(matches!(
                            outcome,
                            BoundaryOutcome::Rejected {
                                reason: RejectionReason::RestoreFailed { .. },
                                ..
                            }
                        ), "assertion failed");
                        prop_assert_eq!(reg.resolve(&user, &name).cloned(), prev_active);
                    }
                }
            }
        }

        // Monotonic 1..=N versions
        for (idx, pv) in reg.published(&user, &name).iter().enumerate() {
            prop_assert_eq!(pv.version, (idx + 1) as u64);
        }

        // Serde round-trip fidelity
        let json = match serde_json::to_string(&reg) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("serialize failed: {e}"))),
        };
        let roundtrip: FunctionRegistry = match serde_json::from_str(&json) {
            Ok(r) => r,
            Err(e) => return Err(TestCaseError::fail(format!("deserialize failed: {e}"))),
        };
        prop_assert_eq!(roundtrip, reg);
    }

    #[test]
    fn function_registry_stale_expectation_drops_pending(
        user in "[a-z]{3,10}",
        name in "[a-z]{3,10}",
    ) {
        let v1 = make_interface(&name, "schema-1");
        let v2 = make_interface(&name, "schema-2");
        let mut reg = FunctionRegistry::new();
        reg.set_expectation(&user, FunctionBinding::expecting(&v1));
        prop_assert!(
            reg.publish(&user, &name, &make_artifact(v1, b"\0asm-1"), InstantiateOutcome::Ready)
                .is_ok()
        );
        prop_assert!(reg.pending(&user, &name).is_some());

        prop_assert_eq!(reg.set_expectation(&user, FunctionBinding::expecting(&v2)), 2);
        prop_assert!(reg.pending(&user, &name).is_none());
        prop_assert!(reg.rejections(&user, &name).iter().any(|r| {
            matches!(r.reason, RejectionReason::StaleExpectation { expectation: 2, .. })
        }), "assertion failed");
        prop_assert_eq!(
            reg.tick_boundary(&user, &name, |_| RestoreOutcome::Restored),
            BoundaryOutcome::NothingPending
        );
    }

    #[test]
    fn export_manifest_serde_and_set_chain_integrity(
        world in "[a-z0-9_-]{3,12}",
        header_version in 1u32..=4u32,
        deltas in proptest::collection::vec(1u64..=50u64, 1..6),
    ) {
        let source = "a".repeat(64);
        let mut sets = Vec::with_capacity(deltas.len());
        let mut ord = 0u64;
        let mut prev_digest = [0u8; 32];
        for (idx, delta) in deltas.iter().enumerate() {
            let next_ord = ord + *delta;
            let mut next_digest = [0u8; 32];
            next_digest[0] = (idx as u8).wrapping_add(1);
            next_digest[1] = (*delta as u8).wrapping_add(7);
            let kind = if idx == 0 {
                ExportSetKind::Snapshot
            } else {
                ExportSetKind::Incremental
            };
            let vs = make_verified_set(
                &world,
                &source,
                header_version,
                kind,
                ord,
                next_ord,
                prev_digest,
                next_digest,
            );
            // ExportManifest serde round-trip
            let json = match serde_json::to_string(&vs.manifest) {
                Ok(s) => s,
                Err(e) => return Err(TestCaseError::fail(format!("manifest json: {e}"))),
            };
            let decoded: ExportManifest = match serde_json::from_str(&json) {
                Ok(m) => m,
                Err(e) => return Err(TestCaseError::fail(format!("manifest parse: {e}"))),
            };
            prop_assert_eq!(decoded, vs.manifest.clone());

            sets.push(vs);
            ord = next_ord;
            prev_digest = next_digest;
        }

        prop_assert!(check_set_chain(&[]).is_err());
        prop_assert!(check_set_chain(&sets).is_ok());

        // Starting with an Incremental set must be rejected.
        let mut bad_start = sets.clone();
        bad_start[0].manifest.set_kind = ExportSetKind::Incremental;
        prop_assert!(check_set_chain(&bad_start).is_err());

        // Breaking chain digest or base_ordinal on a multi-set chain must fail.
        if sets.len() >= 2 {
            let mut bad_digest = sets.clone();
            bad_digest[1].cursor_before.digest[0] ^= 0xff;
            prop_assert!(check_set_chain(&bad_digest).is_err());

            let mut bad_ord = sets.clone();
            bad_ord[1].manifest.base_ordinal += 1;
            prop_assert!(check_set_chain(&bad_ord).is_err());

            let mut bad_world = sets;
            bad_world[1].manifest.world = format!("{world}-other");
            prop_assert!(check_set_chain(&bad_world).is_err());
        }
    }

    #[test]
    fn prune_export_sets_preserves_live_chain_and_rollback_snapshots(
        raw_sets in proptest::collection::vec((any::<bool>(), 0u64..=30u64, 0u64..=40u64), 0..16),
        keep_snapshots in 0usize..=5usize,
    ) {
        let sets: Vec<CustodySet> = raw_sets
            .into_iter()
            .enumerate()
            .map(|(idx, (is_snap, base, entries))| CustodySet {
                name: format!("set-{idx:02}.export"),
                set_kind: if is_snap {
                    ExportSetKind::Snapshot
                } else {
                    ExportSetKind::Incremental
                },
                base_ordinal: if is_snap && idx % 3 == 0 { 0 } else { base },
                entries,
            })
            .collect();

        let deletable = prune_export_sets(&sets, keep_snapshots);

        // Output is sorted.
        for pair in deletable.windows(2) {
            prop_assert!(pair[0] <= pair[1]);
        }

        let valid_snaps: Vec<&CustodySet> = sets
            .iter()
            .filter(|s| s.set_kind == ExportSetKind::Snapshot && s.base_ordinal == 0 && s.entries >= s.base_ordinal)
            .collect();

        if valid_snaps.is_empty() {
            prop_assert!(deletable.is_empty());
        } else {
            let max_snap_entries = valid_snaps.iter().map(|s| s.entries).max().unwrap_or(0);
            for s in &sets {
                if s.entries < s.base_ordinal {
                    // Malformed sets are never auto-deleted.
                    prop_assert!(!deletable.contains(&s.name));
                }
                if s.entries > max_snap_entries {
                    // Live chain past newest snapshot is never deleted.
                    prop_assert!(!deletable.contains(&s.name));
                }
                if s.set_kind == ExportSetKind::Snapshot && s.base_ordinal == 0 && s.entries == max_snap_entries {
                    // Newest valid snapshot is never deleted.
                    prop_assert!(!deletable.contains(&s.name));
                }
            }
        }
    }
}

#[cfg(feature = "sandbox-exec")]
proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn binding_record_serde_and_strike_limit_invariants(
        strikes in any::<u32>(),
        suspended in any::<bool>(),
    ) {
        use id_worlds::world_function_tick::{BindingRecord, DEFAULT_STRIKE_LIMIT, OutcomeRow};

        prop_assert_eq!(DEFAULT_STRIKE_LIMIT, 3);
        prop_assert_ne!(OutcomeRow::NotPublished, OutcomeRow::Suspended);

        let rec = BindingRecord { strikes, suspended };
        let json = match serde_json::to_string(&rec) {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("record json: {e}"))),
        };
        let decoded: BindingRecord = match serde_json::from_str(&json) {
            Ok(r) => r,
            Err(e) => return Err(TestCaseError::fail(format!("record parse: {e}"))),
        };
        prop_assert_eq!(decoded, rec);
    }
}
