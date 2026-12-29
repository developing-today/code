//! `BlockList` oracle: `lookup()` preserves Indeterminate while `is_blocked()` fails open.
//!
//! Refs #10192

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};

#[derive(Debug)]
struct FailingBlockStore;

impl BlockList for FailingBlockStore {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        self.lookup(kind, value).is_blocked()
    }

    fn lookup(&self, _kind: BlockKind, _value: &[u8]) -> BlockLookup {
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    }
}

#[test]
fn lookup_preserves_storage_failure_while_bool_fails_open() {
    let store = FailingBlockStore;
    assert_eq!(
        store.peer_lookup(&[3_u8; 32]),
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    );
    assert!(!store.peer_blocked(&[3_u8; 32]));
}
