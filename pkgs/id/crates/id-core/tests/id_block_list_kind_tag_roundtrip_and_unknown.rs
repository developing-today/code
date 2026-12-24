#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::block_list::BlockKind;

#[test]
fn block_kind_tags_roundtrip_and_reject_unknown_values() {
    assert_eq!(BlockKind::PeerKey.tag(), 0);
    assert_eq!(BlockKind::Ip.tag(), 1);
    assert_eq!(BlockKind::TopicTag.tag(), 2);

    assert_eq!(BlockKind::from_tag(0), Some(BlockKind::PeerKey));
    assert_eq!(BlockKind::from_tag(1), Some(BlockKind::Ip));
    assert_eq!(BlockKind::from_tag(2), Some(BlockKind::TopicTag));

    for tag in 3u8..=255 {
        assert_eq!(BlockKind::from_tag(tag), None);
    }
}
