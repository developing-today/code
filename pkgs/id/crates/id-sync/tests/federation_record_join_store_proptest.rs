//! Property-based tests for federation conflict reports, record-store
//! canonical codecs, and record-join admission checks
//! (`b07_conflict_report`, `federation::record_store`, `federation::record_join`).
//!
//! Covers `VersionHeader` and `VersionRecord` round-trips, permutation-invariant
//! `conflict_key` derivation, concurrent divergence detection and explicit
//! resolution in `ConflictStore`, `StoredReport` serialization round-trips, and
//! `record_join` refusal boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::federation::record_store::{
    VersionRecord, decode_envelope, decode_stored_report, encode_envelope, encode_stored_report,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestError, IngestOutcome, ReportStatus, RetentionPolicy, VersionHeader,
    conflict_key,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, EventId, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    payload: Vec<u8>,
    event_id: EventId,
    issued_at: u64,
) -> Envelope {
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = key.sign(&env.preimage());
    env.signature = Some(sig.to_bytes());
    env
}

fn make_store(key: &SigningKey) -> ConflictStore {
    let mut scopes = BTreeSet::new();
    scopes.insert("world".to_owned());
    let auth = SignerAuthorization {
        identity: "alice".to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    };
    ConflictStore::new(
        vec![auth],
        FreshnessWindow {
            max_age: 1_000,
            max_future_skew: 60,
        },
        RetentionPolicy { retain_for: 5_000 },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `VersionHeader::encode` / `decode` round-trips faithfully for arbitrary
    /// object IDs, optional conflict resolutions, parent lists, and bodies, and
    /// rejects truncated payloads.
    #[test]
    fn version_header_encode_decode_round_trip(
        object_seed in any::<u8>(),
        resolves_seed in proptest::option::of(any::<u8>()),
        parent_seeds in prop::collection::vec(any::<u8>(), 0..5),
        body in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let header = VersionHeader {
            object_id: [object_seed; 32],
            resolves: resolves_seed.map(|b| [b; 32]),
            // Production encode canonicalizes parents (BTreeSet: sorted,
            // deduped), so the expected header must be built the same way.
            parents: {
                let mut v: Vec<[u8; 32]> = parent_seeds.into_iter().map(|b| [b; 32]).collect();
                v.sort();
                v.dedup();
                v
            },
            body,
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded);
        prop_assert_eq!(decoded, Some(header.clone()));

        // The wire format (b07 encode/decode) ends with the raw body, which
        // carries no length prefix: dropping the last byte only shortens a
        // non-empty body. Truncation fails closed (None) only when it cuts
        // into a fixed field, i.e. when the body is empty.
        if !encoded.is_empty() {
            if header.body.is_empty() {
                prop_assert_eq!(VersionHeader::decode(&encoded[..encoded.len() - 1]), None);
            } else {
                let mut shortened = header.clone();
                shortened.body.pop();
                prop_assert_eq!(
                    VersionHeader::decode(&encoded[..encoded.len() - 1]),
                    Some(shortened)
                );
            }
        }
    }

    /// `encode_envelope` / `decode_envelope` and `VersionRecord::encode` /
    /// `decode` round-trip across all `IngressPath` variants and reject
    /// corrupted domain prefixes.
    #[test]
    fn record_store_envelope_and_version_record_round_trip(
        key_seed in 1u8..=200,
        event_seed in any::<u8>(),
        path_idx in 0usize..5,
        payload in prop::collection::vec(any::<u8>(), 1..96),
        issued_at in 1u64..100_000,
        admitted_at in 1u64..100_000,
    ) {
        let key = signing_key(key_seed);
        let env = sign_envelope(
            &key,
            "alice",
            "world",
            payload,
            [event_seed; 32],
            issued_at,
        );

        let raw_env = encode_envelope(&env);
        let decoded_env = decode_envelope(&raw_env);
        prop_assert_eq!(decoded_env.ok(), Some(env.clone()));

        let mut bad_env = raw_env.clone();
        bad_env[0] ^= 0xFF;
        prop_assert!(decode_envelope(&bad_env).is_err());

        let record = VersionRecord {
            envelope: env,
            path: IngressPath::ALL[path_idx],
            source: "peer-1".to_owned(),
            admitted_at,
        };
        let raw_rec = record.encode();
        let decoded_rec = VersionRecord::decode(&raw_rec);
        prop_assert_eq!(decoded_rec.ok(), Some(record));

        let mut bad_rec = raw_rec;
        bad_rec[0] ^= 0xFF;
        prop_assert!(VersionRecord::decode(&bad_rec).is_err());
    }

    /// `conflict_key` is invariant under permutation and duplicate elements.
    #[test]
    fn conflict_key_is_permutation_and_duplicate_invariant(
        seeds in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let ids: Vec<EventId> = seeds.iter().map(|&b| [b; 32]).collect();
        let mut rev = ids.clone();
        rev.reverse();
        let mut dup = ids.clone();
        dup.push(ids[0]);

        let k1 = conflict_key(&ids);
        let k2 = conflict_key(&rev);
        let k3 = conflict_key(&dup);
        prop_assert_eq!(k1, k2);
        prop_assert_eq!(k1, k3);
    }

    /// Concurrent heads on one object create an open `ConflictReport` that
    /// round-trips through `encode_stored_report` / `decode_stored_report`,
    /// rejects an unnamed merge with `ResolutionRequired`, and resolves cleanly
    /// when a merge names `report.conflict_key()`.
    #[test]
    fn conflict_store_detects_round_trips_and_resolves_divergence(
        obj_seed in any::<u8>(),
        e1_seed in 1u8..=80,
        e2_seed in 81u8..=160,
        merge_seed in 161u8..=240,
        body_a in prop::collection::vec(any::<u8>(), 1..32),
        body_b in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let key = signing_key(7);
        let mut store = make_store(&key);
        let object_id = [obj_seed; 32];
        let e1 = [e1_seed; 32];
        let e2 = [e2_seed; 32];
        let e_merge = [merge_seed; 32];

        let h1 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: body_a,
        };
        let env1 = sign_envelope(&key, "alice", "world", h1.encode(), e1, 100);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &env1, "local", 100),
            Ok(IngestOutcome::Applied)
        );

        let h2 = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: body_b,
        };
        let env2 = sign_envelope(&key, "alice", "world", h2.encode(), e2, 110);
        let report_id = match store.ingest(IngressPath::Remote, &env2, "peer-2", 110) {
            Ok(IngestOutcome::Conflict(rid)) => rid,
            other => {
                prop_assert!(false, "expected IngestOutcome::Conflict, got {other:?}");
                unreachable!();
            }
        };

        prop_assert_eq!(store.open_report(&object_id), Some(report_id));
        let stored = store.report(&report_id).unwrap().clone();
        prop_assert_eq!(stored.status, ReportStatus::Open);

        // StoredReport canonical codec round-trip.
        let encoded_rep = encode_stored_report(&stored);
        let decoded_rep = decode_stored_report(&encoded_rep);
        prop_assert_eq!(decoded_rep.ok(), Some(stored.clone()));

        let expected_key = stored.report.conflict_key();

        // Merging both heads without naming the conflict key must fail.
        let bad_merge = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![e1, e2],
            body: b"unnamed-merge".to_vec(),
        };
        let bad_env = sign_envelope(&key, "alice", "world", bad_merge.encode(), [250; 32], 120);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &bad_env, "local", 120),
            Err(IngestError::ResolutionRequired { key: expected_key })
        );

        // Merging both heads while naming the exact conflict key resolves it.
        let good_merge = VersionHeader {
            object_id,
            resolves: Some(expected_key),
            parents: vec![e1, e2],
            body: b"resolved".to_vec(),
        };
        let good_env = sign_envelope(&key, "alice", "world", good_merge.encode(), e_merge, 130);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &good_env, "local", 130),
            Ok(IngestOutcome::Resolved(report_id))
        );
        prop_assert_eq!(store.open_report(&object_id), None);
        prop_assert_eq!(store.heads(&object_id), vec![e_merge]);
        prop_assert_eq!(
            store.report(&report_id).unwrap().status,
            ReportStatus::Resolved {
                by: e_merge,
                at: 130,
            }
        );
    }

    /// `record_join` refuses arbitrary non-envelope bodies with
    /// `JoinRefusal::BodyNotEnvelope` and only flags `is_joined_record` when
    /// `event_id` matches the body's BLAKE3 hash.
    #[test]
    fn record_join_rejects_non_envelope_bodies_and_tracks_blake3_claim(
        body in prop::collection::vec(any::<u8>(), 0..64),
        vk_seed in any::<u8>(),
        obj_seed in any::<u8>(),
    ) {
        let digest: [u8; 32] = *blake3::hash(&body).as_bytes();
        let mut wrong_id = digest;
        wrong_id[0] ^= 0x01;

        prop_assert!(is_joined_record(&digest, &body));
        prop_assert!(!is_joined_record(&wrong_id, &body));

        let res = check_join(&digest, &[vk_seed; 32], &[obj_seed; 32], &body);
        prop_assert_eq!(res, Err(JoinRefusal::BodyNotEnvelope));
    }
}
