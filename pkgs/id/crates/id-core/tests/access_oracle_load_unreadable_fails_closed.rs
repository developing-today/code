//! `AccessPolicy` oracle: unreadable allow file fails closed.
//!
//! Refs #10192

#![expect(clippy::expect_used)]

use id_core::access::{ALLOWED_NODES_FILE, load_allowed_nodes};

#[test]
fn load_allowed_nodes_fails_closed_on_invalid_utf8_file() {
    let dir = std::env::temp_dir().join(format!("access-oracle-badutf8-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    std::fs::write(dir.join(ALLOWED_NODES_FILE), [0xff_u8, 0xfe, 0x00, 0x01]).expect("write bytes");

    assert_eq!(load_allowed_nodes(&dir), [] as [iroh_base::EndpointId; 0]);
    let _ = std::fs::remove_dir_all(&dir);
}
