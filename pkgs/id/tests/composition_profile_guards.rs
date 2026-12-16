//! Integration test suite for `#14056` S4 (`plain` profile negative guarantees
//! & fresh-data-dir CLI walkthrough) and S5 (canonical CBOR + BLAKE3-256
//! composition hashing & `--version` stamping).
//!
//! Designed to compile and pass cleanly under EVERY feature combination:
//! - `--no-default-features` (`plain` profile)
//! - `--no-default-features --features world-state`
//! - default features (`world-state`, `sandbox-exec`)
//! - `--features web,ssh` / `--all-features`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use id::composition::{
    CanonicalManifest, Catalogue, FeatureSpec, MANIFEST_SCHEMA_VERSION, VERSION_STAMP_HEX_LEN,
    compiled_composition, compiled_lockfile_hash, compiled_target, compiled_toolchain_channel,
    compiled_workspace_crate_versions, compute_manifest_hash,
};

fn id_bin() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_id")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_id")))
}

fn manifest_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn load_golden_manifest() -> (CanonicalManifest, String, String) {
    let golden_dir = manifest_dir().join("composition").join("golden");
    let raw_inputs = fs::read_to_string(golden_dir.join("inputs.json"))
        .expect("read composition/golden/inputs.json");
    let doc: serde_json::Value =
        serde_json::from_str(&raw_inputs).expect("parse composition/golden/inputs.json");
    let expected_cbor_hex = fs::read_to_string(golden_dir.join("canonical.hex"))
        .expect("read composition/golden/canonical.hex")
        .trim()
        .to_owned();
    let expected_hash_hex = fs::read_to_string(golden_dir.join("hash.hex"))
        .expect("read composition/golden/hash.hex")
        .trim()
        .to_owned();

    let features = doc["features"]
        .as_array()
        .expect("golden features array")
        .iter()
        .map(|entry| FeatureSpec {
            name: entry["name"].as_str().expect("feature name").to_owned(),
            crates: entry["crates"]
                .as_array()
                .expect("feature crates")
                .iter()
                .map(|c| c.as_str().expect("crate string").to_owned())
                .collect(),
        })
        .collect();

    let manifest = CanonicalManifest {
        schema: doc["schema"].as_u64().expect("schema uint"),
        target: doc["target"].as_str().expect("target text").to_owned(),
        profile: doc["profile"].as_str().map(str::to_owned),
        features,
        lockfile: doc["lockfile"].as_str().expect("lockfile text").to_owned(),
        catalogue: doc["catalogue"]
            .as_str()
            .expect("catalogue text")
            .to_owned(),
        toolchain: doc["toolchain"]
            .as_str()
            .expect("toolchain text")
            .to_owned(),
    };

    (manifest, expected_cbor_hex, expected_hash_hex)
}

