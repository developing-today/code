//! `BlockList` oracle: default `lookup()` derives from `is_blocked()`.
//!
//! Refs #10192

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct StaticTagBlock(&'static [u8]);

impl BlockList for StaticTagBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == BlockKind::TopicTag && value == self.0
    }
}

#[test]
fn default_lookup_maps_bool_to_definite_outcomes() {
    let list = StaticTagBlock(b"spam");
    assert_eq!(
        list.lookup(BlockKind::TopicTag, b"spam"),
        BlockLookup::Blocked
    );
    assert_eq!(
        list.lookup(BlockKind::TopicTag, b"clean"),
        BlockLookup::Unblocked
    );
}
