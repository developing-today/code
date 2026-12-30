//! Cross-module property-based tests for `federation::record_store`,
//! `federation::record_join`, and B08 `sync_scope` (#12232, #12492, #12279, #10209).
//!
//! Producer batch `20261222-180716` (seed `83a792d64aec13e8d7f011487ddd54f27141f3b0260353bf11213e52571dd505`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
};
use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, within_capacity,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn record_store_envelope_and_version_record_roundtrip_and_tamper(
        signer in "[a-z0-9_-]{1,16}",
        scope in "[a-z0-9/_-]{1,24}",
        source in "[a-z0-9_-]{1,16}",
        verifying_key in any::<[u8; 32]>(),
        sig_opt in prop::option::of(any::<[u8; 64]>()),
        payload in prop::collection::vec(any::<u8>(), 1..96),
        event_id in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
        admitted_at in any::<u64>(),
        path_idx in 0_usize..5_usize,
    ) {
        let env = Envelope {
            signer,
            verifying_key,
            signature: sig_opt,
            scope,
            payload_digest: payload_digest(&payload),
            payload,
            event_id,
            issued_at,
        };
        let encoded_env = encode_envelope(&env);
        let decoded_env = decode_envelope(&encoded_env).expect("encoded envelope decodes");
        prop_assert_eq!(decoded_env, env.clone());

        // Truncated or trailing bytes fail closed with Decode error.
        prop_assert!(matches!(
            decode_envelope(&encoded_env[..encoded_env.len() - 1]),
            Err(RecordStoreError::Decode(_))
        ));
        let mut with_trailing = encoded_env;
        with_trailing.push(0x00);
        prop_assert!(matches!(
            decode_envelope(&with_trailing),
            Err(RecordStoreError::Decode(_))
        ));

        // Mismatched declared payload digest fails closed.
        let mut bad_digest_env = env.clone();
        bad_digest_env.payload_digest[0] ^= 0xFF;
        let bad_encoded = encode_envelope(&bad_digest_env);
        prop_assert!(matches!(
            decode_envelope(&bad_encoded),
            Err(RecordStoreError::Decode(_))
        ));

        // VersionRecord round-trips cleanly across all IngressPath variants.
        let rec = VersionRecord {
            envelope: env,
            path: IngressPath::ALL[path_idx],
            source,
            admitted_at,
        };
        let rec_bytes = rec.encode();
        let rec_decoded = VersionRecord::decode(&rec_bytes).expect("version record decodes");
        prop_assert_eq!(rec_decoded, rec);
    }

    #[test]
    fn record_join_mismatch_and_non_envelope_rejection(
        body in prop::collection::vec(any::<u8>(), 1..64),
        vk in any::<[u8; 32]>(),
        obj in any::<[u8; 32]>(),
    ) {
        let digest: [u8; 32] = *blake3::hash(&body).as_bytes();
        prop_assert!(is_joined_record(&digest, &body));

        let mut wrong_id = digest;
        wrong_id[0] ^= 0x01;
        prop_assert_eq!(
            check_join(&wrong_id, &vk, &obj, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Random bytes are not a valid RecordEnvelope, so check_join with matching digest fails closed.
        let res = check_join(&digest, &vk, &obj, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn b08_sync_scope_exclusion_precedence_and_capacity(
        admitted_at in 100_u64..1_000_u64,
        window in 10_u64..500_u64,
        cap in 0_usize..8_usize,
        count in 1_usize..16_usize,
    ) {
        let config = SyncScopeConfig::new("scope/a", "domain-1")
            .with_capacity(cap)
            .with_retention(window);
        let now = admitted_at.saturating_add(window - 1);

        // Precedence: OutsideScope beats TenantBoundary and NotAuthorized.
        let mut rec = ScopedRecord::live("r1", "scope/other", "domain-2", "d1", admitted_at);
        rec.authorized = false;
        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &config, now), Some(Exclusion::OutsideScope));

        rec.scope = "scope/a".to_owned();
        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &config, now), Some(Exclusion::TenantBoundary));

        rec.trust_domain = "domain-1".to_owned();
        prop_assert_eq!(exclusion(&rec, ObjectKind::Content, &config, now), Some(Exclusion::NotAuthorized));

        // Tombstone withholds Content (DeletedByPolicy) but allows Tombstone within retention.
        let tomb = ScopedRecord::tombstone("r-tomb", "scope/a", "domain-1", admitted_at);
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Content, &config, now), Some(Exclusion::DeletedByPolicy));
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &config, now), None);

        // At exact retention boundary (now == admitted_at + window), record expires.
        let at_expiry = admitted_at.saturating_add(window);
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &config, at_expiry), Some(Exclusion::ExpiredRetention));

        // within_capacity never keeps more than `cap` live records and accounts for every eligible record.
        let records: Vec<ScopedRecord> = (0..count)
            .map(|i| ScopedRecord::live(format!("rec-{i:02}"), "scope/a", "domain-1", format!("dig-{i}"), admitted_at))
            .collect();
        let (kept, held_back) = within_capacity(&records, &config, now);
        prop_assert!(kept.len() <= cap);
        prop_assert_eq!(kept.len() + held_back.len(), count);
    }
}
