#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `announcement_pkarr`,
//! `federation::slices::b04_signature_suites`, and `pio` (Run 20261224-101139).
//!
//! Refs #4406, #20785.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite, signing_preimage,
};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn build_b04_envelope(
    sk: &SigningKey,
    suite: u64,
    key_id: &str,
    scope: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    override_sig: Option<Vec<u8>>,
) -> Vec<u8> {
    let mut entries = vec![
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
    ];
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).unwrap();
    let sig = override_sig.unwrap_or_else(|| {
        let preimage = signing_preimage(&body_bytes);
        sk.sign(&preimage).to_bytes().to_vec()
    });
    entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(entries)).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `announcement_pkarr`: `z32_encode` emits canonical 52-char keys,
    /// `PkarrItem` relay payload round-trips and resolves cleanly, and
    /// `Publisher` tracks heartbeat deadlines deterministically.
    #[test]
    fn prop_pkarr_z32_item_roundtrip_and_publisher_heartbeat(
        world_seed in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,24}",
        occupancy in arb_occupancy(),
        issued_at in 1_000_u64..100_000_u64,
        seq in 0_u64..1_000_u64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let encoded_key = z32_encode(&world_id);
        prop_assert_eq!(encoded_key.len(), 52);

        let ann = Announcement {
            world_id,
            name,
            description: "pkarr proptest".to_owned(),
            subject: Subject::Endpoint {
                node_id: {
                    let mut endpoint_seed = world_seed;
                    endpoint_seed[0] ^= 0xFF;
                    SigningKey::from_bytes(&endpoint_seed)
                        .verifying_key()
                        .to_bytes()
                },
                relay: None,
            },
            occupancy,
            tags: vec!["sync".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(DEFAULT_LIFETIME_SECONDS),
            seq,
            facts_hash: None,
        };
        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        let item = PkarrItem::sign(&key, &signed).unwrap();
        prop_assert!(item.verify(&world_id).is_ok());

        let payload = item.to_relay_payload();
        let decoded = PkarrItem::from_relay_payload(&payload).unwrap();
        prop_assert_eq!(decoded.timestamp_us, item.timestamp_us);
        prop_assert_eq!(decoded.dns_packet, item.dns_packet);

        let resolved = resolve(&world_id, &payload, issued_at + 10).unwrap();
        prop_assert_eq!(resolved.announcement.name, ann.name.clone());
        prop_assert_eq!(resolved.announcement.seq, ann.seq);

        let mut publisher = Publisher::new(key, DEFAULT_LIFETIME_SECONDS).unwrap();
        prop_assert!(publisher.due(issued_at));
        let _published = publisher.publish(&ann, issued_at.saturating_mul(1_000_000)).unwrap();
        let next = publisher.next_heartbeat_at().unwrap();
        prop_assert!(!publisher.due(issued_at));
        prop_assert!(publisher.due(next));
    }

    /// B04: `SuiteRegistry::v1().verify` accepts valid canonical CBOR Ed25519
    /// envelopes and fails closed on unknown suites, disallowed suites, wrong
    /// signature lengths, and tampered signatures.
    #[test]
    fn prop_b04_signature_suite_verify_and_fail_closed_errors(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        payload_digest in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{3,16}",
        scope in "[a-z0-9/_-]{3,16}",
        payload_len in 0_u64..10_000_u64,
        issued_at in 1_u64..1_000_000_u64,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());

        let reg = SuiteRegistry::v1();
        let bytes = build_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            &scope,
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            None,
        );
        let verified = reg.verify(&bytes, &pk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.scope, scope);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);

        // Empty allowlist -> DisallowedSuite.
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty_reg.verify(&bytes, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite -> UnknownSuite.
        let unknown_bytes = build_b04_envelope(
            &sk,
            99,
            "k1",
            "s1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            None,
        );
        prop_assert_eq!(
            reg.verify(&unknown_bytes, &pk),
            Err(SuiteError::UnknownSuite(99))
        );

        // Short signature -> BadSignatureLength.
        let short_sig = build_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            "s1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            Some(vec![0_u8; 32]),
        );
        prop_assert_eq!(
            reg.verify(&short_sig, &pk),
            Err(SuiteError::BadSignatureLength(32))
        );

        // Invalid signature -> InvalidSignature.
        let bad_sig = build_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "k1",
            "s1",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            Some(vec![0_u8; 64]),
        );
        prop_assert_eq!(
            reg.verify(&bad_sig, &pk),
            Err(SuiteError::InvalidSignature)
        );
    }

    /// `pio`: `bind_hash` is length-prefixed and capability-bound, `overlap`
    /// isolates epochs strictly, and `reconcile` computes exact symmetric
    /// set differences.
    #[test]
    fn prop_pio_bind_hash_epoch_isolation_and_reconcile_exact_diff(
        cap_a in prop::collection::vec(any::<u8>(), 1..32),
        cap_b in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 0_u64..10_000_u64,
        set_a in prop::collection::btree_set(any::<[u8; 32]>(), 0..10),
        set_b in prop::collection::btree_set(any::<[u8; 32]>(), 0..10),
    ) {
        let cap_hash_a = read_cap_hash(&cap_a);
        let cap_hash_b = read_cap_hash(&cap_b);

        // Concatenation-boundary collision resistance ("ab"+"c" != "a"+"bc").
        let i1 = Interest {
            namespace: "ab".to_owned(),
            topic: "c".to_owned(),
        };
        let i2 = Interest {
            namespace: "a".to_owned(),
            topic: "bc".to_owned(),
        };
        prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i2, &cap_hash_a));
        if cap_hash_a != cap_hash_b {
            prop_assert_ne!(bind_hash(&i1, &cap_hash_a), bind_hash(&i1, &cap_hash_b));
        }

        let ann_same = PioAnnouncement::new(&i1, &cap_hash_a, epoch);
        let ann_other_epoch = PioAnnouncement::new(&i1, &cap_hash_a, epoch.saturating_add(1));
        let matched = overlap(&[(i1.clone(), cap_hash_a)], &[ann_same, ann_other_epoch], epoch);
        prop_assert_eq!(matched, vec![bind_hash(&i1, &cap_hash_a)]);

        let rec = reconcile(&set_a, &set_b, 4);
        let expected_local_only: BTreeSet<[u8; 32]> = set_a.difference(&set_b).copied().collect();
        let expected_remote_only: BTreeSet<[u8; 32]> = set_b.difference(&set_a).copied().collect();
        prop_assert_eq!(rec.only_local, expected_local_only);
        prop_assert_eq!(rec.only_remote, expected_remote_only);
    }
}