fn cargo_tree_crate_names(extra_args: &[&str]) -> BTreeSet<String> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(manifest_dir())
        .args([
            "tree",
            "--locked",
            "--package",
            "id",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .args(extra_args)
        .output()
        .expect("invoke cargo tree --locked");

    assert!(
        output.status.success(),
        "cargo tree --locked {:?} failed (status={}):\nstdout:\n{}\nstderr:\n{}",
        extra_args,
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );

    let stdout = String::from_utf8(output.stdout).expect("cargo tree stdout is UTF-8");
    let crates: BTreeSet<String> = stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect();

    // Non-vacuity sanity check: core crates must be present in the graph.
    for core in ["id", "id-core", "id-store", "id-cli"] {
        assert!(
            crates.contains(core),
            "cargo tree {:?} missing expected core crate `{core}` (found {} crates)",
            extra_args,
            crates.len()
        );
    }

    crates
}

// =============================================================================
// 1. S5 — Golden Vector Exact Parity
// =============================================================================

#[test]
fn s5_golden_vector_matches_canonical_cbor_and_hash_byte_for_byte() {
    let (manifest, expected_cbor_hex, expected_hash_hex) = load_golden_manifest();

    let identity = compute_manifest_hash(&manifest).expect("hash golden manifest");
    assert_eq!(identity.canonical_cbor.len(), 464);
    assert_eq!(hex_encode(&identity.canonical_cbor), expected_cbor_hex);
    assert_eq!(identity.hash, expected_hash_hex);
    assert_eq!(
        identity.stamp(),
        format!(
            "composition headless:{}",
            &expected_hash_hex[..VERSION_STAMP_HEX_LEN]
        )
    );

    // Also resolve both example TOML files (`basement-store-node.toml` and
    // `headless-alias.toml`) through the embedded catalogue and verify both
    // reproduce the exact golden canonical CBOR and BLAKE3 hash.
    let catalogue = Catalogue::embedded().expect("load embedded catalogue");
    let crate_versions = compiled_workspace_crate_versions().expect("workspace crate versions");
    let examples_dir = manifest_dir().join("composition").join("examples");

    for example_file in ["basement-store-node.toml", "headless-alias.toml"] {
        let raw = fs::read_to_string(examples_dir.join(example_file)).expect("read example toml");
        let parsed: toml::Value = toml::from_str(&raw).expect("parse example toml");
        let profile = parsed.get("profile").and_then(toml::Value::as_str);
        let target = parsed
            .get("target")
            .and_then(toml::Value::as_str)
            .expect("example target");
        let extra: Vec<&str> = parsed
            .get("features")
            .and_then(toml::Value::as_array)
            .expect("example features")
            .iter()
            .map(|v| v.as_str().expect("feature string"))
            .collect();

        let resolved = catalogue
            .resolve_manifest(
                profile,
                &extra,
                target,
                &manifest.lockfile,
                &manifest.toolchain,
                &crate_versions,
            )
            .expect("resolve example manifest");
        let ex_id = compute_manifest_hash(&resolved).expect("hash example manifest");
        assert_eq!(
            ex_id.canonical_cbor, identity.canonical_cbor,
            "{example_file} canonical CBOR must match golden vector"
        );
        assert_eq!(
            ex_id.hash, expected_hash_hex,
            "{example_file} BLAKE3 hash must match golden/hash.hex"
        );
    }
}

// =============================================================================
// 2. S5 — Alias & Ordering Invariance + Field Sensitivity
// =============================================================================

#[test]
fn s5_alias_and_ordering_invariance_plus_field_sensitivity() {
    let (golden, _, _) = load_golden_manifest();
    let baseline = compute_manifest_hash(&golden).expect("hash baseline");

    // 2a. Alias invariance: `basement` vs `headless` via catalogue resolution.
    let catalogue = Catalogue::embedded().expect("load embedded catalogue");
    let crate_versions = compiled_workspace_crate_versions().expect("workspace crate versions");
    let basement_manifest = catalogue
        .resolve_manifest(
            Some("basement"),
            &["dht", "store-turso"],
            &golden.target,
            &golden.lockfile,
            &golden.toolchain,
            &crate_versions,
        )
        .expect("resolve basement");
    let headless_manifest = catalogue
        .resolve_manifest(
            Some("headless"),
            &["store-turso", "dht"],
            &golden.target,
            &golden.lockfile,
            &golden.toolchain,
            &crate_versions,
        )
        .expect("resolve headless");
    assert_eq!(basement_manifest.profile.as_deref(), Some("headless"));
    assert_eq!(
        compute_manifest_hash(&basement_manifest).expect("hash basement"),
        compute_manifest_hash(&headless_manifest).expect("hash headless"),
    );

    // 2b. Ordering invariance: reverse features array and reverse every crates array.
    let mut permuted = golden.clone();
    permuted.features.reverse();
    for feat in &mut permuted.features {
        feat.crates.reverse();
    }
    let permuted_id = compute_manifest_hash(&permuted).expect("hash permuted");
    assert_eq!(permuted_id.canonical_cbor, baseline.canonical_cbor);
    assert_eq!(permuted_id.hash, baseline.hash);

    // 2c. Sensitivity: mutating ANY single hashed field must change the BLAKE3 hash.
    let mut mutations: Vec<(&str, CanonicalManifest)> = Vec::new();

    // Feature added
    let mut m = golden.clone();
    m.features.push(FeatureSpec {
        name: "web".to_owned(),
        crates: vec!["id-cli@0.1.0".to_owned(), "id-core@0.1.0".to_owned()],
    });
    mutations.push(("feature_added", m));

    // Feature removed
    let mut m = golden.clone();
    m.features.pop();
    mutations.push(("feature_removed", m));

    // Crate version bumped
    let mut m = golden.clone();
    m.features[0].crates[0] = "id-cli@0.2.0".to_owned();
    mutations.push(("crate_version_bumped", m));

    // Target changed
    let mut m = golden.clone();
    m.target = "aarch64-unknown-linux-gnu".to_owned();
    mutations.push(("target_changed", m));

    // Lockfile hash flipped
    let mut m = golden.clone();
    m.lockfile = format!("1{}", &golden.lockfile[1..]);
    mutations.push(("lockfile_flipped", m));

    // Profile changed from Some("headless") to None (custom)
    let mut m = golden.clone();
    m.profile = None;
    mutations.push(("profile_none", m));

    // Catalogue version changed
    let mut m = golden.clone();
    m.catalogue = "1.0.1".to_owned();
    mutations.push(("catalogue_bumped", m));

    // Toolchain changed
    let mut m = golden.clone();
    m.toolchain = "1.99.2".to_owned();
    mutations.push(("toolchain_bumped", m));

    // Schema bumped
    let mut m = golden;
    m.schema = MANIFEST_SCHEMA_VERSION + 1;
    mutations.push(("schema_bumped", m));

    let mut seen_hashes = BTreeSet::new();
    seen_hashes.insert(baseline.hash.clone());
    for (label, mutated) in mutations {
        let mutated_id = compute_manifest_hash(&mutated).expect("hash mutated manifest");
        assert_ne!(
            mutated_id.hash, baseline.hash,
            "mutation `{label}` must change composition hash"
        );
        assert!(
            seen_hashes.insert(mutated_id.hash.clone()),
            "mutation `{label}` collided with another variant hash"
        );
    }
}

// =============================================================================
// 3. S5 — Build-Time Pure-Std BLAKE3 Cross-Check Against `blake3` Crate
// =============================================================================

#[test]
fn s5_build_time_lockfile_blake3_matches_runtime_blake3_crate() {
    let lockfile_bytes = fs::read(manifest_dir().join("Cargo.lock")).expect("read Cargo.lock");
    assert!(
        lockfile_bytes.len() > 2048,
        "Cargo.lock should span multiple BLAKE3 chunks"
    );
    let expected = blake3::hash(&lockfile_bytes).to_hex().to_string();
    assert_eq!(compiled_lockfile_hash(), expected);
}

// =============================================================================
// 4. S5 — Real Binary `--version` and `-V` Verification
// =============================================================================

#[test]
fn s5_real_binary_short_and_long_version_stamping() {
    // Short -V: single line `id 0.1.0`, no composition stamp line.
    let short = Command::new(id_bin())
        .arg("-V")
        .output()
        .expect("run id -V");
    assert!(
        short.status.success(),
        "id -V failed: {}",
        String::from_utf8_lossy(&short.stderr)
    );
    let short_stdout = String::from_utf8(short.stdout).expect("id -V stdout UTF-8");
    let short_lines: Vec<&str> = short_stdout.lines().collect();
    assert_eq!(
        short_lines,
        vec![format!("id {}", env!("CARGO_PKG_VERSION"))],
        "short -V must remain single-line without composition stamp"
    );
    assert!(!short_stdout.contains("composition "));

    // Long --version: line 1 `id <ver>`, line 2 `defaults: ...`, line 3 `composition <profile>:<16-hex>`.
    let long = Command::new(id_bin())
        .arg("--version")
        .output()
        .expect("run id --version");
    assert!(
        long.status.success(),
        "id --version failed: {}",
        String::from_utf8_lossy(&long.stderr)
    );
    let long_stdout = String::from_utf8(long.stdout).expect("id --version stdout UTF-8");
    let long_lines: Vec<&str> = long_stdout.lines().collect();
    assert_eq!(
        long_lines.len(),
        3,
        "id --version must emit exactly 3 lines, got:\n{long_stdout}"
    );
    assert!(
        long_lines[0].starts_with("id "),
        "line 1 must start with `id `, got: {}",
        long_lines[0]
    );
    assert!(
        long_lines[1].starts_with("defaults: "),
        "line 2 must start with `defaults: `, got: {}",
        long_lines[1]
    );

    let compiled = compiled_composition().expect("compute compiled composition");
    assert_eq!(long_lines[2], compiled.stamp());

    let rest = long_lines[2]
        .strip_prefix("composition ")
        .expect("line 3 must start with `composition `");
    let (profile_part, hex_part) = rest
        .split_once(':')
        .expect("composition stamp must have `<profile>:<hex>`");
    assert_ne!(profile_part, "");
    assert_eq!(hex_part.len(), VERSION_STAMP_HEX_LEN);
    assert!(
        hex_part
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "composition stamp prefix must be 16 lowercase hex chars, got `{hex_part}`"
    );

    // Independent reconstruction of the `plain` profile manifest for this tree/target.
    let catalogue = Catalogue::embedded().expect("load catalogue");
    let toolchain = compiled_toolchain_channel().expect("toolchain channel");
    let lockfile_bytes = fs::read(manifest_dir().join("Cargo.lock")).expect("read Cargo.lock");
    let lockfile_hex = blake3::hash(&lockfile_bytes).to_hex().to_string();
    let plain_manifest = CanonicalManifest {
        schema: MANIFEST_SCHEMA_VERSION,
        target: compiled_target().to_owned(),
        profile: Some("plain".to_owned()),
        features: Vec::new(),
        lockfile: lockfile_hex,
        catalogue: catalogue.catalogue_version,
        toolchain,
    };
    let plain_identity = compute_manifest_hash(&plain_manifest).expect("hash plain manifest");

    // Under bare `--no-default-features`: must stamp `composition plain:<16-hex>`
    // matching the independently reconstructed `plain` hash.
    #[cfg(not(any(
        feature = "world-state",
        feature = "sandbox-exec",
        feature = "web",
        feature = "ssh",
        feature = "dht",
        feature = "currency-registry-postgres",
        feature = "currency-poc-tb"
    )))]
    {
        assert_eq!(profile_part, "plain");
        assert_eq!(long_lines[2], plain_identity.stamp());
        assert_eq!(compiled.hash, plain_identity.hash);
    }

    // Under default features (`world-state` + `sandbox-exec`, no extra opt-ins):
    // must stamp `composition custom:<16-hex>` and differ from `plain`.
    #[cfg(all(
        feature = "world-state",
        feature = "sandbox-exec",
        not(any(
            feature = "web",
            feature = "ssh",
            feature = "dht",
            feature = "currency-registry-postgres",
            feature = "currency-poc-tb"
        ))
    ))]
    {
        assert_eq!(profile_part, "custom");
        assert_ne!(compiled.hash, plain_identity.hash);
        assert_ne!(long_lines[2], plain_identity.stamp());
    }

    // Ensure `plain_identity` is referenced under all feature sets (e.g., `--features web,ssh`).
    assert_eq!(plain_identity.hash.len(), 64);
}

