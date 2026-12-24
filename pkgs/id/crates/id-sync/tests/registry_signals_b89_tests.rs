#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};

fn signed_world(seed: u8, seq: u64, issued_at: u64, expires_at: u64) -> SignedAnnouncement {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: "Signal World".to_owned(),
        description: "Tracked across snapshots".to_owned(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sig".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&sk, ann).unwrap()
}

#[test]
fn history_tracks_delist_and_relist_transitions() {
    let reg_key = SigningKey::from_bytes(&[81; 32]);
    let mut reg = Registry::new(reg_key, "curated").unwrap();

    let w1 = signed_world(82, 1, 1_000, 10_000);
    let wid = w1.announcement.world_id;
    reg.include(w1, 1_100).unwrap();
    let snap1 = reg.publish(1_200).unwrap();

    reg.delist(wid, "paused", 1_300).unwrap();
    let snap2 = reg.publish(1_400).unwrap();

    let w2 = signed_world(82, 2, 1_500, 10_000);
    reg.include(w2, 1_600).unwrap();
    let snap3 = reg.publish(1_700).unwrap();

    let snaps = [snap1, snap2, snap3];
    let signals = SignalLists::verified(&snaps).unwrap();
    let history = signals.history(&wid);
    assert_eq!(history.len(), 1);
    assert!(history[0].relisted());
    assert!(matches!(
        history[0].current(),
        Some(HistoryState::Listed { .. })
    ));
}

#[test]
fn continuity_computes_span_and_latest_link() {
    let reg_key = SigningKey::from_bytes(&[83; 32]);
    let mut reg = Registry::new(reg_key, "curated").unwrap();
    let w1 = signed_world(84, 1, 1_000, 5_000);
    let wid = w1.announcement.world_id;
    reg.include(w1, 1_100).unwrap();
    let s1 = reg.publish(1_200).unwrap();

    let w2 = signed_world(84, 2, 2_500, 6_500);
    reg.include(w2, 2_600).unwrap();
    let s2 = reg.publish(2_700).unwrap();

    let snaps = [s1, s2];
    let signals = SignalLists::verified(&snaps).unwrap();
    let cont = signals.continuity(&wid);
    assert_eq!(cont.links.len(), 2);
    assert_eq!(cont.span_seconds(), 1_500);
    assert_eq!(cont.latest().map(|l| l.seq), Some(2));
    assert!(cont.regressions.is_empty());
}

#[test]
fn signals_marks_world_contested_when_one_curator_delists() {
    let k1 = SigningKey::from_bytes(&[85; 32]);
    let k2 = SigningKey::from_bytes(&[86; 32]);
    let mut r1 = Registry::new(k1, "p1").unwrap();
    let mut r2 = Registry::new(k2, "p2").unwrap();
    let w = signed_world(87, 1, 1_000, 10_000);
    let wid = w.announcement.world_id;

    r1.include(w.clone(), 1_100).unwrap();
    r2.include(w, 1_100).unwrap();
    r2.delist(wid, "disputed", 1_200).unwrap();
    let snaps = [r1.publish(1_300).unwrap(), r2.publish(1_300).unwrap()];

    let sigs = SignalLists::verified(&snaps).unwrap();
    let ws = sigs.signals(&wid, 1_400);
    assert_eq!(ws.curators.len(), 1);
    assert!(ws.contested);
}
