//! Real-repo completeness and coverage test for `deploy/units.json`.
//!
//! In the Nix check sandbox, repo-root `deploy/` and `.git` are absent from the
//! source fileset; skip cleanly unless `FLEET_UNITS_REQUIRE_REAL_REPO=1` is set
//! (as in nightly/dispatched `fleet-rust-tests`).

use fleet_units::coverage::check_registry;
use fleet_units::git::{load_snapshot, read_blob_from_snapshot, resolve_head_sha};
use fleet_units::hash::sha256_hex;
use fleet_units::model::Registry;
use std::path::{Path, PathBuf};

fn repo_root() -> Option<PathBuf> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    // pkgs/fleet/crates/fleet-units -> repo root is 4 levels up.
    let root = manifest_dir.ancestors().nth(4)?;
    if root.join("deploy/units.json").is_file() && root.join(".git").exists() {
        Some(root.to_path_buf())
    } else {
        None
    }
}

#[test]
fn real_repo_registry_covers_head_tree_with_zero_gaps() {
    let require = std::env::var("FLEET_UNITS_REQUIRE_REAL_REPO")
        .ok()
        .as_deref()
        == Some("1");
    let Some(root) = repo_root() else {
        if require {
            panic!(
                "FLEET_UNITS_REQUIRE_REAL_REPO=1 but repo-root deploy/units.json or .git missing"
            );
        }
        eprintln!("SKIPPED: outside real repo git checkout (Nix sandbox)");
        return;
    };

    let raw = std::fs::read(root.join("deploy/units.json")).expect("read deploy/units.json");
    let reg_sha = sha256_hex(&raw);
    let reg_str = std::str::from_utf8(&raw).expect("utf-8 registry");
    let registry = Registry::from_json_str(reg_str).expect("parse deploy/units.json");

    let head = resolve_head_sha(&root).expect("resolve HEAD");
    let snap = load_snapshot(&root, &head).expect("load HEAD snapshot");
    let services_nix = read_blob_from_snapshot(&root, &snap, "pkgs/deploy/services.nix")
        .ok()
        .and_then(|b| String::from_utf8(b).ok());

    let report = check_registry(
        &registry,
        &reg_sha,
        "file",
        Some(&snap),
        services_nix.as_deref(),
    );

    assert!(
        report.ok,
        "registry check failed:\n{}",
        fleet_units::coverage::format_check_text(&report)
    );
    assert_eq!(report.unmapped_total, 0);
    assert!(report.uncovered_wrangler_configs.is_empty());
    assert!(report.uncovered_iac_files.is_empty());
    assert!(report.uncovered_workflows.is_empty());
    assert!(report.uncovered_services_nix_targets.is_empty());
}
