//! `BlockList` oracle: `BlockKind` tag encoding round-trip.
//!
//! Refs #10192

use id_core::block_list::BlockKind;

#[test]
fn block_kind_tags_roundtrip_and_unknown_tags_return_none() {
    assert_eq!(BlockKind::PeerKey.tag(), 0);
    assert_eq!(BlockKind::Ip.tag(), 1);
    assert_eq!(BlockKind::TopicTag.tag(), 2);

    assert_eq!(BlockKind::from_tag(0), Some(BlockKind::PeerKey));
    assert_eq!(BlockKind::from_tag(1), Some(BlockKind::Ip));
    assert_eq!(BlockKind::from_tag(2), Some(BlockKind::TopicTag));
    assert_eq!(BlockKind::from_tag(3), None);
    assert_eq!(BlockKind::from_tag(u8::MAX), None);
}
