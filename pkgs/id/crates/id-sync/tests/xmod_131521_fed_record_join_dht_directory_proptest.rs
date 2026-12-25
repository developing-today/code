//! Cross-module property-based tests for `federation::record_join`, `dht`,
//! and `dht::directory` (Run 33, 20261223-131521).
//!
//! Covers:
//! - `record_join::is_joined_record` and `check_join` fail-closed classification
//!   (`EventIdMismatch`, `BodyNotEnvelope`) across arbitrary payloads and digests.
//! - `DhtPolicy::{from_server, from_worlds, is_on, opted_in}` deduplication,
//!   lexicographic ordering, and empty-set collapse to `DhtPolicy::Off`.
//! - `dht::directory::{validate, Directory::new}` strict selector allowlist,
//!   length bounds (`1..=64`), character class enforcement, and `1..=32` cap.
//! - `dht::directory::RoomListing::retain_live` strict expiry pruning (`expires_at > at`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::dht::DhtPolicy;
use id_sync::dht::directory::{Directory, Hint, RoomListing, validate};
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_record_join_digest_mismatch_and_non_envelope_refusal(
        body in prop::collection::vec(any::<u8>(), 0..256),
        wrong_mask in 1u8..=255u8,
        verifying_key in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
    ) {
        let digest = *blake3::hash(&body).as_bytes();
        // Matching BLAKE3 digest always counts as claiming the join.
        prop_assert!(is_joined_record(&digest, &body));

        // Flipping a bit in event_id must fail closed with EventIdMismatch.
        let mut bad_event_id = digest;
        bad_event_id[0] ^= wrong_mask;
        prop_assert_eq!(
            check_join(&bad_event_id, &verifying_key, &object_id, &body),
            Err(JoinRefusal::EventIdMismatch)
        );

        // Random bytes that are not a valid canonical envelope fail with
        // BodyNotEnvelope or BodyNotValidRecord when event_id matches.
        let res = check_join(&digest, &verifying_key, &object_id, &body);
        prop_assert!(matches!(
            res,
            Err(JoinRefusal::BodyNotEnvelope | JoinRefusal::BodyNotValidRecord)
        ));
    }

    #[test]
    fn prop_dht_policy_from_worlds_dedup_sorted_and_server_toggle(
        worlds in prop::collection::vec("[a-z0-9_-]{1,16}", 0..24),
        server_enabled in any::<bool>(),
    ) {
        let srv = DhtPolicy::from_server(server_enabled);
        prop_assert_eq!(srv.is_on(), server_enabled);
        prop_assert_eq!(srv.opted_in().count(), 0);

        let policy = DhtPolicy::from_worlds(worlds.iter().cloned());
        let unique: BTreeSet<String> = worlds.into_iter().collect();
        if unique.is_empty() {
            prop_assert_eq!(policy.clone(), DhtPolicy::Off);
            prop_assert!(!policy.is_on());
            prop_assert_eq!(policy.opted_in().count(), 0);
        } else {
            prop_assert!(policy.is_on());
            let got: Vec<&str> = policy.opted_in().collect();
            let expected: Vec<&str> = unique.iter().map(String::as_str).collect();
            prop_assert_eq!(got, expected);
        }
    }

    #[test]
    fn prop_directory_validate_and_allowlist_bounds(
        kind_idx in 0usize..6,
        name in "[a-z0-9_-]{1,64}",
        bad_kind in "[a-z]{1,8}",
        count in 0usize..40,
    ) {
        let valid_kinds = ["room", "server", "peer", "presence", "board", "replay"];
        let kind = valid_kinds[kind_idx];
        let selector = format!("{kind}:{name}");
        prop_assert!(validate(&selector).is_ok());

        // Uppercase or too-long names must fail closed.
        let upper = format!("{kind}:{}", name.to_uppercase());
        if upper != selector {
            prop_assert!(validate(&upper).is_err());
        }
        let too_long = format!("{kind}:{}", "a".repeat(65));
        prop_assert!(validate(&too_long).is_err());

        // Unknown kinds must fail closed.
        if !valid_kinds.contains(&bad_kind.as_str()) {
            let bad = format!("{bad_kind}:{name}");
            prop_assert!(validate(&bad).is_err());
        }

        // Directory::new enforces 1..=32 entries.
        let entries: Vec<String> = (0..count).map(|i| format!("{kind}:svc-{i}")).collect();
        let dir = Directory::new(entries);
        if (1..=32).contains(&count) {
            prop_assert!(dir.is_ok());
        } else {
            prop_assert!(dir.is_err());
        }
    }

    #[test]
    fn prop_room_listing_retain_live_strict_expiry(
        room_exp in 0u64..1_000u64,
        svc_exps in prop::collection::vec(0u64..1_000u64, 0..16),
        at in 0u64..1_000u64,
    ) {
        let mut listing = RoomListing {
            room: Hint {
                endpoint: "ep-room".to_owned(),
                service: "room:lobby".to_owned(),
                expires_at: room_exp,
            },
            services: svc_exps
                .iter()
                .enumerate()
                .map(|(i, &exp)| Hint {
                    endpoint: format!("ep-{i}"),
                    service: format!("server:s{i}"),
                    expires_at: exp,
                })
                .collect(),
        };

        let room_live = listing.retain_live(at);
        prop_assert_eq!(room_live, room_exp > at);

        let expected_live_count = svc_exps.iter().filter(|&&e| e > at).count();
        prop_assert_eq!(listing.services.len(), expected_live_count);
        for svc in &listing.services {
            prop_assert!(svc.expires_at > at);
        }
    }
}
