#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{MAX_POLICY_CHARS, Registry, SignedRegistryList};

fn signed_world(seed: u8, seq: u64, expires_at: u64) -> SignedAnnouncement {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: format!("World {seed}"),
        description: "Registry test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["reg".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&sk, ann).unwrap()
}

#[test]
fn registry_include_delist_publish_and_roundtrip() {
    let key = SigningKey::from_bytes(&[61; 32]);
    let mut reg = Registry::new(key.clone(), "open directory").unwrap();
    assert_eq!(reg.registry_key(), key.verifying_key().to_bytes());

    let w1 = signed_world(62, 1, 5_000);
    let w2 = signed_world(63, 1, 5_000);
    let w1_id = w1.announcement.world_id;
    let w2_id = w2.announcement.world_id;

    let seq1 = reg.include(w1, 1_500).unwrap();
    let seq2 = reg.include(w2, 1_600).unwrap();
    assert!(seq2 > seq1);
    reg.delist(w2_id, "policy breach", 1_700).unwrap();

    let published = reg.publish(1_800).unwrap();
    published.verify().unwrap();
    published.verify_from(&reg.registry_key()).unwrap();
    assert!(published.list.entry(&w1_id).is_some());
    assert!(published.list.tombstone(&w2_id).is_some());
    assert_eq!(published.list.live_entries(2_000).count(), 1);

    let wire = published.to_bytes().unwrap();
    let decoded = SignedRegistryList::from_bytes(&wire).unwrap();
    assert_eq!(decoded, published);
}

#[test]
fn registry_resume_and_retire_quietly() {
    let key = SigningKey::from_bytes(&[64; 32]);
    let mut reg = Registry::new(key.clone(), "curated").unwrap();
    let w = signed_world(65, 1, 5_000);
    let wid = w.announcement.world_id;
    reg.include(w, 1_500).unwrap();
    let first = reg.publish(1_600).unwrap();

    let mut resumed = Registry::resume(key, &first).unwrap();
    assert!(resumed.retire_quietly(&wid));
    assert!(!resumed.retire_quietly(&wid));
    let second = resumed.publish(1_700).unwrap();
    // Production retire_quietly docs (registry.rs): "The registry sequence
    // does not advance: nothing was published about the world by retiring it."
    assert_eq!(second.list.seq, first.list.seq);
    assert!(second.list.entry(&wid).is_none());
    assert!(second.list.tombstone(&wid).is_none());
}

#[test]
fn registry_rejects_oversized_policy_and_imports_from_peer() {
    let key_bad = SigningKey::from_bytes(&[66; 32]);
    assert!(Registry::new(key_bad, "x".repeat(MAX_POLICY_CHARS + 1)).is_err());

    let src_key = SigningKey::from_bytes(&[67; 32]);
    let dst_key = SigningKey::from_bytes(&[68; 32]);
    let mut src = Registry::new(src_key.clone(), "src").unwrap();
    let w = signed_world(69, 1, 5_000);
    let wid = w.announcement.world_id;
    src.include(w, 1_500).unwrap();
    let src_list = src.publish(1_600).unwrap();

    let mut dst = Registry::new(dst_key, "dst").unwrap();
    let report = dst
        .import(
            &src_list,
            Some(&src_key.verifying_key().to_bytes()),
            2_000,
            |_| true,
        )
        .unwrap();
    assert_eq!(report.included, vec![wid]);
    assert!(report.declined.is_empty());
}
