#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct StaticBlocks {
    peer: [u8; 32],
    topic: Vec<u8>,
    ip_text: Vec<u8>,
}

impl BlockList for StaticBlocks {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        match kind {
            BlockKind::PeerKey => value == self.peer,
            BlockKind::TopicTag => value == self.topic.as_slice(),
            BlockKind::Ip => value == self.ip_text.as_slice(),
        }
    }
}

#[test]
fn default_trait_helpers_route_to_is_blocked_and_format_ip_text() {
    let blocked_peer = [0xaa; 32];
    let other_peer = [0xbb; 32];
    let ipv4 = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    let ipv6 = IpAddr::V6(Ipv6Addr::LOCALHOST);

    let list = StaticBlocks {
        peer: blocked_peer,
        topic: b"spam-world".to_vec(),
        ip_text: b"192.0.2.10".to_vec(),
    };

    assert!(list.peer_blocked(&blocked_peer));
    assert_eq!(list.peer_lookup(&blocked_peer), BlockLookup::Blocked);
    assert!(!list.peer_blocked(&other_peer));
    assert_eq!(list.peer_lookup(&other_peer), BlockLookup::Unblocked);

    assert!(list.topic_tag_blocked(b"spam-world"));
    assert_eq!(list.topic_tag_lookup(b"spam-world"), BlockLookup::Blocked);
    assert!(!list.topic_tag_blocked(b"clean-world"));

    assert!(list.ip_blocked(&ipv4));
    assert_eq!(list.ip_lookup(&ipv4), BlockLookup::Blocked);
    assert!(!list.ip_blocked(&ipv6));
    assert_eq!(list.ip_lookup(&ipv6), BlockLookup::Unblocked);
}
