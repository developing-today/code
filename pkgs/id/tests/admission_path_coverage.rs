//! Coverage oracle for slice 9110-13 (issue #10177): every normal
//! retained-data path in `tests/operation-path-inventory.md` must map to
//! a fixed gate and a bypass test, and any unmapped path blocks the
//! completeness claim.
//!
//! The test parses the inventory's machine-readable table and asserts:
//! 1. The inventory's path-ID set equals the canonical list below — a
//!    new path must be added to both, in the same change.
//! 2. Every row carries every field (path, entry point, adapter, gate,
//!    hooks, bypass test, recovery semantics, status).
//! 3. Every named entry point still exists: the file is present and
//!    contains the named symbol.
//! 4. Every named bypass test file exists; a row whose bypass test is
//!    MISSING may not claim `gated` status.
//! 5. Completeness consistency: while any row is not `gated`, the
//!    inventory must state "Completeness: NOT COMPLETE".

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Canonical path IDs for the 9110-13 inventory. Keep in exact sync
/// with `tests/operation-path-inventory.md`; the test fails on any
/// divergence in either direction.
const CANONICAL_PATH_IDS: &[&str] = &[
    "P-BU-01",
    "P-ING-01",
    "P-ING-02",
    "P-ING-03",
    "P-ING-04",
    "P-ING-05",
    "P-ING-06",
    "P-ING-07",
    "P-ING-08",
    "P-ING-09",
    "P-PORT-01",
    "P-QY-01",
    "P-RD-01",
    "P-RD-02",
    "P-SY-01",
    "P-SY-02",
    "P-WR-01",
    "P-WR-02",
    "P-WR-03",
    "P-WR-04",
];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn inventory_text() -> String {
    let path = manifest_dir().join("tests/operation-path-inventory.md");
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("inventory must exist at {}: {e}", path.display()))
}

struct Row {
    id: String,
    class: String,
    path: String,
    entry: String,
    adapter: String,
    gate: String,
    hooks: String,
    bypass: String,
    recovery: String,
    status: String,
}

fn parse_rows(text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("| P-") {
            continue;
        }
        let cells: Vec<String> = line
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_string())
            .collect();
        assert_eq!(
            cells.len(),
            10,
            "inventory row must have exactly 10 cells: {line}"
        );
        rows.push(Row {
            id: cells[0].clone(),
            class: cells[1].clone(),
            path: cells[2].clone(),
            entry: cells[3].clone(),
            adapter: cells[4].clone(),
            gate: cells[5].clone(),
            hooks: cells[6].clone(),
            bypass: cells[7].clone(),
            recovery: cells[8].clone(),
            status: cells[9].clone(),
        });
    }
    rows
}

#[test]
fn inventory_covers_exactly_the_canonical_paths() {
    let rows = parse_rows(&inventory_text());
    let found: BTreeSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    let canonical: BTreeSet<&str> = CANONICAL_PATH_IDS.iter().copied().collect();
    assert_eq!(
        found.len(),
        rows.len(),
        "duplicate path IDs in the inventory"
    );
    assert_eq!(
        found, canonical,
        "inventory path IDs diverge from the canonical list: \
         add new paths to both the inventory and CANONICAL_PATH_IDS"
    );
}

