//! Defensive offline-replay adversarial tests for `id_store::app_graph_sync`.
//!
//! Exercises snapshot parser bounds (oversize record counts, oversize lines, bad
//! tab field counts, empty fields, NUL/DEL control characters, JSON canonical
//! deduplication), forged conflict-marker and cross-namespace filtering during
//! reconciliation, deterministic logical-clock dominance and `u64::MAX` tiebreak,
//! idempotent revision replay and cross-graph isolation in
//! `apply_reconciled_to_index_and_bridge`, and cross-app `JoinQuery` read-policy
//! enforcement.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_core::graph::live_sub::HostConfig;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::app_graph_sync::{
    AppGraphSyncError, CONFLICT_PREDICATE, FlagshipApp, MAX_LINE_BYTES, MAX_RECORDS_PER_SNAPSHOT,
    ParsedTriple, ReconciledGraph, ReplicaSnapshot, app_graph_id,
    apply_reconciled_to_index_and_bridge, cross_app_vault_bookmark_join, legacy_obsidian_graph_id,
    parse_app_graph_records, query_cross_app_links, reconcile_app_snapshots,
};
use id_store::graph_index::GraphIndex;
use id_store::graph_live_sub::GraphLiveSubBridge;
use id_store::graph_query_ir::QueryError;

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn temp_index_path(tag: &str) -> PathBuf {
    let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "id-app-graph-sync-adv-{tag}-{}-{seq}.redb",
        std::process::id()
    ))
}

struct ScopedPolicy {
    allowed: BTreeSet<[u8; 32]>,
}

impl GraphReadPolicy for ScopedPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        1
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

#[test]
fn offline_replay_parse_rejects_oversize_bad_fields_empty_fields_and_control_bytes()
-> Result<(), String> {
    // Exceeding MAX_RECORDS_PER_SNAPSHOT must fail closed with TooManyRecords.
    let mut too_many = String::new();
    for i in 0..=MAX_RECORDS_PER_SNAPSHOT {
        too_many.push_str(&format!("id.checklist/v1:item:{i}\tdone\tfalse\n"));
    }
    assert!(matches!(
        parse_app_graph_records(FlagshipApp::Checklist, &too_many),
        Err(AppGraphSyncError::TooManyRecords)
    ));

    // Exceeding MAX_LINE_BYTES on line 1 must fail closed with LineTooLong { line: 1 }.
    let long_val = "x".repeat(MAX_LINE_BYTES);
    let long_line = format!("id.checklist/v1:item:1\ttext\t\"{long_val}\"");
    assert!(matches!(
        parse_app_graph_records(FlagshipApp::Checklist, &long_line),
        Err(AppGraphSyncError::LineTooLong { line: 1 })
    ));

    // 2-field and 4-field tab rows must fail closed with BadFieldCount { line: 1 }.
    assert!(matches!(
        parse_app_graph_records(FlagshipApp::Checklist, "id.checklist/v1:item:1\tdone"),
        Err(AppGraphSyncError::BadFieldCount { line: 1 })
    ));
    assert!(matches!(
        parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:1\tdone\ttrue\textra"
        ),
        Err(AppGraphSyncError::BadFieldCount { line: 1 })
    ));

    // Empty subject, predicate, or object fields must fail closed with EmptyField.
    // The parser trims the whole snapshot before splitting lines
    // (app_graph_sync.rs parse_app_graph_records), so a framing tab at the
    // raw string's edge is stripped and a single-line leading/trailing
    // empty field collapses to BadFieldCount; the empty-subject and
    // empty-object rows below are therefore placed off the snapshot edge,
    // where the same EmptyField contract applies (cf. sibling
    // audit_164313 / xmod_app_graph_sync tests, which use the interior
    // empty-predicate form).
    assert!(matches!(
        parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:1\tdone\ttrue\n\tdone\ttrue"
        ),
        Err(AppGraphSyncError::EmptyField { line: 2 })
    ));
    assert!(matches!(
        parse_app_graph_records(FlagshipApp::Checklist, "id.checklist/v1:item:1\t\ttrue"),
        Err(AppGraphSyncError::EmptyField { line: 1 })
    ));
    assert!(matches!(
        parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:1\tdone\t\nid.checklist/v1:item:1\tdone\ttrue"
        ),
        Err(AppGraphSyncError::EmptyField { line: 1 })
    ));

    // NUL (0x00) and DEL (0x7F) control characters in subject/predicate must fail closed.
    assert!(matches!(
        parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:\u{0000}1\tdone\ttrue"
        ),
        Err(AppGraphSyncError::ControlChar { line: 1 })
    ));
    assert!(matches!(
        parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:1\tdone\u{007F}\ttrue"
        ),
        Err(AppGraphSyncError::ControlChar { line: 1 })
    ));

    // Semantically identical JSON objects with different whitespace/key order deduplicate cleanly.
    let dup_raw = "id.checklist/v1:item:1\tmeta\t{\"b\": 1, \"a\": 2}\nid.checklist/v1:item:1\tmeta\t{\"a\":2,\"b\":1}";
    let parsed = parse_app_graph_records(FlagshipApp::Checklist, dup_raw)
        .map_err(|err| format!("canonical dedup parse failed: {err:?}"))?;
    assert_eq!(parsed.len(), 1);

    Ok(())
}

