#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};

#[derive(Debug)]
struct FailingList;

impl BlockList for FailingList {
    fn is_blocked(&self, _kind: BlockKind, _value: &[u8]) -> bool {
        false
    }

    fn lookup(&self, _kind: BlockKind, _value: &[u8]) -> BlockLookup {
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    }
}

#[test]
fn arc_delegates_lookup_without_erasing_indeterminate() {
    let list: Arc<dyn BlockList> = Arc::new(FailingList);
    let peer = [0x01; 32];
    let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);

    assert!(!list.peer_blocked(&peer));
    assert_eq!(
        list.peer_lookup(&peer),
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    );
    assert_eq!(
        list.topic_tag_lookup(b"t"),
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    );
    assert_eq!(
        list.ip_lookup(&ip),
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    );
}
