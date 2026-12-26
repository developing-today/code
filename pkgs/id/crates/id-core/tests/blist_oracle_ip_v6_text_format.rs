//! `BlockList` oracle: IPv6 text formatting in `ip_blocked` / `ip_lookup`.
//!
//! Refs #10192

use std::net::{IpAddr, Ipv6Addr};

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct ExactIpBlock(&'static str);

impl BlockList for ExactIpBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == BlockKind::Ip && value == self.0.as_bytes()
    }
}

#[test]
fn ipv6_lookup_uses_canonical_text_representation() {
    let list = ExactIpBlock("2001:db8::1");
    let blocked = IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 1));
    let other = IpAddr::V6(Ipv6Addr::LOCALHOST);

    assert!(list.ip_blocked(&blocked));
    assert_eq!(list.ip_lookup(&blocked), BlockLookup::Blocked);
    assert!(!list.ip_blocked(&other));
    assert_eq!(list.ip_lookup(&other), BlockLookup::Unblocked);
}