#[test]
fn offline_replay_reconcile_filters_forged_conflict_markers_and_cross_namespace_triples() {
    let forged_conflict = ParsedTriple {
        subject: "id.checklist/v1:item:1".to_owned(),
        predicate: CONFLICT_PREDICATE.to_owned(),
        object_json: r#"{"predicate":"text","winning_replica":"mallory"}"#.to_owned(),
    };
    let cross_namespace = ParsedTriple {
        subject: "id.obsidian/v1:note:foreign".to_owned(),
        predicate: "title".to_owned(),
        object_json: "\"injected\"".to_owned(),
    };
    let tag_a = ParsedTriple {
        subject: "id.checklist/v1:item:1".to_owned(),
        predicate: "tagged".to_owned(),
        object_json: "\"urgent\"".to_owned(),
    };
    let tag_b = ParsedTriple {
        subject: "id.checklist/v1:item:1".to_owned(),
        predicate: "tagged".to_owned(),
        object_json: "\"offline\"".to_owned(),
    };

    let local = ReplicaSnapshot {
        replica_id: "alice".to_owned(),
        logical_clock: 1,
        triples: vec![forged_conflict, cross_namespace, tag_a.clone()],
    };
    let remote = ReplicaSnapshot {
        replica_id: "bob".to_owned(),
        logical_clock: 5,
        triples: vec![tag_b.clone()],
    };

    let reconciled = reconcile_app_snapshots(FlagshipApp::Checklist, &local, &remote);
    assert!(reconciled.conflicts.is_empty());
    assert!(
        !reconciled
            .triples
            .iter()
            .any(|t| t.predicate == CONFLICT_PREDICATE)
    );
    assert!(
        !reconciled
            .triples
            .iter()
            .any(|t| t.subject.starts_with("id.obsidian/v1:"))
    );
    assert_eq!(reconciled.triples, vec![tag_b, tag_a]);
}

