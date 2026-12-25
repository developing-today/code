#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};

#[derive(Debug)]
struct StaticBlockList {
    peer: [u8; 32],
    topic: Vec<u8>,
    ip_text: Vec<u8>,
    indeterminate_topic: Vec<u8>,
}

impl BlockList for StaticBlockList {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        match kind {
            BlockKind::PeerKey => value == self.peer,
            BlockKind::TopicTag => value == self.topic.as_slice(),
            BlockKind::Ip => value == self.ip_text.as_slice(),
        }
    }

    fn lookup(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        if kind == BlockKind::TopicTag && value == self.indeterminate_topic.as_slice() {
            return BlockLookup::Indeterminate(BlockLookupFailure::Storage);
        }
        if self.is_blocked(kind, value) {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

#[test]
fn block_list_helpers_and_arc_delegation_preserve_outcomes() {
    let blocked_peer = [0xABu8; 32];
    let other_peer = [0x01u8; 32];
    let blocked_ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7));
    let other_ip = IpAddr::V6(Ipv6Addr::LOCALHOST);

    let list: Arc<dyn BlockList> = Arc::new(StaticBlockList {
        peer: blocked_peer,
        topic: b"blocked-world".to_vec(),
        ip_text: b"198.51.100.7".to_vec(),
        indeterminate_topic: b"corrupt-world".to_vec(),
    });

    assert!(list.peer_blocked(&blocked_peer));
    assert_eq!(list.peer_lookup(&blocked_peer), BlockLookup::Blocked);
    assert!(!list.peer_blocked(&other_peer));
    assert_eq!(list.peer_lookup(&other_peer), BlockLookup::Unblocked);

    assert!(list.topic_tag_blocked(b"blocked-world"));
    assert_eq!(
        list.topic_tag_lookup(b"blocked-world"),
        BlockLookup::Blocked
    );
    assert!(!list.topic_tag_blocked(b"corrupt-world"));
    assert_eq!(
        list.topic_tag_lookup(b"corrupt-world"),
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    );

    assert!(list.ip_blocked(&blocked_ip));
    assert_eq!(list.ip_lookup(&blocked_ip), BlockLookup::Blocked);
    assert!(!list.ip_blocked(&other_ip));
    assert_eq!(list.ip_lookup(&other_ip), BlockLookup::Unblocked);
}
