//! `AccessPolicy` oracle: `load_allowed_nodes` reads `ALLOWED_NODES_FILE`.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::access::{ALLOWED_NODES_FILE, load_allowed_nodes};
use iroh_base::SecretKey;

#[test]
fn load_allowed_nodes_reads_valid_entries_from_file() {
    let dir = std::env::temp_dir().join(format!("access-oracle-read-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let peer = SecretKey::from_bytes(&[15_u8; 32]).public();
    std::fs::write(dir.join(ALLOWED_NODES_FILE), format!("{peer}\n")).expect("write allow file");

    assert_eq!(load_allowed_nodes(&dir), vec![peer]);
    let _ = std::fs::remove_dir_all(&dir);
}