// =============================================================================
// 5. S4 — `plain` (`--no-default-features`) Negative-Guarantee `cargo tree`
// =============================================================================

#[test]
fn s4_plain_profile_cargo_tree_excludes_all_forbidden_crates() {
    let plain_crates = cargo_tree_crate_names(&["--no-default-features"]);

    let forbidden_exact = [
        "wasmtime",
        "id-web",
        "russh",
        "sqlx",
        "postgres",
        "tokio-postgres",
        "tigerbeetle",
        "n0-mainline",
        "iroh-mainline-address-lookup",
        "iroh-mainline-endpoint-discovery",
        "id-pg",
        "id-client",
        "id-tui-shell",
        "id-native-shell",
        "id-hw-shell",
        "id-bevy-bridge",
        "id-bevy-presenter",
        "id-import-notion",
        "id-import-atproto",
        "id-bridge-irc",
        "id-transport-nats",
        "axum",
        "axum-core",
        "id-platform-html",
        "id-platform-gopher",
        "id-platform-gemini",
    ];
    let forbidden_prefixes = ["wasmtime-", "cranelift", "russh-", "sqlx-"];

    let mut leaked: Vec<String> = Vec::new();
    for crate_name in &plain_crates {
        if forbidden_exact.contains(&crate_name.as_str())
            || forbidden_prefixes
                .iter()
                .any(|prefix| crate_name.starts_with(prefix))
        {
            leaked.push(crate_name.clone());
        }
    }
    assert!(
        leaked.is_empty(),
        "`id --no-default-features` (plain) leaked forbidden crates: {leaked:?}"
    );

    // Also verify `--no-default-features --features world-state` keeps execution,
    // web, ssh, db, tigerbeetle, and DHT crates absent.
    let world_state_crates =
        cargo_tree_crate_names(&["--no-default-features", "--features", "world-state"]);
    let ws_forbidden_exact = [
        "wasmtime",
        "id-web",
        "russh",
        "sqlx",
        "postgres",
        "tokio-postgres",
        "tigerbeetle",
        "n0-mainline",
        "iroh-mainline-address-lookup",
        "iroh-mainline-endpoint-discovery",
    ];
    let mut ws_leaked: Vec<String> = Vec::new();
    for crate_name in &world_state_crates {
        if ws_forbidden_exact.contains(&crate_name.as_str())
            || forbidden_prefixes
                .iter()
                .any(|prefix| crate_name.starts_with(prefix))
        {
            ws_leaked.push(crate_name.clone());
        }
    }
    assert!(
        ws_leaked.is_empty(),
        "`id --no-default-features --features world-state` leaked forbidden crates: {ws_leaked:?}"
    );
}

