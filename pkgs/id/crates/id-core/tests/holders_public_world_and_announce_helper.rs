#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::{announce, is_public_world, now_secs};
use iroh_base::SecretKey;
use iroh_blobs::Hash;

#[test]
fn is_public_world_accepts_only_public_and_public_prefix() {
    assert!(is_public_world("public"));
    assert!(is_public_world("public:"));
    assert!(is_public_world("public:community"));

    assert!(!is_public_world(""));
    assert!(!is_public_world("private"));
    assert!(!is_public_world("public_docs"));
    assert!(!is_public_world("PUBLIC"));
    assert!(!is_public_world("team:public:docs"));
}

#[test]
fn announce_helper_sets_hashes_and_nonzero_timestamp() {
    let id = SecretKey::from_bytes(&[9u8; 32]).public();
    let h = Hash::from([12u8; 32]);
    let before = now_secs();
    let ann = announce(id, Some("public:feed".to_owned()), vec![h]);
    let after = now_secs();

    assert_eq!(ann.node_id, id);
    assert_eq!(ann.world.as_deref(), Some("public:feed"));
    assert_eq!(ann.hashes, vec![h]);
    assert!(!ann.truncated);
    assert!(ann.timestamp_secs >= before && ann.timestamp_secs <= after);
}
