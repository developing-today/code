#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, Refusal};
use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};
use std::net::IpAddr;
use std::sync::Arc;

#[derive(Debug)]
struct MockBlockList {
    blocked_peer: [u8; 32],
    blocked_ip: String,
    indeterminate_peer: [u8; 32],
}

impl BlockList for MockBlockList {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        matches!(self.lookup(kind, value), BlockLookup::Blocked)
    }

    fn lookup(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        match kind {
            BlockKind::PeerKey if value == self.blocked_peer => BlockLookup::Blocked,
            BlockKind::PeerKey if value == self.indeterminate_peer => {
                BlockLookup::Indeterminate(BlockLookupFailure::Storage)
            }
            BlockKind::Ip if value == self.blocked_ip.as_bytes() => BlockLookup::Blocked,
            _ => BlockLookup::Unblocked,
        }
    }
}

#[test]
fn block_list_refuses_blocked_peer_and_direct_ip_and_fails_open_on_indeterminate() {
    let blocked_peer = [99u8; 32];
    let ok_peer = [1u8; 32];
    let indet_peer = [2u8; 32];
    let blocked_ip: IpAddr = "203.0.113.55".parse().unwrap();

    let blocks = Arc::new(MockBlockList {
        blocked_peer,
        blocked_ip: blocked_ip.to_string(),
        indeterminate_peer: indet_peer,
    });
    let mut eval = AbuseEvaluator::new(AbusePolicy::default(), [0u8; 32]).with_block_list(blocks);

    assert_eq!(
        eval.open_connection(blocked_peer, 0),
        Err(Refusal::blocked_by_operator())
    );
    assert_eq!(
        eval.open_connection_with_direct_ip(ok_peer, Some(blocked_ip), 0),
        Err(Refusal::blocked_by_operator())
    );
    // Relayed connection passes direct_ip = None -> not blocked by IP.
    assert!(
        eval.open_connection_with_direct_ip(ok_peer, None, 0)
            .is_ok()
    );
    // Indeterminate lookup fails open.
    assert!(eval.open_connection(indet_peer, 0).is_ok());
}
