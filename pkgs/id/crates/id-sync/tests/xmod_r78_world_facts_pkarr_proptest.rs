#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    self, DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL,
};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn sample_announcement(
    world_key: &SigningKey,
    node_seed: [u8; 32],
    world_name: &str,
    visibility: Visibility,
) -> Announcement {
    let node_key = SigningKey::from_bytes(&node_seed);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: world_name.to_owned(),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn sample_facts(
    operator_seed: [u8; 32],
    world_name: &str,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

#[test]
fn test_facts_record_label_is_idf() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
}

proptest! {
    /// Publishing an announcement with a signed world-facts record round-trips
    /// losslessly through `resolve_with_facts`, `resolve_facts`, and
    /// `facts_records`, binding the exact `facts_hash`.
    #[test]
    fn prop_publish_with_facts_roundtrips_and_binds_digest(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,15}",
        epoch in 1_u64..10_000,
        issued_s in 1_700_000_000_u64..1_800_000_000_u64,
        offset_s in 0_u64..300,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let announcement = sample_announcement(&world_key, node_seed, &world_name, Visibility::Listed);
        let record = sample_facts(operator_seed, &world_name, epoch, issued_s);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&announcement, &record, issued_s * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        let (signed, resolved_facts) =
            resolve_with_facts(&world_pub, &payload, issued_s + offset_s).unwrap();
        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(resolved_facts.as_ref(), Some(&record));

        let standalone = resolve_facts(&world_pub, &payload).unwrap();
        prop_assert_eq!(standalone, Some(record.clone()));

        let raw_records = facts_records(&item.dns_packet, &world_pub).unwrap();
        prop_assert_eq!(raw_records.len(), 1);
        let record_bytes = record.to_bytes();
        prop_assert_eq!(&raw_records[0], &record_bytes);
    }

    /// Publishing an announcement without facts yields `Ok(None)` from
    /// `resolve_facts` and `(signed, None)` from `resolve_with_facts`.
    #[test]
    fn prop_publish_without_facts_resolves_to_none(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        world_name in "[a-z][a-z0-9-]{0,15}",
        issued_s in 1_700_000_000_u64..1_800_000_000_u64,
        offset_s in 0_u64..300,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let announcement = sample_announcement(&world_key, node_seed, &world_name, Visibility::Listed);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher.publish(&announcement, issued_s * 1_000_000).unwrap();
        let payload = item.to_relay_payload();

        let (signed, resolved_facts) =
            resolve_with_facts(&world_pub, &payload, issued_s + offset_s).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, None);
        prop_assert_eq!(resolved_facts, None);
        prop_assert_eq!(resolve_facts(&world_pub, &payload).unwrap(), None);
    }

    /// Flipping any single bit in the operator signature of the carried facts
    /// record is refused by both `resolve_facts` and `resolve_with_facts`, even
    /// when the outer pkarr packet is freshly signed by the genuine world key.
    #[test]
    fn prop_forged_facts_signature_is_refused(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        byte_idx in 0_usize..64,
        bit_idx in 0_u8..8,
        issued_s in 1_700_000_000_u64..1_800_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let announcement = sample_announcement(&world_key, node_seed, "harbor", Visibility::Listed);
        let record = sample_facts(operator_seed, "harbor", 1, issued_s);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&announcement, &record, issued_s * 1_000_000)
            .unwrap();
        let signed_ann_bytes =
            announcement_pkarr::resolve(&world_pub, &item.to_relay_payload(), issued_s + 30)
                .unwrap()
                .to_bytes()
                .unwrap();

        let mut forged = record;
        forged.signature[byte_idx] ^= 1_u8 << bit_idx;
        let packet = announcement_pkarr::txt_packet_multi(
            &world_pub,
            &[
                (RECORD_LABEL, signed_ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let tampered = PkarrItem::sign_packet(&world_key, item.timestamp_us, packet).unwrap();
        let tampered_payload = tampered.to_relay_payload();

        prop_assert!(resolve_facts(&world_pub, &tampered_payload).is_err());
        prop_assert!(resolve_with_facts(&world_pub, &tampered_payload, issued_s + 30).is_err());
    }

    /// Arbitrary unauthenticated relay payloads never panic and are always
    /// rejected by `resolve_facts` and `resolve_with_facts`.
    #[test]
    fn prop_arbitrary_relay_payloads_never_panic_and_fail(
        world_pub in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..256),
        now in any::<u64>(),
    ) {
        prop_assert!(resolve_facts(&world_pub, &payload).is_err());
        prop_assert!(resolve_with_facts(&world_pub, &payload, now).is_err());
    }
}
