//! Property-based tests for `id_sync::federation::slices::b28_takeover_response`.
//!
//! Covers `Cause`/`Window`/`Refusal` label and hostility invariants,
//! `Incident::touches` key and disabled-server matching, and `BlastRadius`
//! window partition and count invariants.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b02_key_revocation::RecordStatus;
use id_sync::federation::slices::b28_takeover_response::{
    BlastRadius, Cause, Exposure, Incident, KeyBytes, ObjectId, Refusal, Window,
};
use proptest::prelude::*;

fn key_bytes(tag: u8) -> KeyBytes {
    [tag; 32]
}

fn obj_id(tag: u8) -> ObjectId {
    [tag; 32]
}

fn arb_cause() -> impl Strategy<Value = Cause> {
    prop_oneof![
        Just(Cause::KeyCompromise),
        Just(Cause::ServerTakeover),
        Just(Cause::Indeterminate),
    ]
}

fn arb_window() -> impl Strategy<Value = Window> {
    prop_oneof![Just(Window::Prior), Just(Window::Suspect)]
}

fn arb_refusal() -> impl Strategy<Value = Refusal> {
    prop_oneof![
        Just(Refusal::RevokedKey),
        Just(Refusal::DisabledPeer),
        Just(Refusal::HostileLineage),
    ]
}

proptest! {
    #[test]
    fn cause_window_and_refusal_labels_and_hostility_are_consistent(
        cause in arb_cause(),
        window in arb_window(),
        refusal in arb_refusal(),
    ) {
        prop_assert_eq!(
            cause.server_hostile(),
            !matches!(cause, Cause::KeyCompromise)
        );
        prop_assert!(!cause.label().is_empty());
        prop_assert!(!window.label().is_empty());
        prop_assert!(!refusal.label().is_empty());
    }

    #[test]
    fn incident_touches_matches_revoked_keys_or_disabled_server(
        server in "[a-z0-9_-]{1,10}",
        probe_peer in "[a-z0-9_-]{1,10}",
        revoked_tags in prop::collection::btree_set(0u8..16u8, 0..=6),
        probe_key_tag in 0u8..16u8,
        peer_disabled in any::<bool>(),
        cause in arb_cause(),
        suspected_from in 0u64..=100_000u64,
        detect_delta in 0u64..=10_000u64,
    ) {
        let keys: BTreeSet<KeyBytes> = revoked_tags.into_iter().map(key_bytes).collect();
        let probe_key = key_bytes(probe_key_tag);
        let incident = Incident {
            id: "inc-1".to_string(),
            server: server.clone(),
            cause,
            keys: keys.clone(),
            peer_disabled,
            suspected_from,
            detected_at: suspected_from + detect_delta,
        };

        let expected = keys.contains(&probe_key) || (peer_disabled && probe_peer == server);
        prop_assert_eq!(incident.touches(&probe_key, &probe_peer), expected);
    }

    #[test]
    fn blast_radius_windows_partition_records_and_counts_match(
        cause in arb_cause(),
        entries in prop::collection::btree_map(
            "[a-z0-9]{1,8}",
            (0u8..12u8, 0u64..=100_000u64, arb_window()),
            0..=16,
        ),
    ) {
        let mut records = BTreeMap::new();
        let mut objects = BTreeSet::new();
        for (rec_id, (obj_tag, admitted_at, window)) in entries {
            let object_id = obj_id(obj_tag);
            objects.insert(object_id);
            records.insert(
                rec_id,
                Exposure {
                    object_id,
                    admitted_at,
                    window,
                    status: RecordStatus::Accepted,
                },
            );
        }

        let br = BlastRadius {
            incident_id: "inc-br".to_string(),
            cause,
            records: records.clone(),
            objects: objects.clone(),
        };

        let prior = br.in_window(Window::Prior);
        let suspect = br.in_window(Window::Suspect);

        prop_assert!(prior.is_disjoint(&suspect));
        prop_assert_eq!(br.count_in_window(Window::Prior), prior.len());
        prop_assert_eq!(br.count_in_window(Window::Suspect), suspect.len());
        prop_assert_eq!(
            br.count_in_window(Window::Prior) + br.count_in_window(Window::Suspect),
            br.record_count()
        );
        prop_assert_eq!(br.record_count(), records.len());
        prop_assert_eq!(br.object_count(), objects.len());
        prop_assert_eq!(br.is_empty(), records.is_empty());

        let union: BTreeSet<String> = prior.union(&suspect).cloned().collect();
        let all_keys: BTreeSet<String> = records.keys().cloned().collect();
        prop_assert_eq!(union, all_keys);
    }
}