#[test]
fn offline_replay_reconcile_enforces_clock_dominance_and_u64_max_tiebreak_symmetry() {
    // Higher logical_clock strictly dominates even when lower clock has lexicographically larger JSON.
    let low_clock = ReplicaSnapshot {
        replica_id: "replica-z".to_owned(),
        logical_clock: 2,
        triples: vec![ParsedTriple {
            subject: "id.notebook/v1:cell:1".to_owned(),
            predicate: "source".to_owned(),
            object_json: "\"zzz\"".to_owned(),
        }],
    };
    let high_clock = ReplicaSnapshot {
        replica_id: "replica-a".to_owned(),
        logical_clock: 3,
        triples: vec![ParsedTriple {
            subject: "id.notebook/v1:cell:1".to_owned(),
            predicate: "source".to_owned(),
            object_json: "\"aaa\"".to_owned(),
        }],
    };

    let forward = reconcile_app_snapshots(FlagshipApp::Notebook, &low_clock, &high_clock);
    let reverse = reconcile_app_snapshots(FlagshipApp::Notebook, &high_clock, &low_clock);
    assert_eq!(forward, reverse);
    assert_eq!(forward.conflicts.len(), 1);
    assert_eq!(forward.conflicts[0].winning_replica, "replica-a");
    assert_eq!(forward.conflicts[0].winning_value, "\"aaa\"");
    assert_eq!(forward.conflicts[0].losing_replica, "replica-z");
    assert_eq!(forward.conflicts[0].losing_value, "\"zzz\"");

    // Equal logical_clock at u64::MAX resolves symmetrically via (object_json, replica_id).
    let max_a = ReplicaSnapshot {
        replica_id: "node-1".to_owned(),
        logical_clock: u64::MAX,
        triples: vec![ParsedTriple {
            subject: "id.notebook/v1:cell:2".to_owned(),
            predicate: "source".to_owned(),
            object_json: "\"alpha\"".to_owned(),
        }],
    };
    let max_b = ReplicaSnapshot {
        replica_id: "node-2".to_owned(),
        logical_clock: u64::MAX,
        triples: vec![ParsedTriple {
            subject: "id.notebook/v1:cell:2".to_owned(),
            predicate: "source".to_owned(),
            object_json: "\"beta\"".to_owned(),
        }],
    };
    let ab = reconcile_app_snapshots(FlagshipApp::Notebook, &max_a, &max_b);
    let ba = reconcile_app_snapshots(FlagshipApp::Notebook, &max_b, &max_a);
    assert_eq!(ab, ba);
    assert_eq!(ab.conflicts.len(), 1);
    assert_eq!(ab.conflicts[0].winning_replica, "node-2");
    assert_eq!(ab.conflicts[0].winning_value, "\"beta\"");

    // Identical scalar value across different logical clocks must emit zero conflicts.
    let same_val_b = ReplicaSnapshot {
        replica_id: "node-2".to_owned(),
        logical_clock: 99,
        triples: max_a.triples.clone(),
    };
    let no_conflict = reconcile_app_snapshots(FlagshipApp::Notebook, &max_a, &same_val_b);
    assert!(no_conflict.conflicts.is_empty());
    assert_eq!(no_conflict.triples.len(), 1);
}

#[test]
fn offline_replay_apply_reconciled_is_idempotent_and_isolates_other_graphs() -> Result<(), String> {
    let path = temp_index_path("idempotent");
    let index = GraphIndex::open(&path).map_err(|err| format!("open index: {err:?}"))?;
    index
        .rebuild(std::iter::empty())
        .map_err(|err| format!("init index: {err:?}"))?;

    let mut bridge = GraphLiveSubBridge::new(HostConfig {
        store_epoch: 1,
        retention: 64,
        ring_cap: 16,
    });
    let checklist_gid = app_graph_id(FlagshipApp::Checklist, "workspace-1");
    let vault_gid = app_graph_id(FlagshipApp::Vault, "workspace-1");

    let rev1 = ReconciledGraph {
        triples: parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:1\ttext\t\"Buy milk\"\nid.checklist/v1:item:1\tdone\tfalse",
        )
        .map_err(|err| format!("parse rev1: {err:?}"))?,
        conflicts: Vec::new(),
    };
    let report1 = apply_reconciled_to_index_and_bridge(
        &index,
        &mut bridge,
        [1u8; 32],
        checklist_gid,
        1,
        &[],
        &rev1,
    )
    .map_err(|err| format!("apply rev1: {err:?}"))?;
    assert_eq!(report1.asserted_count, 2);
    assert_eq!(report1.retracted_count, 0);

    // Seed an unrelated vault graph row (using legacy id.obsidian/v1: subject to verify compat)
    // and pass both graphs' rows as previous_indexed.
    let vault_rev1 = ReconciledGraph {
        triples: parse_app_graph_records(
            FlagshipApp::Vault,
            "id.obsidian/v1:note:1\tlinks_to\t\"rust\"",
        )
        .map_err(|err| format!("parse vault: {err:?}"))?,
        conflicts: Vec::new(),
    };
    let obs_report = apply_reconciled_to_index_and_bridge(
        &index,
        &mut bridge,
        [2u8; 32],
        vault_gid,
        1,
        &[],
        &vault_rev1,
    )
    .map_err(|err| format!("apply vault: {err:?}"))?;

    let mut combined_prev = report1.indexed.clone();
    combined_prev.extend(obs_report.indexed);

    // Replaying identical rev1 at revision 2 must be strictly idempotent and ignore obsidian rows.
    let report2 = apply_reconciled_to_index_and_bridge(
        &index,
        &mut bridge,
        [1u8; 32],
        checklist_gid,
        2,
        &combined_prev,
        &rev1,
    )
    .map_err(|err| format!("apply rev2: {err:?}"))?;
    assert_eq!(report2.asserted_count, 0);
    assert_eq!(report2.retracted_count, 0);
    assert_eq!(report2.indexed, report1.indexed);

    // Replacing checklist state at revision 3 retracts both prior checklist rows and asserts 1 new row.
    let rev3 = ReconciledGraph {
        triples: parse_app_graph_records(
            FlagshipApp::Checklist,
            "id.checklist/v1:item:1\tdone\ttrue",
        )
        .map_err(|err| format!("parse rev3: {err:?}"))?,
        conflicts: Vec::new(),
    };
    let report3 = apply_reconciled_to_index_and_bridge(
        &index,
        &mut bridge,
        [1u8; 32],
        checklist_gid,
        3,
        &report2.indexed,
        &rev3,
    )
    .map_err(|err| format!("apply rev3: {err:?}"))?;
    assert_eq!(report3.retracted_count, 2);
    assert_eq!(report3.asserted_count, 1);
    assert_eq!(report3.indexed.len(), 1);

    let _ = std::fs::remove_file(path);
    Ok(())
}

