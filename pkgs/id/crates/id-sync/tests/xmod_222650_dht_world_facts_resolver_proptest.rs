//! Cross-module property-based tests for `dht`, `world_facts_pkarr`, and `discovery_resolver`.
//!
//! Producer batch `20261223-222650` (Rank #1, seed `c285782852773acd`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::dht::DhtPolicy;
use id_sync::dht::directory::{ALPN, Hint, MAX_PEERS, RoomListing, validate};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::discovery_resolver::{Layer, Offer, arbitrate};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;
use std::collections::BTreeSet;

const VALID_KINDS: [&str; 6] = ["room", "server", "peer", "presence", "board", "replay"];

fn make_announcement(
    world_key: &SigningKey,
    node_key: &SigningKey,
    world_name: &str,
    seq: u64,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
        description: "xmod proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq,
        facts_hash: None,
    }
}

fn make_facts(
    operator: &SigningKey,
    world_name: &str,
    ruleset: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: ruleset.to_owned(),
            exercised_capabilities: vec!["sync.read".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `DhtPolicy::from_worlds` deduplicates and sorts world names, returns `Off` on empty,
    /// and `from_server(enabled)` toggles `is_on()` with an empty `opted_in()` iterator.
    #[test]
    fn dht_policy_from_worlds_dedup_sort_and_server_toggle(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..=16),
        server_enabled in any::<bool>(),
    ) {
        let server_policy = DhtPolicy::from_server(server_enabled);
        prop_assert_eq!(server_policy.is_on(), server_enabled);
        prop_assert_eq!(server_policy.opted_in().count(), 0);

        let world_policy = DhtPolicy::from_worlds(worlds.clone());
        let expected: BTreeSet<String> = worlds.into_iter().collect();
        if expected.is_empty() {
            prop_assert_eq!(world_policy.clone(), DhtPolicy::Off);
            prop_assert!(!world_policy.is_on());
            prop_assert_eq!(world_policy.opted_in().count(), 0);
        } else {
            prop_assert!(world_policy.is_on());
            let collected: Vec<String> = world_policy.opted_in().map(str::to_owned).collect();
            let expected_vec: Vec<String> = expected.into_iter().collect();
            prop_assert_eq!(collected, expected_vec);
        }
    }

    /// `dht::directory::validate` enforces allowlisted kinds and name bounds, and
    /// `RoomListing::retain_live` prunes strictly stale hints (`expires_at <= at`).
    #[test]
    fn directory_room_listing_retain_live_prunes_stale_hints(
        kind_idx in 0usize..6,
        name in "[a-z0-9_-]{1,32}",
        room_exp in 0u64..10_000,
        service_exps in prop::collection::vec(0u64..10_000, 0..=12),
        at in 0u64..10_000,
    ) {
        prop_assert_eq!(ALPN, b"/id/public-services/1");
        prop_assert_eq!(MAX_PEERS, 32);

        let kind = VALID_KINDS[kind_idx];
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());
        prop_assert!(validate(&format!("{kind}:")).is_err(), "condition must hold");

        let mut listing = RoomListing {
            room: Hint {
                endpoint: "ep-room".to_owned(),
                service: selector.clone(),
                expires_at: room_exp,
            },
            services: service_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: format!("ep-{i}"),
                    service: format!("peer:svc{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let room_live = listing.retain_live(at);
        prop_assert_eq!(room_live, room_exp > at);
        let expected_live = service_exps.iter().filter(|&&exp| exp > at).count();
        prop_assert_eq!(listing.services.len(), expected_live);
        prop_assert!(listing.services.iter().all(|h| h.expires_at > at));
    }

    /// End-to-end bridge: publishing via `Publisher::publish_with_facts`, resolving with
    /// `world_facts_pkarr::resolve_with_facts`, and feeding the resolved announcement into
    /// `discovery_resolver::arbitrate` selects `Layer::Pkarr` on equal/higher sequence.
    #[test]
    fn world_facts_pkarr_to_discovery_resolver_arbitration_bridge(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        world_name in "[a-z0-9-]{1,18}",
        ruleset in "[a-z0-9-]{1,16}",
        epoch in any::<u64>(),
        issued_at in 1_000_000u64..=4_000_000_000u64,
        delta in 0u64..DEFAULT_LIFETIME_SECONDS,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");

        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, &world_name, 1);
        let record = make_facts(&operator, &world_name, &ruleset, epoch, issued_at);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_at * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();
        let now = issued_at + delta;

        let (signed_pkarr, maybe_facts) = resolve_with_facts(&world_id, &payload, now).unwrap();
        let resolved_facts = maybe_facts.unwrap();
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed_pkarr.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        // Build a competing Registry offer with equal sequence; Pkarr must win tie-break.
        let mut reg_ann = signed_pkarr.announcement.clone();
        reg_ann.facts_hash = None;
        let signed_reg = SignedAnnouncement::sign(&world_key, reg_ann).unwrap();

        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(signed_reg)),
                (Layer::Pkarr, Offer::Announcement(signed_pkarr.clone())),
            ],
            now,
        )
        .unwrap();
        prop_assert_eq!(res.layer, Layer::Pkarr);
        prop_assert_eq!(res.announcement, signed_pkarr);
    }

    /// Tampering with any byte of a published pkarr relay payload fails closed in
    /// `resolve_facts` and `resolve_with_facts`, and all-absent `arbitrate` returns `Err`.
    #[test]
    fn world_facts_pkarr_tampered_payload_fails_closed_and_absent_arbitration_errors(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        flip_idx in 0usize..1024,
        issued_at in 1_000_000u64..=4_000_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let node_key = SigningKey::from_bytes(&node_seed);
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(&world_key, &node_key, "tamper-world", 1);
        let record = make_facts(&operator, "tamper-world", "default", 1, issued_at);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_at * 1_000_000)
            .unwrap();
        let mut tampered = item.to_relay_payload();
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0x01;

        prop_assert!(resolve_facts(&world_id, &tampered).is_err());
        prop_assert!(resolve_with_facts(&world_id, &tampered, issued_at).is_err());

        let empty_res = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Absent), (Layer::Pkarr, Offer::Absent)],
            issued_at,
        );
        prop_assert!(empty_res.is_err());
    }
}
