//! ABI scope: host-side Rust oracle test (`id_core::block_list`); defines no
//! C/WASM FFI exports or Roc platform shims. Guest-to-host ABI contracts live
//! in `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! `BlockList` oracle: IPv4 text formatting in `ip_blocked` / `ip_lookup`.
//!
//! Refs #10192

use std::net::{IpAddr, Ipv4Addr};

use id_core::block_list::{BlockKind, BlockList, BlockLookup};

#[derive(Debug)]
struct ExactIpBlock(&'static str);

impl BlockList for ExactIpBlock {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        kind == BlockKind::Ip && value == self.0.as_bytes()
    }
}

#[test]
fn ipv4_lookup_uses_canonical_text_representation() {
    let list = ExactIpBlock("198.51.100.7");
    let blocked = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7));
    let other = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 8));

    assert!(list.ip_blocked(&blocked));
    assert_eq!(list.ip_lookup(&blocked), BlockLookup::Blocked);
    assert!(!list.ip_blocked(&other));
    assert_eq!(list.ip_lookup(&other), BlockLookup::Unblocked);
}
