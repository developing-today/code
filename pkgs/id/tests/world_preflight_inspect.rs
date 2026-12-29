//! Exercise the same offline preflight command a terminal user runs.

#![expect(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::process::Command;

#[cfg(feature = "world-state")]
use id_caps::cap_expr::{CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc};
#[cfg(feature = "world-state")]
use id_caps::session_synth::{MAX_PREFLIGHT_MANIFEST_BYTES, WorldPreflightManifest};
#[cfg(feature = "world-state")]
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};

fn id_command() -> Command {
    let executable = std::env::var_os("CARGO_BIN_EXE_id")
        .or_else(|| option_env!("CARGO_BIN_EXE_id").map(Into::into))
        .expect("Cargo or the test runner must provide CARGO_BIN_EXE_id");
    Command::new(executable)
}

#[cfg(feature = "world-state")]
#[test]
fn world_preflight_reads_a_manifest_without_joining_or_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest.json");
    let manifest = WorldPreflightManifest::build(
        "example-world",
        "example-release",
        PurityLevel::UnscopedImpure,
        vec!["roc-world".to_owned()],
        &CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::atom("Ui"),
            optional: vec![],
        },
        &CapOfferSet::from_names(["Ui"]),
        None,
        vec![],
        None,
        &PROVIDER_REGISTRY,
    )
    .unwrap();
    let original = manifest.to_canonical_json().unwrap().into_bytes();
    fs::write(&path, &original).unwrap();

    let invoke = |json| {
        let mut command = id_command();
        command
            .args(["world", "preflight", "--manifest"])
            .arg(&path);
        if json {
            command.arg("--json");
        }
        command.current_dir(dir.path()).output().unwrap()
    };
    let output = invoke(false);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("Offline parity preview"));
    assert!(stdout.contains("example-world"));
    assert!(stdout.contains("no live host, release trust, or admission check"));
    let json_output = invoke(true);
    assert!(json_output.status.success(), "{json_output:?}");
    assert!(json_output.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&json_output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    assert_eq!(report["world_id"], "example-world");
    assert_eq!(report["manifest_digest"], manifest.manifest_digest);
    assert_eq!(report["surface"], "cli_terminal");
    assert_eq!(report["verification"], "local_manifest_integrity");
    assert_eq!(report["live_checks_performed"], false);
    assert_eq!(
        report["parity_card"].as_str(),
        stdout.split_once('\n').map(|(_, body)| body)
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    let mut changed = serde_json::to_value(&manifest).unwrap();
    changed["world_id"] = serde_json::json!("different-world");
    fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
    let rejected = invoke(true);
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&rejected.stderr)
            .contains("verify local preflight manifest integrity")
    );

    fs::write(&path, vec![b' '; MAX_PREFLIGHT_MANIFEST_BYTES + 1]).unwrap();
    let oversized = invoke(false);
    assert!(!oversized.status.success());
    assert!(oversized.stdout.is_empty());
}

#[cfg(feature = "world-state")]
#[test]
fn world_preflight_rejects_oversize_before_utf8_validation() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest.json");
    let invoke = || {
        id_command()
            .args(["world", "preflight", "--manifest"])
            .arg(&path)
            .current_dir(dir.path())
            .output()
            .unwrap()
    };

    // The file is valid UTF-8, but the bounded read stops inside the final character.
    let mut oversized = vec![b' '; MAX_PREFLIGHT_MANIFEST_BYTES];
    oversized.extend_from_slice("é".as_bytes());
    fs::write(&path, &oversized).unwrap();
    let result = invoke();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains(&format!("exceeds {MAX_PREFLIGHT_MANIFEST_BYTES} bytes"))
    );
    assert_eq!(fs::read(&path).unwrap(), oversized);

    // A short incomplete character remains a UTF-8 error, not a size error.
    fs::write(&path, [0xc3]).unwrap();
    let result = invoke();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(stderr.contains("read preflight manifest as UTF-8"));
    assert!(!stderr.contains("exceeds"));
}

#[cfg(feature = "world-state")]
#[test]
fn world_preflight_expected_digest_refuses_other_valid_manifests() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest.json");
    let build = |world: &str| {
        WorldPreflightManifest::build(
            world,
            "example-release",
            PurityLevel::UnscopedImpure,
            vec!["roc-world".to_owned()],
            &CapRequirementsDoc {
                schema_version: CAP_EXPR_SCHEMA_VERSION,
                required: CapExpr::atom("Ui"),
                optional: vec![],
            },
            &CapOfferSet::from_names(["Ui"]),
            None,
            vec![],
            None,
            &PROVIDER_REGISTRY,
        )
        .unwrap()
    };
    let first = build("example-world");
    let second = build("another-world");
    assert_ne!(first.manifest_digest, second.manifest_digest);
    fs::write(&path, second.to_canonical_json().unwrap()).unwrap();
    let invoke = |json: bool, expected: &str| {
        let mut command = id_command();
        command
            .args(["world", "preflight", "--manifest"])
            .arg(&path);
        command.args(["--expect-manifest-digest", expected]);
        if json {
            command.arg("--json");
        }
        command.current_dir(dir.path()).output().unwrap()
    };
    for json in [false, true] {
        let matched = invoke(json, &second.manifest_digest);
        assert!(matched.status.success(), "{matched:?}");
        let mismatched = invoke(json, &first.manifest_digest);
        assert!(!mismatched.status.success());
        assert!(mismatched.stdout.is_empty());
        assert!(String::from_utf8_lossy(&mismatched.stderr).contains("does not match"));
    }
    // The pin identifies the validated manifest, not its textual whitespace.
    let original = invoke(true, &second.manifest_digest);
    assert!(original.status.success(), "{original:?}");
    let mut bounded = second.to_canonical_json().unwrap().into_bytes();
    assert!(bounded.len() < MAX_PREFLIGHT_MANIFEST_BYTES);
    bounded.resize(MAX_PREFLIGHT_MANIFEST_BYTES, b' ');
    fs::write(&path, &bounded).unwrap();
    let exactly_max = invoke(true, &second.manifest_digest);
    assert!(exactly_max.status.success(), "{exactly_max:?}");
    assert_eq!(exactly_max.stdout, original.stdout);
    assert!(exactly_max.stderr.is_empty());
    assert_eq!(fs::read(&path).unwrap(), bounded);

    bounded.push(b' ');
    fs::write(&path, &bounded).unwrap();
    let over = invoke(true, &second.manifest_digest);
    assert!(!over.status.success());
    assert!(over.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&over.stderr)
            .contains(&format!("exceeds {MAX_PREFLIGHT_MANIFEST_BYTES} bytes"))
    );
    assert_eq!(fs::read(&path).unwrap(), bounded);

    let malformed = invoke(true, "not-a-digest");
    assert!(!malformed.status.success() && malformed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&malformed.stderr).contains("64 lowercase hexadecimal"));
}

#[cfg(not(feature = "world-state"))]
#[test]
fn world_preflight_minimal_build_refuses_without_a_report_or_file_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("manifest.json");
    let original = b"untouched fixture";
    fs::write(&path, original).unwrap();

    let output = id_command()
        .args(["world", "preflight", "--manifest"])
        .arg(&path)
        .arg("--json")
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(!output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("this build has no world-state support")
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
