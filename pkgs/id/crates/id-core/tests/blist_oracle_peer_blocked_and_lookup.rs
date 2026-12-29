//! `BlockList` oracle: `peer_blocked` and `peer_lookup` dispatch.
//!
//! Refs #10192

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct SinglePeerBlock([u8; 32]);

impl BlockList for SinglePeerBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == BlockKind::PeerKey && value == self.0.as_slice()
    }
}

#[test]
fn peer_helpers_query_peer_key_kind_with_32_bytes() {
    let blocked = [9_u8; 32];
    let allowed = [1_u8; 32];
    let list = SinglePeerBlock(blocked);

    assert!(list.peer_blocked(&blocked));
    assert_eq!(list.peer_lookup(&blocked), BlockLookup::Blocked);
    assert!(!list.peer_blocked(&allowed));
    assert_eq!(list.peer_lookup(&allowed), BlockLookup::Unblocked);
}
