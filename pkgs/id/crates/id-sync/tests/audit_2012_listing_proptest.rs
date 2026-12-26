//! Property-based tests for `id_sync::listing`.
//!
//! Covers `verify_listing` for listed/unlisted worlds and apps across
//! `ListingSource::Registry` and `ListingSource::Direct`, verified vs unbound
//! facts, `Listing::world_id`/`operator`/`content_address` invariants, and
//! fail-closed `ListingRefusal` paths (`UnlistedInRegistry`, `FactsMissing`,
//! `FactsMismatch`, `FactsOnApp`, and expired `Announcement`).

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn arb_seed() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_facts(
    operator_seed: &[u8; 32],
    world: &str,
    issued_at: u64,
    epoch: u64,
) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        &operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    name: &str,
    visibility: Visibility,
    subject: Subject,
    issued_at: u64,
    expires_at: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "proptest listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq: 1,
        facts_hash,
    }
}

proptest! {
    #[test]
    fn listed_world_with_bound_facts_verifies_for_registry_and_direct(
        world_seed in arb_seed(),
        node_seed in arb_seed(),
        operator_seed in arb_seed(),
        name in "[a-z][a-z0-9-]{0,12}",
        epoch in 1u64..10_000u64,
        issued_at in 1_700_000_000u64..1_800_000_000u64,
        lifetime in 60u64..7_200u64,
        probe in 0u64..7_200u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let expires_at = issued_at.saturating_add(lifetime);
        let now = issued_at.saturating_add(probe % lifetime);

        let record = make_facts(&operator_seed, &name, issued_at, epoch);
        let ann = make_announcement(
            &world_key,
            &name,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            expires_at,
            Some(record.facts.digest_bytes()),
        );
        let signed = match SignedAnnouncement::sign(&world_key, ann) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "SignedAnnouncement::sign failed: {err}");
                return Ok(());
            }
        };
        let packet_bytes = match signed.to_bytes() {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "to_bytes failed: {err}");
                return Ok(());
            }
        };
        let expected_addr = *blake3::hash(&packet_bytes).as_bytes();

        for source in [ListingSource::Registry, ListingSource::Direct] {
            let listing = match verify_listing(&signed, Some(&record), source, now) {
                Ok(l) => l,
                Err(err) => {
                    prop_assert!(false, "verify_listing failed for {source:?}: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
            prop_assert_eq!(listing.content_address, expected_addr);
            prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
            prop_assert_eq!(&listing.facts, &ListingFacts::Verified(record.clone()));
            prop_assert_eq!(listing.operator(), Some(&record.facts.operator));
        }

        // Expired timestamp fails with Announcement refusal.
        let expired = verify_listing(&signed, Some(&record), ListingSource::Direct, expires_at);
        prop_assert!(matches!(expired, Err(ListingRefusal::Announcement(_))));
        if let Err(refusal) = expired {
            prop_assert_eq!(refusal.code(), "listing.announcement");
        }
    }

    #[test]
    fn unlisted_world_is_refused_in_registry_and_accepted_direct(
        world_seed in arb_seed(),
        node_seed in arb_seed(),
        name in "[a-z][a-z0-9-]{0,12}",
        issued_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let ann = make_announcement(
            &world_key,
            &name,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            issued_at + 3_600,
            None,
        );
        let signed = match SignedAnnouncement::sign(&world_key, ann) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "SignedAnnouncement::sign failed: {err}");
                return Ok(());
            }
        };

        let reg_res = verify_listing(&signed, None, ListingSource::Registry, issued_at + 10);
        prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));
        prop_assert_eq!(
            ListingRefusal::UnlistedInRegistry.code(),
            "listing.unlisted_in_registry"
        );

        let direct = match verify_listing(&signed, None, ListingSource::Direct, issued_at + 10) {
            Ok(l) => l,
            Err(err) => {
                prop_assert!(false, "Direct verify_listing failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&direct.facts, &ListingFacts::Unbound);
        prop_assert_eq!(direct.operator(), None);
    }

    #[test]
    fn facts_binding_mismatches_missing_and_app_facts_are_refused(
        world_seed in arb_seed(),
        node_seed in arb_seed(),
        operator_seed in arb_seed(),
        content_hash in arb_seed(),
        issued_at in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let node_id = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let now = issued_at + 10;

        let record_a = make_facts(&operator_seed, "harbor", issued_at, 1);
        let record_b = make_facts(&operator_seed, "harbor", issued_at, 2);

        // 1. Bound hash with missing facts -> FactsMissing.
        let bound_world = match SignedAnnouncement::sign(
            &world_key,
            make_announcement(
                &world_key,
                "harbor",
                Visibility::Listed,
                Subject::Endpoint {
                    node_id,
                    relay: None,
                },
                issued_at,
                issued_at + 3_600,
                Some(record_a.facts.digest_bytes()),
            ),
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign bound_world failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            verify_listing(&bound_world, None, ListingSource::Registry, now),
            Err(ListingRefusal::FactsMissing)
        );
        prop_assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");

        // 2. Bound hash with different facts record -> FactsMismatch.
        prop_assert_eq!(
            verify_listing(&bound_world, Some(&record_b), ListingSource::Registry, now),
            Err(ListingRefusal::FactsMismatch)
        );
        prop_assert_eq!(ListingRefusal::FactsMismatch.code(), "listing.facts_mismatch");

        // 3. Unbound world with supplied facts -> FactsMismatch.
        let unbound_world = match SignedAnnouncement::sign(
            &world_key,
            make_announcement(
                &world_key,
                "harbor",
                Visibility::Listed,
                Subject::Endpoint {
                    node_id,
                    relay: None,
                },
                issued_at,
                issued_at + 3_600,
                None,
            ),
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign unbound_world failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            verify_listing(&unbound_world, Some(&record_a), ListingSource::Registry, now),
            Err(ListingRefusal::FactsMismatch)
        );

        // 4. App with facts_hash -> FactsOnApp; app without facts_hash -> Ok(ListingSubject::App).
        let app_with_facts = match SignedAnnouncement::sign(
            &world_key,
            make_announcement(
                &world_key,
                "harbor-app",
                Visibility::Listed,
                Subject::Program { content_hash },
                issued_at,
                issued_at + 3_600,
                Some(record_a.facts.digest_bytes()),
            ),
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign app_with_facts failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            verify_listing(&app_with_facts, Some(&record_a), ListingSource::Registry, now),
            Err(ListingRefusal::FactsOnApp)
        );
        prop_assert_eq!(ListingRefusal::FactsOnApp.code(), "listing.facts_on_app");

        let app_clean = match SignedAnnouncement::sign(
            &world_key,
            make_announcement(
                &world_key,
                "harbor-app",
                Visibility::Listed,
                Subject::Program { content_hash },
                issued_at,
                issued_at + 3_600,
                None,
            ),
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign app_clean failed: {err}");
                return Ok(());
            }
        };
        let app_listing = match verify_listing(&app_clean, None, ListingSource::Registry, now) {
            Ok(l) => l,
            Err(err) => {
                prop_assert!(false, "verify_listing app_clean failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
        prop_assert_eq!(&app_listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(app_listing.operator(), None);
    }
}
