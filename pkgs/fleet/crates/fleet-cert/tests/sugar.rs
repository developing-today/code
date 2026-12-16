#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Sugar verbs end to end (2026-12-14 slice): `new-set` builds a
//! whole set on the common layout with zero required decisions,
//! `new-intermediate`/`new-leaf` resolve sets by manifest name,
//! `renew-any` renews whatever a bundle is, and `root create`
//! defaults to roots-only cross-signing.
//!
//! Oracle: the manifests on disk — set identity, base domain,
//! cross-signing mode, and the graph policy's expected root
//! certificate count for the default algorithm set under
//! roots-only (13, pinned by the graph oracle tests).

use std::path::{Path, PathBuf};

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "fleet-cert-sugar-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> i32 {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    fleet_cert::cli::run(&owned)
}

fn manifest(dir: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(dir.join("manifest.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn sugar_flow_builds_and_renews_a_set() {
    let base = scratch("flow");
    let base_s = base.display().to_string();

    // new-set: one run, no required decisions beyond the name.
    assert_eq!(
        run(&["new-set", "--name", "Test Set", "--base", &base_s]),
        0
    );
    let set_dir = base.join("test-set");
    let roots = set_dir.join("roots/g1a");
    let root_manifest = manifest(&roots);
    assert_eq!(root_manifest["name"], "Test Set");
    assert_eq!(root_manifest["slug"], "test-set");
    assert_eq!(root_manifest["base_domain"], "pki.developing.today");
    assert_eq!(root_manifest["cross_signing"], "roots-only");
    // Default algorithms under roots-only: 4 self-signed + 9
    // root-level cross-certificates (graph oracle).
    assert_eq!(root_manifest["certificates"].as_array().unwrap().len(), 13);

    let base_issuer = set_dir.join("issuers/base/g1a");
    let web_issuer = set_dir.join("issuers/internal-web/g1a");
    assert!(base_issuer.join("manifest.json").is_file());
    assert!(web_issuer.join("manifest.json").is_file());
    let web_manifest = manifest(&web_issuer);
    assert_eq!(web_manifest["purpose"], "web-server");
    // Issuer manifests inherit the set's base domain.
    assert_eq!(web_manifest["base_domain"], "pki.developing.today");

    // new-intermediate resolved by set NAME, not by path.
    assert_eq!(
        run(&[
            "new-intermediate",
            "--set",
            "Test Set",
            "--base",
            &base_s,
            "--name",
            "Extra",
        ]),
        0
    );
    assert!(set_dir
        .join("issuers/extra/g1a/manifest.json")
        .is_file());

    // new-leaf resolved by issuer NAME.
    assert_eq!(
        run(&[
            "new-leaf",
            "--issuer",
            "Base",
            "--base",
            &base_s,
            "--name",
            "www",
            "--dns",
            "www.example.com",
        ]),
        0
    );
    let leaf = set_dir.join("leaves/base/www");
    assert!(leaf.join("manifest.json").is_file());
    assert_eq!(manifest(&leaf)["base_domain"], "pki.developing.today");

    // renew-any detects the leaf and renews it in place-adjacent
    // storage (sibling -r2 directory).
    let leaf_s = leaf.display().to_string();
    assert_eq!(run(&["renew-any", "--bundle", &leaf_s, "--base", &base_s]), 0);
    let renewed = set_dir.join("leaves/base/www-r2");
    assert!(renewed.join("manifest.json").is_file());
    assert_eq!(manifest(&renewed)["revision"], 2);
}

#[test]
fn root_create_defaults_to_roots_only_cross_signing() {
    let dir = scratch("roots-only");
    let out = dir.join("roots");
    let out_s = out.display().to_string();
    assert_eq!(
        run(&["root", "create", "--out", &out_s, "--private-in-bundle"]),
        0
    );
    let m = manifest(&out);
    assert_eq!(m["cross_signing"], "roots-only");
    // No --name: the historical generated identity stands.
    assert!(m["name"].as_str().unwrap().starts_with("Root Set"));
    assert!(m.get("base_domain").is_none());
}

#[test]
fn completions_emit_for_all_shells() {
    for shell in ["bash", "zsh", "fish"] {
        assert_eq!(run(&["completions", shell]), 0, "{shell}");
    }
    assert_eq!(run(&["completions", "powershell"]), 2);
}
