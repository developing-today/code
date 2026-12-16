//! Contract tests for `atlas_core::cold`.

use atlas_core::cold::ColdShard;

#[test]
fn open_rejects_empty_and_invalid_magic_buffers() {
    assert!(ColdShard::open(b"").is_err());
    assert!(ColdShard::open(b"NOTATLAS").is_err());
    let zeros = vec![0u8; 256];
    assert!(ColdShard::open(&zeros).is_err());
}
