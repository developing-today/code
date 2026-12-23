//! Meta-oracles:
//! 1. Every one of the 30 spec §14 oracle names in `SPEC_ORACLES` has a
//!    matching `fn oracle_<name>` test inside `tests/*.rs`.
//! 2. Pure modules under `src/` (everything except `src/store.rs`) contain no
//!    `std::fs`, `std::process`, `std::net`, or `SystemTime` usage.

use std::fs;
use std::path::PathBuf;

use fleet_release::SPEC_ORACLES;

#[test]
fn oracle_index_complete() {
    assert_eq!(SPEC_ORACLES.len(), 30, "spec §14 defines 30 oracles");
    let tests_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut combined = String::new();
    for entry in fs::read_dir(&tests_dir).expect("read tests/") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("rs")
            && path.file_name().and_then(|s| s.to_str()) != Some("oracle_index.rs")
        {
            combined.push_str(&fs::read_to_string(&path).expect("read test file"));
            combined.push('\n');
        }
    }

    let mut missing = Vec::new();
    for oracle in SPEC_ORACLES {
        let fn_name = format!("fn oracle_{}", oracle.replace('-', "_"));
        if !combined.contains(&fn_name) {
            missing.push(*oracle);
        }
    }
    assert!(
        missing.is_empty(),
        "missing oracle tests for spec §14 entries: {missing:?}"
    );
}

#[test]
fn pure_modules_have_no_io() {
    let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let forbidden = ["std::fs", "std::process", "std::net", "SystemTime"];
    for entry in fs::read_dir(&src_dir).expect("read src/") {
        let entry = entry.expect("dir entry");
        let path = entry.path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name == "store.rs" || !name.ends_with(".rs") {
            continue;
        }
        let body = fs::read_to_string(&path).expect("read src file");
        for token in forbidden {
            assert!(
                !body.contains(token),
                "pure module src/{name} must not reference '{token}'"
            );
        }
    }
}