// =============================================================================
// 6. S4 — Fresh-Data-Dir CLI Walkthrough & Feature-Gated Refusal Verification
// =============================================================================

#[test]
fn s4_fresh_data_dir_cli_walkthrough() {
    let data_dir = tempfile::tempdir().expect("create fresh data dir");
    let work_dir = tempfile::tempdir().expect("create temp work dir");
    let payload = b"plain-profile-s4-walkthrough-payload\nsecond line\n";
    let input_path = work_dir.path().join("hello-plain.txt");
    fs::write(&input_path, payload).expect("write payload file");

    // 1. Initialize identity: `id --data-dir <dir> id`
    let id_out = Command::new(id_bin())
        .args(["--data-dir", data_dir.path().to_str().unwrap(), "id"])
        .output()
        .expect("run id id");
    assert!(
        id_out.status.success(),
        "id id failed: {}",
        String::from_utf8_lossy(&id_out.stderr)
    );
    let node_id = String::from_utf8(id_out.stdout)
        .expect("node id UTF-8")
        .trim()
        .to_owned();
    assert_eq!(
        node_id.len(),
        64,
        "expected 64-hex node ID, got `{node_id}`"
    );
    assert!(
        node_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
        "node ID must be lowercase hex, got `{node_id}`"
    );

    // 2. Store file: `id --data-dir <dir> put <file>`
    let put_out = Command::new(id_bin())
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "put",
            input_path.to_str().unwrap(),
        ])
        .output()
        .expect("run id put");
    assert!(
        put_out.status.success(),
        "id put failed: {}",
        String::from_utf8_lossy(&put_out.stderr)
    );
    let put_combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&put_out.stdout),
        String::from_utf8_lossy(&put_out.stderr),
    );
    assert!(
        put_combined.contains("stored:"),
        "expected `stored:` in put output, got:\n{put_combined}"
    );

    // 3. List stored files: `id --data-dir <dir> list`
    let list_out = Command::new(id_bin())
        .args(["--data-dir", data_dir.path().to_str().unwrap(), "list"])
        .output()
        .expect("run id list");
    assert!(
        list_out.status.success(),
        "id list failed: {}",
        String::from_utf8_lossy(&list_out.stderr)
    );
    let list_stdout = String::from_utf8(list_out.stdout).expect("list stdout UTF-8");
    assert!(
        list_stdout.contains("hello-plain.txt"),
        "expected hello-plain.txt in list output, got:\n{list_stdout}"
    );

    // 4. Retrieve exact bytes via `get <name> --stdout` and `cat <name>`.
    let get_out = Command::new(id_bin())
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "get",
            "hello-plain.txt",
            "--stdout",
        ])
        .output()
        .expect("run id get --stdout");
    assert!(
        get_out.status.success(),
        "id get --stdout failed: {}",
        String::from_utf8_lossy(&get_out.stderr)
    );
    assert_eq!(get_out.stdout.as_slice(), payload);

    let cat_out = Command::new(id_bin())
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "cat",
            "hello-plain.txt",
        ])
        .output()
        .expect("run id cat");
    assert!(
        cat_out.status.success(),
        "id cat failed: {}",
        String::from_utf8_lossy(&cat_out.stderr)
    );
    assert_eq!(cat_out.stdout.as_slice(), payload);

    // 5. Inspect auto-created tags: `id --data-dir <dir> tag list`
    let tag_out = Command::new(id_bin())
        .args([
            "--data-dir",
            data_dir.path().to_str().unwrap(),
            "tag",
            "list",
        ])
        .output()
        .expect("run id tag list");
    assert!(
        tag_out.status.success(),
        "id tag list failed: {}",
        String::from_utf8_lossy(&tag_out.stderr)
    );
    let tag_stdout = String::from_utf8(tag_out.stdout).expect("tag list stdout UTF-8");
    assert!(
        tag_stdout.contains("name"),
        "expected auto-created `name` tag in tag list, got:\n{tag_stdout}"
    );
}

