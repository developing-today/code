#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::block_list::BlockKind;

#[test]
fn block_kind_tag_round_trips_and_rejects_unknown_bytes() {
    let cases = [
        (BlockKind::PeerKey, 0u8),
        (BlockKind::Ip, 1u8),
        (BlockKind::TopicTag, 2u8),
    ];
    for (kind, expected_tag) in cases {
        assert_eq!(kind.tag(), expected_tag);
        assert_eq!(BlockKind::from_tag(expected_tag), Some(kind));
    }
    for unknown in 3u8..=u8::MAX {
        assert_eq!(BlockKind::from_tag(unknown), None);
    }
}
