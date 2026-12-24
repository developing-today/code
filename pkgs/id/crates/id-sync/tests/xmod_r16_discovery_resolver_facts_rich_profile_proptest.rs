#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `discovery_resolver`, `world_facts_pkarr`,
//! and `rich_profile`.
//!
//! Run 16 (`2026-12-22T22:25:25Z`), Refs #6287, #18843, #18908.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{DEFAULT_LIFETIME_SECONDS, Publisher};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate, registry_offer};
use id_sync::profile_negotiation::SyncState;
use id_sync::registry::Registry;
use id_sync::rich_profile::{
    InterpolationCadence, MAX_EXTRAPOLATION_MS, MAX_JITTER_BUFFER_FRAMES, MAX_PREFETCH_CABINETS,
    MAX_PREFETCH_ROOMS, PrefetchHint, RICH_MAX_HZ, RICH_MIN_HZ, RichReplicaEnvelope,
};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, resolve_facts, resolve_with_facts};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_announcement(
    world_seed: u8,
    seq: u64,
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    let body = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: format!("world-{world_seed}"),
        description: "property test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [world_seed.wrapping_add(1); 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, body).unwrap()
}

fn make_facts(op_seed: u8, epoch: u64) -> SignedWorldFacts {
    let op = SigningKey::from_bytes(&[op_seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: format!("world-{op_seed}"),
            operator: ProviderIdentity::from_verifying_key(&op.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        &op,
    )
}

proptest! {
    #[test]
    fn discovery_resolver_arbitrate_picks_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in 1u8..60u8,
        reg_seed in 61u8..120u8,
        seq_invite in 1u64..100u64,
        seq_pkarr in 1u64..100u64,
        seq_reg in 1u64..100u64,
    ) {
        let ann_inv = make_announcement(world_seed, seq_invite, Visibility::Listed, None);
        let ann_pkarr = make_announcement(world_seed, seq_pkarr, Visibility::Listed, None);
        let ann_reg = make_announcement(world_seed, seq_reg, Visibility::Listed, None);
        let world_id = ann_inv.announcement.world_id;
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]).verifying_key().to_bytes();

        let offers = vec![
            (Layer::Invite, Offer::Announcement(ann_inv)),
            (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
            (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
        ];
        let res = arbitrate(&world_id, offers, NOW).unwrap();
        let max_seq = seq_invite.max(seq_pkarr).max(seq_reg);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);
        prop_assert_eq!(res.considered.len(), 3);

        // Tie-break order: Invite > Pkarr > Registry.
        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert!(res.considered.iter().any(|(l, o)| *l == expected_layer && matches!(o, Outcome::Chosen)));

        // Delisted world in registry produces Offer::Delisted.
        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "policy").unwrap();
        reg.delist(world_id, "archived", NOW).unwrap();
        let list = reg.publish(NOW).unwrap();
        prop_assert!(matches!(registry_offer(&list, &world_id), Offer::Delisted(_)));
    }

    #[test]
    fn world_facts_pkarr_roundtrips_with_and_without_facts(
        world_seed in 1u8..60u8,
        op_seed in 61u8..120u8,
        epoch in 1u64..50u64,
        flip_byte in 1u8..255u8,
    ) {
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pub = world_key.verifying_key().to_bytes();
        let facts = make_facts(op_seed, epoch);
        let base_fields = Announcement {
            world_id: world_pub,
            name: format!("harbor-{world_seed}"),
            description: "pkarr test".to_owned(),
            subject: Subject::Endpoint {
                node_id: [world_seed.wrapping_add(2); 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["pkarr".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 0,
            expires_at: 1,
            seq: 0,
            facts_hash: None,
        };

        let mut pub_no_facts = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item_plain = pub_no_facts.publish(&base_fields, NOW * 1_000_000).unwrap();
        let payload_plain = item_plain.to_relay_payload();
        prop_assert_eq!(resolve_facts(&world_pub, &payload_plain).unwrap(), None);

        let mut pub_with_facts = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item_facts = pub_with_facts
            .publish_with_facts(&base_fields, &facts, (NOW + 1) * 1_000_000)
            .unwrap();
        let payload_facts = item_facts.to_relay_payload();
        let (signed_ann, resolved_facts) = resolve_with_facts(&world_pub, &payload_facts, NOW + 2).unwrap();
        prop_assert_eq!(resolved_facts.as_ref(), Some(&facts));
        prop_assert_eq!(
            facts_state(&signed_ann.announcement, resolved_facts.as_ref()),
            FactsState::Verified(facts)
        );

        // Tampering with the signed relay payload fails verification.
        let mut tampered = payload_facts;
        if let Some(last) = tampered.last_mut() {
            *last ^= flip_byte;
        }
        prop_assert!(resolve_facts(&world_pub, &tampered).is_err());
    }

    #[test]
    fn rich_profile_cadence_replica_and_prefetch_invariants(
        target_hz in 1u16..120u16,
        tick_rate_hz in 0u16..120u16,
        max_extrapolation_ms in 0u16..1_000u16,
        jitter_buffer_frames in 0u8..32u8,
        base_seq in 0u64..1_000u64,
        seq_delta in 0u64..500u64,
        payload in prop::collection::vec(any::<u8>(), 1..128),
        room_count in 0usize..20usize,
    ) {
        let cadence = InterpolationCadence {
            target_hz,
            tick_rate_hz,
            max_extrapolation_ms,
            jitter_buffer_frames,
        };
        let expected_ok = (RICH_MIN_HZ..=RICH_MAX_HZ).contains(&target_hz)
            && tick_rate_hz > 0
            && max_extrapolation_ms <= MAX_EXTRAPOLATION_MS
            && (1..=MAX_JITTER_BUFFER_FRAMES).contains(&jitter_buffer_frames);
        prop_assert_eq!(cadence.validate().is_ok(), expected_ok);

        let valid_cadence = InterpolationCadence {
            target_hz: 60,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        };
        let mut env = RichReplicaEnvelope::new(
            "room-alpha".to_owned(),
            1,
            base_seq,
            base_seq + seq_delta,
            false,
            SyncState::Live,
            valid_cadence,
            4,
            payload,
        )
        .unwrap();
        prop_assert_eq!(env.sync_state_enum(), Some(SyncState::Live));
        prop_assert!(env.validate().is_ok());

        // Flipping a payload byte breaks BLAKE3 digest validation.
        env.payload[0] ^= 0x01;
        prop_assert!(env.validate().is_err());

        // PrefetchHint validates room count bounds and rejects duplicates.
        let rooms: Vec<String> = (0..room_count).map(|i| format!("room-{i}")).collect();
        let hint = PrefetchHint {
            room_ids: rooms,
            cabinet_ids: vec!["cab-0".to_owned()],
            priority: 1,
        };
        prop_assert_eq!(hint.validate().is_ok(), room_count <= MAX_PREFETCH_ROOMS);
        let _ = MAX_PREFETCH_CABINETS;

        let dup_hint = PrefetchHint {
            room_ids: vec!["room-a".to_owned(), "room-a".to_owned()],
            cabinet_ids: vec![],
            priority: 0,
        };
        prop_assert!(dup_hint.validate().is_err());
    }
}
