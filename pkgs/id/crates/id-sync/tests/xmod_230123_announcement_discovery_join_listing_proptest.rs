//! Cross-module property-based tests for `announcement`, `discovery_join`, and `listing`
//! (`id-sync` audit batch `20261223-230123`).
//!
//! Covers signed announcement packet serialization/verification and sequence monotonicity,
//! pre-join `facts_state` and `route_for` disclosure invariants, and `verify_listing`
//! registry/direct visibility, facts binding, and app-listing refusal rules.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn make_facts(op_seed: [u8; 32], world: &str, epoch: u64, issued_at: u64) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["sync".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        &key,
    )
}

fn make_world_announcement(
    key: &SigningKey,
    name: String,
    node_id: [u8; 32],
    relay: Option<String>,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description: "world description".to_owned(),
        subject: Subject::Endpoint { node_id, relay },
        occupancy: Occupancy::HasRoom,
        tags: vec!["mesh".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `SignedAnnouncement` round-trips cleanly through `to_bytes`/`from_bytes`, enforces
    /// lifetime and sequence monotonicity, and rejects byte tampering.
    #[test]
    fn announcement_sign_roundtrip_and_sequence_monotonicity(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[A-Za-z][A-Za-z0-9 _-]{0,24}",
        issued_at in 1_000u64..1_000_000u64,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000u64,
        listed in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let visibility = if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let expires_at = issued_at + lifetime;
        let ann = make_world_announcement(
            &key,
            name.clone(),
            node_id,
            Some("https://relay.example".to_owned()),
            visibility,
            issued_at,
            expires_at,
            seq,
            None,
        );
        let signed = SignedAnnouncement::sign(&key, ann.clone()).unwrap();
        let bytes = signed.to_bytes().unwrap();
        let decoded = SignedAnnouncement::from_bytes(&bytes).unwrap();
        prop_assert_eq!(decoded.clone(), signed);
        prop_assert!(decoded.verify_at(issued_at).is_ok());
        prop_assert!(decoded.verify_at(expires_at).is_err());

        // Strictly higher seq is accepted after previous; equal or lower is rejected.
        let newer = make_world_announcement(
            &key,
            name,
            node_id,
            None,
            visibility,
            issued_at,
            expires_at,
            seq + 1,
            None,
        );
        prop_assert!(newer.accepts_after(Some(&ann)).is_ok());
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());
        prop_assert!(ann.accepts_after(Some(&newer)).is_err());

        // Flipping a byte in the serialized packet fails verification or decoding.
        let mut corrupted = bytes;
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0x01;
        let bad = SignedAnnouncement::from_bytes(&corrupted).and_then(|s| s.verify());
        prop_assert!(bad.is_err());
    }

    /// `discovery_join::facts_state` and `listing::verify_listing` agree on verified vs
    /// mismatched vs absent pre-join facts, and `verify_listing` enforces registry visibility
    /// and app-listing facts refusal.
    #[test]
    fn announcement_facts_state_and_verify_listing_consistency(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[A-Za-z][A-Za-z0-9 _-]{0,20}",
        issued_at in 10_000u64..1_000_000u64,
        ttl in 100u64..50_000u64,
        epoch in 1u64..100u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let now = issued_at + 10;
        let expires_at = issued_at + ttl;
        let facts = make_facts(op_seed, &name, epoch, issued_at);
        let facts_digest = facts.facts.digest_bytes();

        // Bound world announcement with matching facts verifies in both modules.
        let bound_ann = make_world_announcement(
            &world_key,
            name.clone(),
            node_id,
            Some("https://relay.example".to_owned()),
            Visibility::Listed,
            issued_at,
            expires_at,
            1,
            Some(facts_digest),
        );
        let signed_bound = SignedAnnouncement::sign(&world_key, bound_ann.clone()).unwrap();

        let state_ok = facts_state(&bound_ann, Some(&facts));
        prop_assert!(state_ok.is_verified());
        prop_assert_eq!(state_ok.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let listing_ok =
            verify_listing(&signed_bound, Some(&facts), ListingSource::Registry, now).unwrap();
        prop_assert_eq!(listing_ok.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(listing_ok.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing_ok.facts.clone(), ListingFacts::Verified(facts.clone()));
        prop_assert_eq!(listing_ok.operator(), Some(&facts.facts.operator));

        // Missing facts on a bound announcement -> Absent in facts_state, FactsMissing in listing.
        let state_absent = facts_state(&bound_ann, None);
        prop_assert_eq!(state_absent.clone(), FactsState::Absent);
        prop_assert_eq!(state_absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert_eq!(
            verify_listing(&signed_bound, None, ListingSource::Direct, now),
            Err(ListingRefusal::FactsMissing)
        );

        // Wrong facts digest -> Mismatched in facts_state, FactsMismatch in listing.
        let other_facts = make_facts(op_seed, &name, epoch + 1, issued_at);
        let state_bad = facts_state(&bound_ann, Some(&other_facts));
        prop_assert!(!state_bad.is_verified());
        prop_assert_eq!(state_bad.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert_eq!(
            verify_listing(&signed_bound, Some(&other_facts), ListingSource::Direct, now),
            Err(ListingRefusal::FactsMismatch)
        );

        // Unlisted world is refused from Registry source, accepted from Direct source.
        let unlisted_ann = make_world_announcement(
            &world_key,
            name.clone(),
            node_id,
            None,
            Visibility::Unlisted,
            issued_at,
            expires_at,
            1,
            None,
        );
        let signed_unlisted = SignedAnnouncement::sign(&world_key, unlisted_ann).unwrap();
        prop_assert_eq!(
            verify_listing(&signed_unlisted, None, ListingSource::Registry, now),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        let direct_listing =
            verify_listing(&signed_unlisted, None, ListingSource::Direct, now).unwrap();
        prop_assert_eq!(direct_listing.facts.clone(), ListingFacts::Unbound);
        prop_assert!(direct_listing.operator().is_none());

        // App announcement binding world facts is refused with FactsOnApp.
        let app_ann = Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name,
            description: "app description".to_owned(),
            subject: Subject::Program { content_hash },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq: 1,
            facts_hash: Some(facts_digest),
        };
        let signed_app = SignedAnnouncement::sign(&world_key, app_ann).unwrap();
        prop_assert_eq!(
            verify_listing(&signed_app, Some(&facts), ListingSource::Direct, now),
            Err(ListingRefusal::FactsOnApp)
        );
    }

    /// `discovery_join::route_for` enforces relay-required mode and matches exact UI
    /// disclosure strings across all `(relay_required, relay)` combinations.
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        has_relay in any::<bool>(),
        host in "[a-z][a-z0-9-]{0,12}",
    ) {
        let relay_url = format!("https://{host}.relay.example");
        let relay = has_relay.then_some(relay_url.as_str());
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };

        match route_for(&config, relay) {
            Ok(route) => {
                if relay_required {
                    prop_assert!(!route.opens_direct());
                    prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                    prop_assert_eq!(
                        route,
                        JoinRoute::RelayOnly {
                            relay: relay_url
                        }
                    );
                } else {
                    prop_assert!(route.opens_direct());
                    prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                    prop_assert_eq!(
                        route,
                        JoinRoute::DirectAllowed {
                            relay: relay.map(str::to_owned)
                        }
                    );
                }
            }
            Err(_) => {
                prop_assert!(relay_required && !has_relay);
            }
        }
    }
}
