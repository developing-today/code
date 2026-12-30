//! Spec-derived test table: `block_list` vocabulary and dual-stack lookup (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/block_list.rs`:
//! - `BlockKind` tag bytes are fixed (`PeerKey = 0`, `Ip = 1`, `TopicTag = 2`);
//!   `from_tag` returns `None` for any other byte.
//! - `BlockLookup::is_blocked()` fails open: only `BlockLookup::Blocked` returns
//!   `true`; `Unblocked` and all `Indeterminate(_)` variants return `false`.
//! - `BlockLookupFailure::as_str()` maps each failure category to its operator label.
//! - `BlockList::ip_lookup` and `ip_blocked` check both the literal IPv6 text form
//!   and the mapped IPv4 text form for IPv4-mapped IPv6 addresses (`::ffff:a.b.c.d`).
//!   In `ip_lookup`, a definite `Blocked` on either form wins over `Indeterminate`,
//!   and `Indeterminate` on the primary form is preserved if the mapped check is
//!   `Unblocked`.
//! - `Arc<T>` delegates `is_blocked` and `lookup` transparently.
//!
//! Coverage statement: covers `BlockKind` tag bijection, `BlockLookup` fail-open
//! semantics, `BlockLookupFailure` labels, default trait helpers, `Arc` delegation,
//! and dual-stack IPv4-mapped IPv6 precedence.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use id_core::block_list::{BlockKind, BlockList, BlockLookup, BlockLookupFailure};

#[derive(Debug)]
struct TableBlockList {
    blocked: Vec<(BlockKind, Vec<u8>)>,
    failures: Vec<(BlockKind, Vec<u8>, BlockLookupFailure)>,
}

impl BlockList for TableBlockList {
    fn is_blocked(&self, kind: BlockKind, value: &[u8]) -> bool {
        self.blocked
            .iter()
            .any(|(k, v)| *k == kind && v.as_slice() == value)
    }

    fn lookup(&self, kind: BlockKind, value: &[u8]) -> BlockLookup {
        if let Some((_, _, failure)) = self
            .failures
            .iter()
            .find(|(k, v, _)| *k == kind && v.as_slice() == value)
        {
            return BlockLookup::Indeterminate(*failure);
        }
        if self.is_blocked(kind, value) {
            BlockLookup::Blocked
        } else {
            BlockLookup::Unblocked
        }
    }
}

#[test]
fn spec_table_block_kind_tags_and_lookup_labels() {
    let tag_cases: [(u8, Option<BlockKind>); 6] = [
        (0, Some(BlockKind::PeerKey)),
        (1, Some(BlockKind::Ip)),
        (2, Some(BlockKind::TopicTag)),
        (3, None),
        (127, None),
        (255, None),
    ];

    for (tag, expected) in tag_cases {
        assert_eq!(BlockKind::from_tag(tag), expected, "tag {tag}");
        if let Some(kind) = expected {
            assert_eq!(kind.tag(), tag);
        }
    }

    let lookup_cases: [(BlockLookup, bool); 5] = [
        (BlockLookup::Blocked, true),
        (BlockLookup::Unblocked, false),
        (
            BlockLookup::Indeterminate(BlockLookupFailure::Corrupt),
            false,
        ),
        (
            BlockLookup::Indeterminate(BlockLookupFailure::Storage),
            false,
        ),
        (
            BlockLookup::Indeterminate(BlockLookupFailure::Unavailable),
            false,
        ),
    ];
    for (outcome, expected_bool) in lookup_cases {
        assert_eq!(outcome.is_blocked(), expected_bool);
    }

    let label_cases: [(BlockLookupFailure, &str); 3] = [
        (BlockLookupFailure::Corrupt, "corrupt block row"),
        (BlockLookupFailure::Storage, "block storage read failed"),
        (BlockLookupFailure::Unavailable, "block list unavailable"),
    ];
    for (failure, expected_label) in label_cases {
        assert_eq!(failure.as_str(), expected_label);
    }
}

