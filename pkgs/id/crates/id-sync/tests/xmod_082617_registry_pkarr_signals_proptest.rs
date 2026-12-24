#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `registry`,
//! `announcement_pkarr`, and `registry_signals` (Run 20261224-082617).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::registry::{MAX_POLICY_CHARS, Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _-]{1,24}".prop_map(String::from)
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn make_announcement(
    world_key: &SigningKey,
    name: String,
    occupancy: Occupancy,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name,
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: {
                let mut endpoint_seed = world_key.to_bytes();
                endpoint_seed[0] ^= 0xFF;
                SigningKey::from_bytes(&endpoint_seed)
                    .verifying_key()
                    .to_bytes()
            },
            relay: None,
        },
        occupancy,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    }
}

proptest! {
    #[test]
    fn pkarr_z32_encode_and_item_relay_payload_roundtrip(
        world_seed in any::<[u8; 32]>(),
        raw_bytes in prop::collection::vec(any::<u8>(), 0..48),
        name in arb_name(),
        occupancy in arb_occupancy(),
        issued_at in 1_000u64..100_000,
        seq in 1u64..1_000,
    ) {
        let z = z32_encode(&raw_bytes);
        prop_assert!(z.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
        if raw_bytes.len() == 32 {
            prop_assert_eq!(z.len(), 52);
        }

        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, name, occupancy, Visibility::Listed, issued_at, 3600, seq);
        let signed = SignedAnnouncement::sign(&key, ann).unwrap();

        let item = PkarrItem::sign(&key, &signed).unwrap();
        prop_assert!(item.verify(&world_id).is_ok());

        let wire = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&wire).unwrap();
        prop_assert_eq!(decoded, item);

        let resolved = resolve(&world_id, &wire, issued_at + 10).unwrap();
        prop_assert_eq!(resolved, signed);

        // Flipping a byte in the signature invalidates verification.
        let mut bad_wire = wire;
        if let Some(first) = bad_wire.first_mut() {
            *first ^= 0xFF;
        }
        prop_assert!(resolve(&world_id, &bad_wire, issued_at + 10).is_err());
    }

    #[test]
    fn pkarr_publisher_heartbeat_and_due_progression(
        world_seed in any::<[u8; 32]>(),
        name in arb_name(),
        now_sec in 10_000u64..1_000_000,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let mut pubr = Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        prop_assert!(pubr.due(now_sec));
        prop_assert_eq!(pubr.next_heartbeat_at(), None);

        let ann = make_announcement(
            &key,
            name,
            Occupancy::HasRoom,
            Visibility::Unlisted,
            now_sec,
            DEFAULT_LIFETIME_SECONDS,
            1,
        );
        let item = pubr.publish(&ann, now_sec * 1_000_000).unwrap();
        prop_assert!(item.verify(&key.verifying_key().to_bytes()).is_ok());

        let next = pubr.next_heartbeat_at().unwrap();
        prop_assert!(next > now_sec);
        prop_assert!(!pubr.due(now_sec));
        prop_assert!(pubr.due(next));
    }

    #[test]
    fn registry_publish_roundtrip_and_signals_history_invariants(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        name in arb_name(),
        occupancy in arb_occupancy(),
        now in 10_000u64..500_000,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let mut reg = Registry::new(reg_key.clone(), "curated policy").unwrap();
        prop_assert_eq!(reg.registry_key(), reg_key.verifying_key().to_bytes());

        // Unlisted worlds must be refused by Registry::include.
        let unlisted = SignedAnnouncement::sign(
            &world_key,
            make_announcement(&world_key, name.clone(), occupancy, Visibility::Unlisted, now, 3600, 1),
        )
        .unwrap();
        prop_assert!(reg.include(unlisted, now).is_err());

        // Listed world is accepted and published cleanly.
        let listed_1 = SignedAnnouncement::sign(
            &world_key,
            make_announcement(&world_key, name.clone(), occupancy, Visibility::Listed, now, 3600, 1),
        )
        .unwrap();
        reg.include(listed_1, now).unwrap();
        let snap1 = reg.publish(now).unwrap();
        let bytes1 = snap1.to_bytes().unwrap();
        let decoded1 = SignedRegistryList::from_bytes(&bytes1).unwrap();
        prop_assert!(decoded1.verify_from(&reg.registry_key()).is_ok());
        prop_assert_eq!(decoded1, snap1.clone());

        // Delist produces a tombstone in snapshot 2.
        reg.delist(world_id, "maintenance", now + 10).unwrap();
        let snap2 = reg.publish(now + 10).unwrap();

        // Relist with higher seq in snapshot 3.
        let listed_2 = SignedAnnouncement::sign(
            &world_key,
            make_announcement(&world_key, name, occupancy, Visibility::Listed, now + 20, 3600, 2),
        )
        .unwrap();
        reg.include(listed_2, now + 20).unwrap();
        let snap3 = reg.publish(now + 20).unwrap();

        let lists = vec![snap1, snap2, snap3];
        let signals_view = SignalLists::verified(&lists).unwrap();
        let sig = signals_view.signals(&world_id, now + 25);

        prop_assert_eq!(sig.curators.len(), 1);
        prop_assert_eq!(sig.history.len(), 1);
        prop_assert!(sig.history[0].relisted());
        let hist_current = sig.history[0].current();
        let __pa = matches!(hist_current, Some(HistoryState::Listed { .. }));
        prop_assert!(__pa);
    }
}

#[test]
fn registry_rejects_oversized_policy() {
    let key = SigningKey::from_bytes(&[0x11; 32]);
    let huge = "a".repeat(MAX_POLICY_CHARS + 1);
    assert!(Registry::new(key, huge).is_err());
}
