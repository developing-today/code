//! `BlockList` oracle: `topic_tag_blocked` and `topic_tag_lookup` dispatch.
//!
//! Refs #10192

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct TagBlock(Vec<u8>);

impl BlockList for TagBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == BlockKind::TopicTag && value == self.0.as_slice()
    }
}

#[test]
fn topic_tag_helpers_match_exact_raw_bytes() {
    let list = TagBlock(b"world:blocked".to_vec());

    assert!(list.topic_tag_blocked(b"world:blocked"));
    assert_eq!(
        list.topic_tag_lookup(b"world:blocked"),
        BlockLookup::Blocked
    );
    assert!(!list.topic_tag_blocked(b"world:allowed"));
    assert_eq!(
        list.topic_tag_lookup(b"world:allowed"),
        BlockLookup::Unblocked
    );
}
