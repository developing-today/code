//! `BlockList` oracle: Arc<dyn BlockList> delegation preserves Indeterminate.
//!
//! Refs #10192

use std::sync::Arc;

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};

#[derive(Debug)]
struct CorruptBlockStore;

impl BlockList for CorruptBlockStore {
    fn is_blocked(&self, _kind: BlockKind, _value: &[u8]) -> bool {
        false
    }

    fn lookup(&self, _kind: BlockKind, _value: &[u8]) -> BlockLookup {
        BlockLookup::Indeterminate(BlockLookupFailure::Corrupt)
    }
}

#[test]
fn arc_wrapper_preserves_indeterminate_lookup_outcome() {
    let wrapped: Arc<dyn BlockList> = Arc::new(CorruptBlockStore);
    assert_eq!(
        wrapped.topic_tag_lookup(b"tag"),
        BlockLookup::Indeterminate(BlockLookupFailure::Corrupt)
    );
    assert!(!wrapped.topic_tag_blocked(b"tag"));
}
