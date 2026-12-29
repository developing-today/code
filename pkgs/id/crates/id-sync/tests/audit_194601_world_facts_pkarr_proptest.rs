#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::world_facts_pkarr` (Run 111).
//!
//! Covers `Publisher::publish_with_facts` / `resolve_with_facts` / `resolve_facts` /
//! `facts_records` round-trips, verified `discovery_join::facts_state` binding,
//! absent-facts publication, mismatched `facts_hash` non-mutating rejection, wrong
//! world-key refusal, forged operator-signature refusal, duplicate `_idf` record
//! rejection, and panic-free rejection of arbitrary fuzz relay payloads.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    self, DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL, txt_packet_multi,
};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,15}"
}

fn make_announcement(world_pub: [u8; 32], node_pub: [u8; 32], name: String) -> Announcement {
    Announcement {
        world_id: world_pub,
        name,
        description: "audit proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_pub,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn make_signed_facts(
    operator: &SigningKey,
    world: String,
    ruleset: String,
    epoch: u64,
    issued_at: u64,
) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset,
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn publish_with_facts_roundtrips_and_verifies_join_state(
        world_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        op_seed in arb_bytes32(),
        world_name in arb_slug(),
        ruleset in arb_slug(),
        epoch in 1u64..10_000,
        issued_sec in 1_700_000_000u64..=1_900_000_000u64,
        query_delta in 0u64..(DEFAULT_LIFETIME_SECONDS - 1),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let node_pub = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(world_pub, node_pub, world_name.clone());
        let record = make_signed_facts(&operator, world_name, ruleset, epoch, issued_sec);

        let mut publisher = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_sec * 1_000_000)
            .unwrap();

        let extracted = facts_records(&item.dns_packet, &world_pub).unwrap();
        prop_assert_eq!(extracted.len(), 1);
        prop_assert_eq!(&extracted[0], &record.to_bytes());

        let payload = item.to_relay_payload();
        let now = issued_sec + query_delta;
        let (signed, facts) = resolve_with_facts(&world_pub, &payload, now).unwrap();
        prop_assert_eq!(signed.announcement.facts_hash, Some(record.facts.digest_bytes()));
        let resolved_facts = facts.unwrap();
        prop_assert_eq!(&resolved_facts, &record);
        prop_assert!(matches!(
            facts_state(&signed.announcement, Some(&resolved_facts)),
            FactsState::Verified(_)
        ));

        // Plain announcement resolver reads the exact same signed announcement.
        let plain = announcement_pkarr::resolve(&world_pub, &payload, now).unwrap();
        prop_assert_eq!(plain, signed);
    }

    #[test]
    fn publish_without_facts_is_absent_and_mismatched_hash_refuses_without_advancing_seq(
        world_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        op_seed in arb_bytes32(),
        world_name in arb_slug(),
        issued_sec in 1_700_000_000u64..=1_900_000_000u64,
        bad_hash in arb_bytes32(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let node_pub = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(world_pub, node_pub, world_name.clone());
        let record = make_signed_facts(&operator, world_name, "rules".to_owned(), 1, issued_sec);

        // Publish without facts -> None + Absent.
        let mut pub_absent = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item_absent = pub_absent.publish(&ann, issued_sec * 1_000_000).unwrap();
        prop_assert!(facts_records(&item_absent.dns_packet, &world_pub).unwrap().is_empty());
        let (signed, facts) =
            resolve_with_facts(&world_pub, &item_absent.to_relay_payload(), issued_sec + 1)
                .unwrap();
        prop_assert_eq!(facts, None);
        prop_assert!(matches!(
            facts_state(&signed.announcement, None),
            FactsState::Absent
        ));

        // Mismatched facts_hash fails and does not consume the publisher sequence.
        let mut mismatch_hash = bad_hash;
        if mismatch_hash == record.facts.digest_bytes() {
            mismatch_hash[0] ^= 1;
        }
        let mut bound_wrong = ann.clone();
        bound_wrong.facts_hash = Some(mismatch_hash);
        let mut pub_checked = Publisher::new(world_key, DEFAULT_LIFETIME_SECONDS).unwrap();
        prop_assert!(
            pub_checked
                .publish_with_facts(&bound_wrong, &record, issued_sec * 1_000_000)
                .is_err()
        );
        let ok_item = pub_checked
            .publish_with_facts(&ann, &record, issued_sec * 1_000_000)
            .unwrap();
        prop_assert_eq!(ok_item.timestamp_us, issued_sec * 1_000_000);
    }

    #[test]
    fn resolve_facts_refuses_wrong_world_key_forged_operator_sig_and_duplicate_idf(
        world_seed in arb_bytes32(),
        mut other_world_seed in arb_bytes32(),
        node_seed in arb_bytes32(),
        op_seed in arb_bytes32(),
        issued_sec in 1_700_000_000u64..=1_900_000_000u64,
        sig_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        if other_world_seed == world_seed {
            other_world_seed[0] ^= 1;
        }
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_pub = world_key.verifying_key().to_bytes();
        let other_pub = SigningKey::from_bytes(&other_world_seed)
            .verifying_key()
            .to_bytes();
        let node_pub = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&op_seed);

        let ann = make_announcement(world_pub, node_pub, "harbor".to_owned());
        let record = make_signed_facts(&operator, "harbor".to_owned(), "rules".to_owned(), 1, issued_sec);

        let mut publisher = Publisher::new(world_key.clone(), DEFAULT_LIFETIME_SECONDS).unwrap();
        let item = publisher
            .publish_with_facts(&ann, &record, issued_sec * 1_000_000)
            .unwrap();
        let payload = item.to_relay_payload();

        // Wrong world key fails pkarr signature verification.
        if other_pub != world_pub {
            prop_assert!(resolve_facts(&other_pub, &payload).is_err());
        }

        // Valid pkarr signature carrying a forged operator signature in _idf fails closed.
        let mut forged = record.clone();
        forged.signature[sig_idx] ^= flip_mask;
        let ann_bytes = announcement_pkarr::resolve(&world_pub, &payload, issued_sec + 1)
            .unwrap()
            .to_bytes()
            .unwrap();
        let forged_pkt = txt_packet_multi(
            &world_pub,
            &[
                (RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        )
        .unwrap();
        let forged_item = PkarrItem::sign_packet(&world_key, item.timestamp_us, forged_pkt).unwrap();
        prop_assert!(resolve_facts(&world_pub, &forged_item.to_relay_payload()).is_err());

        // Packet with two _idf records fails closed (at most one allowed).
        let facts_bytes = record.to_bytes();
        let dup_pkt = txt_packet_multi(
            &world_pub,
            &[
                (FACTS_RECORD_LABEL, facts_bytes.as_slice()),
                (FACTS_RECORD_LABEL, facts_bytes.as_slice()),
            ],
        );
        if let Ok(pkt) = dup_pkt
            && let Ok(dup_item) = PkarrItem::sign_packet(&world_key, item.timestamp_us, pkt)
        {
            prop_assert!(resolve_facts(&world_pub, &dup_item.to_relay_payload()).is_err());
        }
    }

    #[test]
    fn resolve_facts_never_panics_on_arbitrary_payload_bytes(
        world_key in arb_bytes32(),
        garbage in prop::collection::vec(any::<u8>(), 0..256),
        now in any::<u64>(),
    ) {
        prop_assert!(resolve_facts(&world_key, &garbage).is_err());
        prop_assert!(resolve_with_facts(&world_key, &garbage, now).is_err());
    }
}
