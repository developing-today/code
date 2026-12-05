//! Persistent jurisdiction metadata for partitioned host worlds.

use std::fs;

use id_worlds::host::HostFile;
use tempfile::tempdir;

/// Oracle: loading and saving a host file preserves the world's immutable
/// partition label instead of silently discarding the routing authority.
#[test]
fn host_file_roundtrip_preserves_world_jurisdiction() {
    let root = tempdir().expect("temporary host root");
    let mut encoded = serde_json::to_value(HostFile::empty(root.path()))
        .expect("empty host file serializes");
    encoded["worlds"]["arena"] = serde_json::json!({
        "state": "asleep",
        "jurisdiction": "eu"
    });
    fs::write(
        HostFile::path_for(root.path()),
        serde_json::to_vec_pretty(&encoded).expect("partitioned host file encodes"),
    )
    .expect("partitioned host file writes");

    let loaded = HostFile::load(root.path()).expect("partitioned host file loads");
    let saved = serde_json::to_value(loaded).expect("loaded host file serializes");
    assert_eq!(
        saved["worlds"]["arena"]["jurisdiction"],
        "eu",
        "host persistence must not drop the immutable jurisdiction",
    );
}