#[test]
fn every_row_is_complete_and_anchored_to_source() {
    let root = manifest_dir();
    for row in parse_rows(&inventory_text()) {
        for (field, value) in [
            ("class", &row.class),
            ("path", &row.path),
            ("entry point", &row.entry),
            ("adapter", &row.adapter),
            ("gate", &row.gate),
            ("hooks", &row.hooks),
            ("bypass test", &row.bypass),
            ("recovery", &row.recovery),
            ("status", &row.status),
        ] {
            assert!(
                !value.is_empty(),
                "{}: field {field} must not be empty",
                row.id
            );
        }
        assert!(
            [
                "ingress", "read", "write", "sync", "query", "stream", "bucket"
            ]
            .contains(&row.class.as_str()),
            "{}: unknown path class {}",
            row.id,
            row.class
        );
        assert!(
            ["gated", "partial", "unmigrated"].contains(&row.status.as_str()),
            "{}: unknown status {}",
            row.id,
            row.status
        );

        // Entry point anchor: `relative/path.rs :: symbol`.
        let (file, symbol) = row
            .entry
            .split_once("::")
            .unwrap_or_else(|| panic!("{}: entry point must be `file :: symbol`", row.id));
        let file = file.trim();
        let symbol = symbol.trim();
        let source_path = root.join(file);
        let source = fs::read_to_string(&source_path).unwrap_or_else(|e| {
            panic!(
                "{}: entry point file {} must exist: {e}",
                row.id,
                source_path.display()
            )
        });
        // A `Type::method` symbol names a method: the file must hold both
        // the type and `fn method`, since the qualified path itself never
        // appears literally in the source.
        let anchored = match symbol.rsplit_once("::") {
            Some((owner, method)) => {
                source.contains(owner.trim()) && source.contains(&format!("fn {}", method.trim()))
            }
            None => source.contains(symbol),
        };
        assert!(
            anchored,
            "{}: entry point symbol `{symbol}` not found in {file}",
            row.id
        );

        // Bypass test anchor: an existing test file, or MISSING — and a
        // MISSING bypass test forbids claiming the path is gated.
        if row.bypass == "MISSING" {
            assert_ne!(
                row.status, "gated",
                "{}: a path with no bypass test cannot claim gated status",
                row.id
            );
        } else {
            let test_path = root.join(&row.bypass);
            assert!(
                Path::new(&test_path).exists(),
                "{}: bypass test {} must exist",
                row.id,
                row.bypass
            );
        }
    }
}

#[test]
fn completeness_claim_matches_row_statuses() {
    let text = inventory_text();
    let rows = parse_rows(&text);
    let all_gated = rows.iter().all(|r| r.status == "gated");
    if all_gated {
        assert!(
            !text.contains("Completeness: NOT COMPLETE"),
            "all paths are gated but the inventory still blocks the completeness claim"
        );
    } else {
        assert!(
            text.contains("Completeness: NOT COMPLETE"),
            "unmigrated or partial paths exist, so the inventory must block \
             the completeness claim with `Completeness: NOT COMPLETE`"
        );
    }
}

#[test]
fn backup_store_mutations_are_private_and_inventoried_as_gated() {
    let root = manifest_dir();
    let source_path = root.join("src/backup.rs");
    let source = fs::read_to_string(&source_path).unwrap_or_else(|e| {
        panic!(
            "backup admission source {} must exist: {e}",
            source_path.display()
        )
    });
    assert!(
        source.contains("fn upload("),
        "raw backup upload must exist"
    );
    assert!(
        source.contains("fn delete("),
        "raw backup delete must exist"
    );
    assert!(
        !source.contains("pub fn upload("),
        "raw backup upload must not be exposed outside its module"
    );
    assert!(
        !source.contains("pub fn delete("),
        "raw backup delete must not be exposed outside its module"
    );

    let admission = source
        .split_once("impl BackupAdmission {")
        .map(|(_, rest)| rest)
        .expect("BackupAdmission implementation remains present");
    let admission = admission
        .split_once("/// The outcome of one pipeline-backed backup admission.")
        .map_or(admission, |(body, _)| body);
    assert!(
        admission.contains(".upload("),
        "production upload must commit through BackupAdmission"
    );
    assert!(
        admission.contains(".delete("),
        "production delete must commit through BackupAdmission"
    );

    let row = parse_rows(&inventory_text())
        .into_iter()
        .find(|row| row.id == "P-ING-06")
        .expect("P-ING-06 remains in the retained backup-ingress inventory");
    assert_eq!(row.status, "gated");
    assert_eq!(row.bypass, "tests/backup_admission.rs");
    assert!(row.gate.contains("private to the module"));
}