#[test]
fn spec_table_peer_topic_and_arc_delegation() {
    let blocked_peer = [0xaa; 32];
    let failed_peer = [0xbb; 32];
    let clean_peer = [0xcc; 32];

    let list = Arc::new(TableBlockList {
        blocked: vec![
            (BlockKind::PeerKey, blocked_peer.to_vec()),
            (BlockKind::TopicTag, b"world:alpha".to_vec()),
        ],
        failures: vec![
            (
                BlockKind::PeerKey,
                failed_peer.to_vec(),
                BlockLookupFailure::Storage,
            ),
            (
                BlockKind::TopicTag,
                b"world:corrupt".to_vec(),
                BlockLookupFailure::Corrupt,
            ),
        ],
    });

    assert_eq!(list.peer_lookup(&blocked_peer), BlockLookup::Blocked);
    assert!(list.peer_blocked(&blocked_peer));
    assert_eq!(
        list.peer_lookup(&failed_peer),
        BlockLookup::Indeterminate(BlockLookupFailure::Storage)
    );
    assert!(!list.peer_blocked(&failed_peer));
    assert_eq!(list.peer_lookup(&clean_peer), BlockLookup::Unblocked);
    assert!(!list.peer_blocked(&clean_peer));

    assert_eq!(list.topic_tag_lookup(b"world:alpha"), BlockLookup::Blocked);
    assert!(list.topic_tag_blocked(b"world:alpha"));
    assert_eq!(
        list.topic_tag_lookup(b"world:corrupt"),
        BlockLookup::Indeterminate(BlockLookupFailure::Corrupt)
    );
    assert!(!list.topic_tag_blocked(b"world:corrupt"));
    assert_eq!(list.topic_tag_lookup(b"world:beta"), BlockLookup::Unblocked);
}

#[test]
fn spec_table_dual_stack_ipv4_mapped_ipv6_precedence() {
    let v4_blocked = Ipv4Addr::new(192, 0, 2, 10);
    let v4_fail_mapped = Ipv4Addr::new(192, 0, 2, 20);
    let v4_primary_fail_only = Ipv4Addr::new(192, 0, 2, 30);
    let v4_primary_fail_mapped_blocked = Ipv4Addr::new(192, 0, 2, 40);
    let v4_clean = Ipv4Addr::new(192, 0, 2, 50);

    let mapped_blocked = IpAddr::V6(v4_blocked.to_ipv6_mapped());
    let mapped_fail = IpAddr::V6(v4_fail_mapped.to_ipv6_mapped());
    let mapped_primary_fail = IpAddr::V6(v4_primary_fail_only.to_ipv6_mapped());
    let mapped_primary_fail_v4_blocked =
        IpAddr::V6(v4_primary_fail_mapped_blocked.to_ipv6_mapped());
    let mapped_clean = IpAddr::V6(v4_clean.to_ipv6_mapped());
    let native_v6 = IpAddr::V6(Ipv6Addr::new(0x2001, 0x0db8, 0, 0, 0, 0, 0, 1));

    let list = TableBlockList {
        blocked: vec![
            (BlockKind::Ip, v4_blocked.to_string().into_bytes()),
            (
                BlockKind::Ip,
                v4_primary_fail_mapped_blocked.to_string().into_bytes(),
            ),
            (BlockKind::Ip, native_v6.to_string().into_bytes()),
        ],
        failures: vec![
            (
                BlockKind::Ip,
                v4_fail_mapped.to_string().into_bytes(),
                BlockLookupFailure::Unavailable,
            ),
            (
                BlockKind::Ip,
                mapped_primary_fail.to_string().into_bytes(),
                BlockLookupFailure::Storage,
            ),
            (
                BlockKind::Ip,
                mapped_primary_fail_v4_blocked.to_string().into_bytes(),
                BlockLookupFailure::Corrupt,
            ),
        ],
    };

    let cases: [(&str, IpAddr, BlockLookup, bool); 7] = [
        (
            "direct_v4_blocked",
            IpAddr::V4(v4_blocked),
            BlockLookup::Blocked,
            true,
        ),
        (
            "mapped_v6_inherits_v4_block",
            mapped_blocked,
            BlockLookup::Blocked,
            true,
        ),
        (
            "mapped_v6_surfaces_mapped_failure",
            mapped_fail,
            BlockLookup::Indeterminate(BlockLookupFailure::Unavailable),
            false,
        ),
        (
            "mapped_v6_preserves_primary_failure_when_v4_unblocked",
            mapped_primary_fail,
            BlockLookup::Indeterminate(BlockLookupFailure::Storage),
            false,
        ),
        (
            "mapped_v6_v4_block_beats_primary_failure",
            mapped_primary_fail_v4_blocked,
            BlockLookup::Blocked,
            true,
        ),
        (
            "mapped_v6_clean",
            mapped_clean,
            BlockLookup::Unblocked,
            false,
        ),
        ("native_v6_blocked", native_v6, BlockLookup::Blocked, true),
    ];

    for (name, ip, expected_lookup, expected_blocked) in cases {
        assert_eq!(list.ip_lookup(&ip), expected_lookup, "ip_lookup {name}");
        assert_eq!(list.ip_blocked(&ip), expected_blocked, "ip_blocked {name}");
    }
}
