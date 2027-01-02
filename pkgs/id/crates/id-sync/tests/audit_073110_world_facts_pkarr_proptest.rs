#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for [`id_sync::world_facts_pkarr`].
//!
//! Audited target: `pkgs/id/crates/id-sync/src/world_facts_pkarr.rs`.
//! Covers `publish_with_facts` / `resolve_with_facts` round-trips and
//! `FactsState::Verified` binding, absent-facts resolution, rejection of
//! duplicate `_idf` TXT records, bit-flip signature tampering and wrong
//! world-key rejection, arbitrary/corrupted relay payload rejection, and
//! label separation between `_idf` and `_ida`.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, RECORD_LABEL, resolve as resolve_announcement,
    txt_packet_multi,
};
use id_sync::discovery_join::{FactsState, facts_state};
use id_sync::world_facts_pkarr::{
    FACTS_RECORD_LABEL, facts_records, resolve_facts, resolve_with_facts,
};
use proptest::prelude::*;

fn make_announcement(world_key: &SigningKey, name: &str) -> Announcement {
    // Seed 251 is outside every generated world/operator/other seed range
    // below, so the endpoint key can never equal the world key (which
    // `Publisher::prepare` refuses: one pkarr packet per key).
    let node = SigningKey::from_bytes(&[251_u8; 32]);
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "audit test world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node.verifying_key().to_bytes(),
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

fn make_facts(
    operator: &SigningKey,
    world_name: &str,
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
            ruleset: "audit-rules".to_owned(),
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
        world_seed in 1_u8..=120_u8,
        operator_seed in 121_u8..=240_u8,
        epoch in 0_u64..10_000_u64,
        issued_secs in 1_700_000_000_u64..1_800_000_000_u64,
        resolve_offset in 0_u64..DEFAULT_LIFETIME_SECONDS,
        world_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&[operator_seed; 32]);
        let ann = make_announcement(&key, &world_name);
        let record = make_facts(&operator, &world_name, epoch, issued_secs);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err:#}");
                return Ok(());
            }
        };
        let timestamp_us = issued_secs.saturating_mul(1_000_000);
        let item = match publisher.publish_with_facts(&ann, &record, timestamp_us) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "publish_with_facts failed: {err:#}");
                return Ok(());
            }
        };

        let raw_records = match facts_records(&item.dns_packet, &world_pk) {
            Ok(recs) => recs,
            Err(err) => {
                prop_assert!(false, "facts_records failed: {err:#}");
                return Ok(());
            }
        };
        prop_assert_eq!(raw_records.len(), 1);
        prop_assert_eq!(&raw_records[0], &record.to_bytes());

        let payload = item.to_relay_payload();
        let now = issued_secs.saturating_add(resolve_offset);
        let (signed, resolved_facts) = match resolve_with_facts(&world_pk, &payload, now) {
            Ok(pair) => pair,
            Err(err) => {
                prop_assert!(false, "resolve_with_facts failed: {err:#}");
                return Ok(());
            }
        };

        prop_assert_eq!(
            signed.announcement.facts_hash,
            Some(record.facts.digest_bytes())
        );
        prop_assert_eq!(resolved_facts.as_ref(), Some(&record));
        prop_assert!(matches!(
            facts_state(&signed.announcement, resolved_facts.as_ref()),
            FactsState::Verified(_)
        ));
    }

    #[test]
    fn publish_without_facts_resolves_absent_with_empty_facts_records(
        world_seed in 1_u8..=240_u8,
        issued_secs in 1_700_000_000_u64..1_800_000_000_u64,
        resolve_offset in 0_u64..DEFAULT_LIFETIME_SECONDS,
        world_name in "[a-z][a-z0-9-]{1,12}",
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let ann = make_announcement(&key, &world_name);

        let mut publisher = match Publisher::new(key, DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err:#}");
                return Ok(());
            }
        };
        let item = match publisher.publish(&ann, issued_secs.saturating_mul(1_000_000)) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "publish failed: {err:#}");
                return Ok(());
            }
        };

        let raw_records = match facts_records(&item.dns_packet, &world_pk) {
            Ok(recs) => recs,
            Err(err) => {
                prop_assert!(false, "facts_records failed: {err:#}");
                return Ok(());
            }
        };
        prop_assert!(raw_records.is_empty());

        let payload = item.to_relay_payload();
        match resolve_facts(&world_pk, &payload) {
            Ok(None) => {}
            Ok(Some(found)) => prop_assert!(false, "expected None facts, got {found:?}"),
            Err(err) => prop_assert!(false, "resolve_facts failed: {err:#}"),
        }

        let now = issued_secs.saturating_add(resolve_offset);
        match resolve_with_facts(&world_pk, &payload, now) {
            Ok((signed, None)) => {
                prop_assert!(matches!(
                    facts_state(&signed.announcement, None),
                    FactsState::Absent
                ));
            }
            Ok((_, Some(found))) => prop_assert!(false, "expected None facts, got {found:?}"),
            Err(err) => prop_assert!(false, "resolve_with_facts failed: {err:#}"),
        }
    }

    #[test]
    fn duplicate_facts_records_in_signed_packet_are_refused(
        world_seed in 1_u8..=120_u8,
        operator_seed in 121_u8..=240_u8,
        issued_secs in 1_700_000_000_u64..1_800_000_000_u64,
    ) {
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let operator = SigningKey::from_bytes(&[operator_seed; 32]);
        let ann = make_announcement(&key, "harbor");
        let record = make_facts(&operator, "harbor", 1, issued_secs);

        let mut publisher = match Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err:#}");
                return Ok(());
            }
        };
        let item = match publisher.publish_with_facts(
            &ann,
            &record,
            issued_secs.saturating_mul(1_000_000),
        ) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "publish_with_facts failed: {err:#}");
                return Ok(());
            }
        };
        let signed = match resolve_announcement(&world_pk, &item.to_relay_payload(), issued_secs) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "resolve_announcement failed: {err:#}");
                return Ok(());
            }
        };
        let ann_bytes = match signed.to_bytes() {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "signed.to_bytes failed: {err:#}");
                return Ok(());
            }
        };
        let facts_bytes = record.to_bytes();
        // A second full facts record cannot fit: announcement + two
        // ~282-byte records exceeds the 1000-byte DNS packet budget, so
        // `txt_packet_multi` itself refuses before the resolver is ever
        // reached. The resolver's duplicate check is a count check that
        // runs before any record body is decoded, so a one-byte second
        // `_idf` record exercises exactly that refusal.
        let packet = match txt_packet_multi(
            &world_pk,
            &[
                (RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, facts_bytes.as_slice()),
                (FACTS_RECORD_LABEL, &facts_bytes[..1]),
            ],
        ) {
            Ok(pkt) => pkt,
            Err(err) => {
                prop_assert!(false, "txt_packet_multi failed: {err:#}");
                return Ok(());
            }
        };
        let dup_item = match PkarrItem::sign_packet(&key, item.timestamp_us, packet) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "sign_packet failed: {err:#}");
                return Ok(());
            }
        };

        let raw_records = match facts_records(&dup_item.dns_packet, &world_pk) {
            Ok(recs) => recs,
            Err(err) => {
                prop_assert!(false, "facts_records failed: {err:#}");
                return Ok(());
            }
        };
        prop_assert_eq!(raw_records.len(), 2);

        let dup_payload = dup_item.to_relay_payload();
        match resolve_facts(&world_pk, &dup_payload) {
            Ok(res) => prop_assert!(false, "duplicate facts records must fail, got {res:?}"),
            Err(err) => {
                let rendered = format!("{err:#}");
                prop_assert!(rendered.contains("facts records"));
            }
        }
        prop_assert!(resolve_with_facts(&world_pk, &dup_payload, issued_secs).is_err());
    }

    #[test]
    fn forged_facts_signature_and_wrong_world_key_are_rejected(
        world_seed in 1_u8..=100_u8,
        other_seed in 101_u8..=200_u8,
        operator_seed in 201_u8..=250_u8,
        flip_idx in 0_usize..64_usize,
        flip_mask in 1_u8..=255_u8,
    ) {
        let issued_secs = 1_763_500_000_u64;
        let key = SigningKey::from_bytes(&[world_seed; 32]);
        let world_pk = key.verifying_key().to_bytes();
        let other_pk = SigningKey::from_bytes(&[other_seed; 32])
            .verifying_key()
            .to_bytes();
        let operator = SigningKey::from_bytes(&[operator_seed; 32]);
        let ann = make_announcement(&key, "harbor");
        let record = make_facts(&operator, "harbor", 1, issued_secs);

        let mut publisher = match Publisher::new(key.clone(), DEFAULT_LIFETIME_SECONDS) {
            Ok(p) => p,
            Err(err) => {
                prop_assert!(false, "Publisher::new failed: {err:#}");
                return Ok(());
            }
        };
        let item = match publisher.publish_with_facts(
            &ann,
            &record,
            issued_secs.saturating_mul(1_000_000),
        ) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "publish_with_facts failed: {err:#}");
                return Ok(());
            }
        };

        // Valid payload verified under a different world key must fail.
        let valid_payload = item.to_relay_payload();
        prop_assert!(resolve_facts(&other_pk, &valid_payload).is_err());
        prop_assert!(resolve_with_facts(&other_pk, &valid_payload, issued_secs).is_err());

        // Flip a byte in the facts signature and re-sign the packet under the world key.
        let mut forged = record;
        if let Some(byte) = forged.signature.get_mut(flip_idx) {
            *byte ^= flip_mask;
        }
        let signed = match resolve_announcement(&world_pk, &valid_payload, issued_secs) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "resolve_announcement failed: {err:#}");
                return Ok(());
            }
        };
        let ann_bytes = match signed.to_bytes() {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "signed.to_bytes failed: {err:#}");
                return Ok(());
            }
        };
        let packet = match txt_packet_multi(
            &world_pk,
            &[
                (RECORD_LABEL, ann_bytes.as_slice()),
                (FACTS_RECORD_LABEL, forged.to_bytes().as_slice()),
            ],
        ) {
            Ok(pkt) => pkt,
            Err(err) => {
                prop_assert!(false, "txt_packet_multi failed: {err:#}");
                return Ok(());
            }
        };
        let tampered = match PkarrItem::sign_packet(&key, item.timestamp_us, packet) {
            Ok(it) => it,
            Err(err) => {
                prop_assert!(false, "sign_packet failed: {err:#}");
                return Ok(());
            }
        };
        let tampered_payload = tampered.to_relay_payload();
        prop_assert!(resolve_facts(&world_pk, &tampered_payload).is_err());
        prop_assert!(resolve_with_facts(&world_pk, &tampered_payload, issued_secs).is_err());
    }

    #[test]
    fn arbitrary_unauthenticated_bytes_are_rejected_by_resolve_facts(
        world_key in any::<[u8; 32]>(),
        raw in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        prop_assert!(resolve_facts(&world_key, &raw).is_err());
    }
}

#[test]
fn facts_record_label_is_distinct_from_announcement_label() {
    assert_eq!(FACTS_RECORD_LABEL, "_idf");
    assert_ne!(FACTS_RECORD_LABEL, RECORD_LABEL);
}
