//! `BlockList` oracle: cross-kind isolation for identical byte values.
//!
//! Refs #10192

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct KindScopedBlock {
    kind: BlockKind,
    value: Vec<u8>,
}

impl BlockList for KindScopedBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == self.kind && value == self.value.as_slice()
    }
}

#[test]
fn blocking_bytes_under_topic_tag_does_not_block_peer_key() {
    let bytes = [42_u8; 32];
    let list = KindScopedBlock {
        kind: BlockKind::TopicTag,
        value: bytes.to_vec(),
    };

    assert_eq!(list.topic_tag_lookup(&bytes), BlockLookup::Blocked);
    assert_eq!(list.peer_lookup(&bytes), BlockLookup::Unblocked);
    assert_eq!(list.lookup(BlockKind::Ip, &bytes), BlockLookup::Unblocked);
}
