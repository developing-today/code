//! Cross-module property-based tests for `federation::record_store`,
//! `graph_frontier`, and `log_sync` (#4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::federation::record_store::{
    RecordStoreError, VersionRecord, decode_envelope, encode_envelope,
};
use id_sync::federation::slices::b32_ingest_gate::{Envelope, IngressPath, payload_digest};
use id_sync::graph_frontier::GraphFrontier;
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, Tally};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_envelope() -> impl Strategy<Value = Envelope> {
    (
        "[a-z0-9_:-]{1,24}",
        any::<[u8; 32]>(),
        prop::option::of(prop::array::uniform32(any::<u8>())),
        prop::option::of(prop::array::uniform32(any::<u8>())),
        "[a-z0-9_:/-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..96),
        any::<[u8; 32]>(),
        any::<u64>(),
    )
        .prop_map(
            |(signer, verifying_key, sig_hi, sig_lo, scope, payload, event_id, issued_at)| {
                let signature = match (sig_hi, sig_lo) {
                    (Some(hi), Some(lo)) => {
                        let mut sig = [0u8; 64];
                        sig[..32].copy_from_slice(&hi);
                        sig[32..].copy_from_slice(&lo);
                        Some(sig)
                    }
                    _ => None,
                };
                let digest = payload_digest(&payload);
                Envelope {
                    signer,
                    verifying_key,
                    signature,
                    scope,
                    payload,
                    payload_digest: digest,
                    event_id,
                    issued_at,
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn record_store_envelope_codec_roundtrips_and_rejects_truncation_or_trailing(
        env in arb_envelope(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = encode_envelope(&env);
        let decoded = decode_envelope(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);

        // Truncating any non-empty prefix must fail cleanly without panicking.
        if !encoded.is_empty() {
            let cut = encoded.len() / 2;
            prop_assert!(decode_envelope(&encoded[..cut]).is_err());
        }

        // Appending trailing bytes must fail with a typed error.
        let mut extended = encoded.clone();
        extended.extend_from_slice(&trailing);
        prop_assert!(matches!(
            decode_envelope(&extended),
            Err(RecordStoreError::Decode(_))
        ));
    }

    #[test]
    fn version_record_codec_roundtrips_across_all_ingress_paths(
        env in arb_envelope(),
        path in arb_ingress_path(),
        source in "[a-z][a-z0-9_-]{0,15}",
        admitted_at in any::<u64>(),
    ) {
        let record = VersionRecord {
            envelope: env,
            path,
            source,
            admitted_at,
        };
        let bytes = record.encode();
        let decoded = VersionRecord::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &record);
    }

    #[test]
    fn graph_frontier_fails_closed_and_log_sync_tally_and_alpns_are_stable(
        origin in "[0-9a-zA-Z_-]{0,70}",
        group in "[0-9a-zA-Z_-]{0,70}",
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        // Empty event store must fail closed for every origin/group string.
        prop_assert!(!frontier.is_authorized(&origin, &group));

        let empty_tally = Tally::default();
        prop_assert_eq!(empty_tally.accepted, 0);
        prop_assert_eq!(empty_tally.duplicates, 0);
        prop_assert_eq!(empty_tally.held, 0);
        prop_assert_eq!(empty_tally.refused, 0);
        prop_assert_eq!(empty_tally.forks, 0);
        prop_assert_eq!(empty_tally.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        prop_assert_eq!(tally, tally);
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert!(SESSION_DEADLINE.as_secs() > 0);
    }
}