#[test]
fn bridge_v2_receivers_require_the_verified_batch_adapter() {
    let root = manifest_dir();
    for (path, symbol) in [
        ("crates/id-sync/src/bridge.rs", "bridge_ingest_verified"),
        (
            "crates/id-sync/src/bridge_http.rs",
            "bridge_ingest_verified",
        ),
        (
            "hosted-worker/src/bridge-session.ts",
            "admitHostedBridgeBatch",
        ),
        ("hosted-worker/src/user-do.ts", "admitHostedBridgeBatch"),
    ] {
        let source_path = root.join(path);
        let source = fs::read_to_string(&source_path).unwrap_or_else(|e| {
            panic!(
                "Bridge receiver source {} must exist: {e}",
                source_path.display()
            )
        });
        assert!(
            source.contains(symbol),
            "Bridge receiver {path} must use {symbol}"
        );
    }

    let row = parse_rows(&inventory_text())
        .into_iter()
        .find(|row| row.id == "P-WR-02")
        .expect("P-WR-02 remains in the canonical inventory");
    assert_eq!(
        row.status, "gated",
        "Bridge receipt checks complete the full lifecycle; the remaining raw callers are the inventory-named supported legacy routes"
    );
    assert!(row.gate.contains("Bridge V2 batch receivers"));
}

#[test]
fn bridge_v2_receivers_route_receipts_through_the_fixed_lifecycle() {
    let root = manifest_dir();
    for (path, symbols) in [
        (
            "crates/id-sync/src/admission.rs",
            &["BridgeBatchAdmission", "bridge_ingest_verified"][..],
        ),
        (
            "crates/id-store/src/admission.rs",
            &["run_transport_verified", "reauthorize_claims"][..],
        ),
    ] {
        let source_path = root.join(path);
        let source = fs::read_to_string(&source_path).unwrap_or_else(|e| {
            panic!(
                "Bridge lifecycle source {} must exist: {e}",
                source_path.display()
            )
        });
        for symbol in symbols {
            assert!(
                source.contains(symbol),
                "Bridge lifecycle path {path} must use {symbol}"
            );
        }
    }

    let inventory = parse_rows(&inventory_text());
    let write_path = inventory
        .into_iter()
        .find(|row| row.id == "P-WR-02")
        .expect("P-WR-02 remains in the retained-write inventory");
    assert!(write_path.gate.contains("Native Bridge V2 batch receivers"));
    assert_eq!(
        write_path.status, "gated",
        "native and hosted receivers route through the fixed lifecycle; the remaining raw callers are the inventory-named supported legacy routes"
    );
}

#[test]
fn hosted_bridge_production_receivers_use_the_shared_lifecycle_adapter() {
    let root = manifest_dir();
    // Oracle: neither hosted production entry point may reach the
    // event store directly after receipt verification; both hand the
    // exact receipt-bound batch to the same ordered lifecycle adapter.
    for path in [
        "hosted-worker/src/user-do.ts",
        "hosted-worker/src/bridge-session.ts",
    ] {
        let source_path = root.join(path);
        let source = fs::read_to_string(&source_path).unwrap_or_else(|e| {
            panic!(
                "hosted Bridge receiver source {} must exist: {e}",
                source_path.display()
            )
        });
        assert!(
            source.contains("admitHostedBridgeBatch"),
            "{path}: production ingress must route through admitHostedBridgeBatch"
        );
    }

    let adapter_path = root.join("hosted-worker/src/bridge-admission.ts");
    let adapter = fs::read_to_string(&adapter_path).unwrap_or_else(|e| {
        panic!(
            "hosted Bridge lifecycle adapter {} must exist: {e}",
            adapter_path.display()
        )
    });
    for phase in [
        "operationId",
        "prepareHooks",
        "currentTimeMs",
        "outboxHooks",
    ] {
        assert!(
            adapter.contains(phase),
            "hosted Bridge adapter must include lifecycle phase {phase}"
        );
    }

    let row = parse_rows(&inventory_text())
        .into_iter()
        .find(|row| row.id == "P-WR-02")
        .expect("P-WR-02 remains in the canonical inventory");
    assert!(row.gate.contains("Hosted Bridge V2 batch receivers"));
    assert!(row.bypass.contains("bridge-do.test.ts"));
    assert_eq!(
        row.status, "gated",
        "legacy compatibility callers are named as supported routes in the inventory"
    );
}
