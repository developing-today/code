#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};

fn world_ann(key: &SigningKey, seq: u64, issued_at: u64) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Signal World".to_owned(),
        description: "desc".to_owned(),
        subject: Subject::Program {
            content_hash: [7u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + 5_000,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).unwrap()
}

#[test]
fn signal_lists_tracks_curators_history_and_continuity() {
    let reg_key = SigningKey::from_bytes(&[61u8; 32]);
    let world_key = SigningKey::from_bytes(&[62u8; 32]);
    let world_id = world_key.verifying_key().to_bytes();

    let mut reg = Registry::new(reg_key, "signals policy").unwrap();
    reg.include(world_ann(&world_key, 1, 1_000), 1_050).unwrap();
    let list1 = reg.publish(1_100).unwrap();

    reg.delist(world_id, "pause", 1_200).unwrap();
    let list2 = reg.publish(1_250).unwrap();

    reg.include(world_ann(&world_key, 2, 1_300), 1_350).unwrap();
    let list3 = reg.publish(1_400).unwrap();

    let lists = [list1, list2, list3];
    let signals = SignalLists::verified(&lists).unwrap();
    assert_eq!(signals.curators(&world_id, 1_500).len(), 1);

    let history = signals.history(&world_id);
    assert_eq!(history.len(), 1);
    assert!(history[0].relisted());
    assert!(matches!(
        history[0].current(),
        Some(HistoryState::Listed { .. })
    ));

    let continuity = signals.continuity(&world_id);
    assert_eq!(continuity.links.len(), 2);
    assert_eq!(continuity.span_seconds(), 300);
}