#[test]
fn s4_feature_gated_commands_refuse_explicitly_when_disabled() {
    let data_dir = tempfile::tempdir().expect("create temp data dir");
    let data_dir_str = data_dir.path().to_str().unwrap();

    #[cfg(not(feature = "web"))]
    {
        let out = Command::new(id_bin())
            .args(["--data-dir", data_dir_str, "serve", "--web"])
            .output()
            .expect("run serve --web");
        assert!(!out.status.success(), "serve --web must refuse without web");
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            combined.contains("web"),
            "serve --web refusal must mention `web`, got:\n{combined}"
        );
    }

    #[cfg(not(feature = "ssh"))]
    {
        let out = Command::new(id_bin())
            .args([
                "--data-dir",
                data_dir_str,
                "serve",
                "--world",
                "--world-ssh-port",
                "2222",
            ])
            .output()
            .expect("run serve --world --world-ssh-port");
        assert!(
            !out.status.success(),
            "serve --world-ssh-port must refuse without ssh"
        );
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            combined.contains("ssh"),
            "serve --world-ssh-port refusal must mention `ssh`, got:\n{combined}"
        );
    }

    #[cfg(not(feature = "sandbox-exec"))]
    {
        let out = Command::new(id_bin())
            .args([
                "--data-dir",
                data_dir_str,
                "match-audit",
                "verify",
                "/tmp/nonexistent-match-audit.bin",
            ])
            .output()
            .expect("run match-audit verify");
        assert!(
            !out.status.success(),
            "match-audit must refuse without sandbox-exec"
        );
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            combined.contains("sandbox-exec"),
            "match-audit refusal must mention `sandbox-exec`, got:\n{combined}"
        );
    }

    #[cfg(not(feature = "world-state"))]
    {
        let out = Command::new(id_bin())
            .args([
                "--data-dir",
                data_dir_str,
                "world",
                "journal",
                "check",
                "/tmp/nonexistent-world-dir",
            ])
            .output()
            .expect("run world journal check");
        assert!(
            !out.status.success(),
            "world command must refuse without world-state"
        );
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            combined.contains("world-state"),
            "world refusal must mention `world-state`, got:\n{combined}"
        );

        let nav_out = Command::new(id_bin())
            .args([
                "--data-dir",
                data_dir_str,
                "nav",
                "neighbors",
                "root",
                "--board-store",
                "/tmp/nonexistent-board.db",
                "--board",
                "demo",
            ])
            .output()
            .expect("run nav --board-store");
        assert!(
            !nav_out.status.success(),
            "nav --board-store must refuse without world-state"
        );
        let nav_combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&nav_out.stdout),
            String::from_utf8_lossy(&nav_out.stderr)
        );
        assert!(
            nav_combined.contains("world-state"),
            "nav --board-store refusal must mention `world-state`, got:\n{nav_combined}"
        );
    }

    // Keep unused-variable quiet when all features are enabled (e.g. CI `--all-features`).
    let _ = data_dir_str;
}

// Sanity test confirming workspace crate version map includes core crates.
#[test]
fn s5_workspace_crate_versions_include_core_crates() {
    let versions: BTreeMap<String, String> =
        compiled_workspace_crate_versions().expect("parse workspace crate versions");
    for crate_name in ["id-core", "id-cli", "id-caps", "id-store", "id-worlds"] {
        assert!(
            versions.contains_key(crate_name),
            "ID_WORKSPACE_CRATE_VERSIONS missing `{crate_name}`"
        );
    }
}
