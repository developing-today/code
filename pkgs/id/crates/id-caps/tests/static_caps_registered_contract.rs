//! Contract test enforcing that every static capability literal across
//! `pkgs/id/` and sibling `pkgs/id-explorer/` is either registered in
//! `id-caps` (`catalog.rs` / `client.rs`) or explicitly justified in
//! `pkgs/id/scripts/static-caps-allowlist.json`.

use std::path::Path;
use std::process::Command;

#[test]
fn all_static_caps_are_registered_or_allowlisted() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let pkgs_id_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("id-caps must live at pkgs/id/crates/id-caps");
    let script = pkgs_id_root.join("scripts").join("check-static-caps.py");
    assert!(
        script.is_file(),
        "missing static-cap checker script at {}",
        script.display()
    );

    let output = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .arg("--catalog-root")
        .arg(pkgs_id_root)
        .output()
        .expect("failed to invoke python3 -I check-static-caps.py");

    assert!(
        output.status.success(),
        "check-static-caps.py failed (exit {:?}):\n--- stdout ---\n{}\n--- stderr ---\n{}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