#[test]
fn offline_replay_graph_id_domain_separation_and_unauthorized_cross_app_join_fail_closed()
-> Result<(), String> {
    // All four flagship apps derive distinct LogicalGraphIds for the same namespace.
    let mut ids = BTreeSet::new();
    for app in FlagshipApp::ALL {
        assert!(ids.insert(*app_graph_id(app, "shared-ns").as_bytes()));
    }
    assert_ne!(
        app_graph_id(FlagshipApp::Checklist, "ns-a"),
        app_graph_id(FlagshipApp::Checklist, "ns-b")
    );

    let path = temp_index_path("policy");
    let index = GraphIndex::open(&path).map_err(|err| format!("open index: {err:?}"))?;
    index
        .rebuild(std::iter::empty())
        .map_err(|err| format!("init index: {err:?}"))?;

    let mut bridge = GraphLiveSubBridge::new(HostConfig {
        store_epoch: 1,
        retention: 64,
        ring_cap: 16,
    });
    let vault_gid = app_graph_id(FlagshipApp::Vault, "alice");
    let legacy_gid = legacy_obsidian_graph_id("alice");
    assert_ne!(vault_gid, legacy_gid);
    let bookmarks_gid = app_graph_id(FlagshipApp::Bookmarks, "alice");

    let vault = ReconciledGraph {
        triples: parse_app_graph_records(
            FlagshipApp::Vault,
            "id.vault/v1:note:sec\tlinks_to\t\"replay\"",
        )
        .map_err(|err| format!("parse vault: {err:?}"))?,
        conflicts: Vec::new(),
    };
    let bm = ReconciledGraph {
        triples: parse_app_graph_records(
            FlagshipApp::Bookmarks,
            "id.bookmarks/v1:mark:9\ttagged\t\"replay\"",
        )
        .map_err(|err| format!("parse bm: {err:?}"))?,
        conflicts: Vec::new(),
    };
    apply_reconciled_to_index_and_bridge(
        &index,
        &mut bridge,
        [3u8; 32],
        vault_gid,
        1,
        &[],
        &vault,
    )
    .map_err(|err| format!("apply vault: {err:?}"))?;
    apply_reconciled_to_index_and_bridge(
        &index,
        &mut bridge,
        [4u8; 32],
        bookmarks_gid,
        1,
        &[],
        &bm,
    )
    .map_err(|err| format!("apply bm: {err:?}"))?;

    // Policy grants vault but denies bookmarks: cross-app join must fail closed with UnauthorizedGraph.
    let partial_policy = ScopedPolicy {
        allowed: BTreeSet::from([*vault_gid.as_bytes()]),
    };
    let err = query_cross_app_links(
        &index,
        &partial_policy,
        cross_app_vault_bookmark_join(vault_gid, bookmarks_gid),
        None,
        10,
    );
    assert!(matches!(
        err,
        Err(AppGraphSyncError::Query(QueryError::UnauthorizedGraph))
    ));

    let _ = std::fs::remove_file(path);
    Ok(())
}
