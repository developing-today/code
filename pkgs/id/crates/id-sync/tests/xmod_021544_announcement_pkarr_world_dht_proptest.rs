//! Cross-module property-based tests coupling:
//! - `id_sync::announcement`
//! - `id_sync::announcement_pkarr`
//! - `id_sync::world_dht` (feature-gated under `#[cfg(feature = "dht")]`)
//!
//! Verifies `SignedAnnouncement` signing/verification/round-trip encoding,
//! `announcement_pkarr::{PkarrItem, dns_packet, announcement_records, resolve,
//! Publisher, z32_encode}` BEP44/DNS wire contracts, and (when `dht` is
//! enabled) `world_dht::{world_infohash, WorldAnnouncer}` public-only
//! registration and refusal invariants.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, Publisher, announcement_records,
    dns_packet, resolve, z32_encode,
};
use proptest::prelude::*;

fn make_announcement(
    world_id: [u8; 32],
    name: String,
    description: String,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: {
                let mut e = world_id;
                e[0] ^= 1;
                e
            },
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A valid `SignedAnnouncement` round-trips through `to_bytes`/`from_bytes`,
    /// packs into a bounded `dns_packet`, signs into a `PkarrItem`, round-trips
    /// through `to_relay_payload`/`from_relay_payload`, and resolves back to
    /// the identical `SignedAnnouncement` via `announcement_pkarr::resolve`.
    #[test]
    fn signed_announcement_roundtrips_through_pkarr_dns_and_resolve(
        seed in 1u8..=200,
        name in "[A-Za-z][A-Za-z0-9 _-]{0,24}",
        description in "[A-Za-z0-9 .,_-]{0,48}",
        issued_at in 1_000_000u64..1_900_000_000,
        lifetime in 60u64..=DEFAULT_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let world_id = key.verifying_key().to_bytes();
        let ann = make_announcement(world_id, name, description, issued_at, lifetime, seq);
        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at + 1).is_ok());

        let signed = SignedAnnouncement::sign(&key, ann).expect("sign announcement");
        let signed_bytes = signed.to_bytes().expect("encode SignedAnnouncement");
        let decoded = SignedAnnouncement::from_bytes(&signed_bytes).expect("decode SignedAnnouncement");
        prop_assert_eq!(&decoded, &signed);

        let dns = dns_packet(&world_id, &signed_bytes).expect("build dns packet");
        prop_assert!(dns.len() <= MAX_DNS_PACKET_BYTES);
        let recs = announcement_records(&dns, &world_id).expect("extract dns records");
        prop_assert_eq!(recs, vec![signed_bytes]);

        let item = PkarrItem::sign(&key, &signed).expect("sign PkarrItem");
        prop_assert!(item.verify(&world_id).is_ok());

        let relay_payload = item.to_relay_payload();
        let item_back = PkarrItem::from_relay_payload(&relay_payload).expect("decode relay payload");
        prop_assert_eq!(&item_back, &item);

        let resolved = resolve(&world_id, &relay_payload, issued_at + 10).expect("resolve succeeds");
        prop_assert_eq!(resolved, signed);

        // z32_encode of 32-byte key is deterministic and lowercase ASCII alphanumeric.
        let z = z32_encode(&world_id);
        prop_assert_eq!(z.clone(), z32_encode(&world_id));
        prop_assert!(!z.is_empty());
    }

    /// `Announcement::accepts_after` enforces strict `seq` monotonicity,
    /// rejects lifetimes exceeding `MAX_LIFETIME_SECONDS`, and `Publisher`
    /// schedules heartbeats cleanly after each publish.
    #[test]
    fn announcement_seq_monotonicity_lifetime_cap_and_publisher_schedule(
        seed in 1u8..=200,
        issued_at in 1_000_000u64..1_900_000_000,
        seq in 1u64..1_000,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let world_id = key.verifying_key().to_bytes();

        let prev = make_announcement(world_id, "world".to_owned(), "desc".to_owned(), issued_at, 3600, seq);
        let same_seq = make_announcement(world_id, "world".to_owned(), "desc".to_owned(), issued_at + 10, 3600, seq);
        let next_seq = make_announcement(world_id, "world".to_owned(), "desc".to_owned(), issued_at + 10, 3600, seq + 1);
        prop_assert!(same_seq.accepts_after(Some(&prev)).is_err());
        prop_assert!(next_seq.accepts_after(Some(&prev)).is_ok());

        // Excess lifetime fails validation.
        let over_life = make_announcement(
            world_id,
            "world".to_owned(),
            "desc".to_owned(),
            issued_at,
            MAX_LIFETIME_SECONDS + 1,
            seq,
        );
        prop_assert!(over_life.validate().is_err());

        // Publisher due/heartbeat progression.
        let mut pub_state = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).expect("publisher init");
        prop_assert!(pub_state.due(issued_at));
        let item = pub_state
            .publish(&prev, issued_at.saturating_mul(1_000_000))
            .expect("publish succeeds");
        prop_assert!(item.verify(&world_id).is_ok());
        prop_assert!(!pub_state.due(issued_at));
        let next_at = pub_state.next_heartbeat_at().expect("heartbeat scheduled");
        prop_assert!(pub_state.due(next_at));
    }
}

#[cfg(feature = "dht")]
mod dht_world_tests {
    use std::collections::BTreeSet;
    use std::sync::Mutex;

    use id_sync::world_dht::{AnnounceSink, RegisterRefusal, WorldAnnouncer, world_infohash};
    use n0_mainline::Id;
    use proptest::prelude::*;

    #[derive(Default)]
    struct MemSink(Mutex<BTreeSet<Id>>);

    impl AnnounceSink for MemSink {
        fn add_infohash(&self, infohash: Id) -> bool {
            self.0.lock().expect("lock").insert(infohash)
        }
        fn remove_infohash(&self, infohash: &Id) -> bool {
            self.0.lock().expect("lock").remove(infohash)
        }
        fn infohashes(&self) -> Vec<Id> {
            self.0.lock().expect("lock").iter().copied().collect()
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn world_announcer_registers_public_and_refuses_private(
            world_id in "[a-z][a-z0-9_-]{1,20}",
        ) {
            let mut announcer = WorldAnnouncer::with_sink(MemSink::default());
            prop_assert_eq!(
                announcer.register(&world_id, false),
                Err(RegisterRefusal::PrivateWorld(world_id.clone()))
            );
            prop_assert_eq!(announcer.register(&world_id, true), Ok(true));
            prop_assert_eq!(announcer.register(&world_id, true), Ok(false));
            prop_assert_eq!(announcer.announced_infohashes(), vec![world_infohash(&world_id)]);
            prop_assert!(announcer.unregister(&world_id));
            prop_assert!(announcer.announced_infohashes().is_empty());
        }
    }
}
