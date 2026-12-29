//! Cross-module property-based tests for `replay`, `log_sync`, and `listing`
//! (Run 34, 20261223-141110).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::log_sync::{SYNC_ALPN, SYNC_ALPN_V2, Tally};
use id_sync::replay::{ALPN as REPLAY_ALPN, check_id};
use proptest::prelude::*;

fn make_announcement(
    key_seed: [u8; 32],
    subject: Subject,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&key_seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: format!("listing-{seq}"),
        description: "proptest listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["listing".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(&key, ann).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `listing::verify_listing` validates world and app listings, computes
    /// deterministic `content_address == blake3(to_bytes())`, and enforces
    /// `UnlistedInRegistry`, `Announcement` expiry, `FactsMissing`, and
    /// `FactsOnApp` refusals.
    #[test]
    fn listing_verify_world_and_app_unbound_and_refusals(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        seq in 1u64..10_000,
        now in 1_000_000u64..2_000_000,
    ) {
        let expires = now + 3_600;

        // Listed world without bound facts verifies from both Registry and Direct.
        let world_listed = make_announcement(
            key_seed,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Listed,
            now,
            expires,
            seq,
            None,
        );
        let expected_addr = *blake3::hash(&world_listed.to_bytes().unwrap()).as_bytes();
        let reg_listing =
            verify_listing(&world_listed, None, ListingSource::Registry, now).expect("valid");
        let dir_listing =
            verify_listing(&world_listed, None, ListingSource::Direct, now).expect("valid");
        prop_assert_eq!(reg_listing.content_address, expected_addr);
        prop_assert_eq!(reg_listing.clone(), dir_listing);
        prop_assert_eq!(reg_listing.world_id(), world_listed.announcement.world_id);
        prop_assert_eq!(reg_listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(reg_listing.facts.clone(), ListingFacts::Unbound);
        prop_assert!(reg_listing.operator().is_none());

        // Expired announcement is refused with Announcement(_).
        let expired_err = verify_listing(&world_listed, None, ListingSource::Direct, expires + 1)
            .expect_err("expired");
        prop_assert_eq!(expired_err.code(), "listing.announcement");

        // Unlisted world is refused from Registry but accepted from Direct.
        let world_unlisted = make_announcement(
            key_seed,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Unlisted,
            now,
            expires,
            seq,
            None,
        );
        prop_assert_eq!(
            verify_listing(&world_unlisted, None, ListingSource::Registry, now),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        prop_assert!(verify_listing(&world_unlisted, None, ListingSource::Direct, now).is_ok());

        // World with bound facts_hash but no supplied record -> FactsMissing.
        let world_bound = make_announcement(
            key_seed,
            Subject::Endpoint { node_id, relay: None },
            Visibility::Listed,
            now,
            expires,
            seq,
            Some(facts_hash),
        );
        prop_assert_eq!(
            verify_listing(&world_bound, None, ListingSource::Direct, now),
            Err(ListingRefusal::FactsMissing)
        );

        // App without facts_hash verifies; app with facts_hash -> FactsOnApp.
        let app_unbound = make_announcement(
            key_seed,
            Subject::Program { content_hash },
            Visibility::Listed,
            now,
            expires,
            seq,
            None,
        );
        let app_listing =
            verify_listing(&app_unbound, None, ListingSource::Registry, now).expect("valid app");
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(app_listing.facts, ListingFacts::Unbound);

        let app_bound = make_announcement(
            key_seed,
            Subject::Program { content_hash },
            Visibility::Listed,
            now,
            expires,
            seq,
            Some(facts_hash),
        );
        prop_assert_eq!(
            verify_listing(&app_bound, None, ListingSource::Direct, now),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    /// `replay::check_id` accepts 64-char lowercase hex digests and rejects
    /// wrong lengths, uppercase hex, or non-hex characters; replay and log_sync
    /// ALPN constants are distinct and non-empty.
    #[test]
    fn replay_check_id_hex_length_and_case_boundaries(
        digest in any::<[u8; 32]>(),
        bad_len in (0usize..64).prop_union(65usize..96),
        flip_idx in 0usize..64,
    ) {
        let mut lower_hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            write!(&mut lower_hex, "{b:02x}").unwrap();
        }
        prop_assert!(check_id(&lower_hex).is_ok());

        // Wrong length must fail.
        let wrong_len: String = std::iter::repeat_n('a', bad_len).collect();
        prop_assert!(check_id(&wrong_len).is_err());

        // Replacing any byte with non-hex ('g') must fail.
        let mut bad_char = lower_hex.clone().into_bytes();
        bad_char[flip_idx] = b'g';
        let bad_char = String::from_utf8(bad_char).unwrap();
        prop_assert!(check_id(&bad_char).is_err());

        // Uppercase hex must fail if any alphabetic hex digit exists.
        let upper_hex = lower_hex.to_ascii_uppercase();
        if upper_hex != lower_hex {
            prop_assert!(check_id(&upper_hex).is_err());
        }

        // ALPN constants must be non-empty and pairwise distinct.
        prop_assert!(!REPLAY_ALPN.is_empty());
        prop_assert!(!SYNC_ALPN.is_empty());
        prop_assert!(!SYNC_ALPN_V2.is_empty());
        prop_assert_ne!(REPLAY_ALPN, SYNC_ALPN);
        prop_assert_ne!(REPLAY_ALPN, SYNC_ALPN_V2);
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    }

    /// `log_sync::Tally` preserves all six counters across `Copy`, `Eq`, and
    /// `Debug`, and `Tally::default()` is strictly zeroed.
    #[test]
    fn log_sync_tally_default_and_equality_invariants(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let copy = tally;
        prop_assert_eq!(tally, copy);
        prop_assert!(!format!("{tally:?}").is_empty(), "condition must hold");
    }

    /// Every `ListingRefusal` variant has a unique `"listing.*"` machine code
    /// and a non-empty human-readable `Display` string.
    #[test]
    fn listing_refusal_codes_and_display_non_empty(reason in ".{1,32}") {
        let variants = [
            ListingRefusal::Announcement(reason),
            ListingRefusal::UnlistedInRegistry,
            ListingRefusal::FactsMissing,
            ListingRefusal::FactsMismatch,
            ListingRefusal::FactsSignature,
            ListingRefusal::FactsOnApp,
        ];
        let mut codes = BTreeSet::new();
        for v in &variants {
            let code = v.code();
            prop_assert!(code.starts_with("listing."));
            prop_assert!(codes.insert(code));
            prop_assert!(!v.to_string().is_empty());
        }
        prop_assert_eq!(codes.len(), variants.len());
    }
}
