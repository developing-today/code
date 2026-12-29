//! Property-based tests for `id_sync::listing` (Run 120 audit).
//!
//! Covers world and app listing verification (`verify_listing`), registry
//! visibility enforcement (`UnlistedInRegistry`), pre-join facts hash and
//! operator signature binding (`FactsMissing`, `FactsMismatch`,
//! `FactsSignature`, `FactsOnApp`), content addressing, and expiry/tamper
//! refusals (`Announcement`).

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

const NOW: u64 = 1_763_500_000;

fn build_facts(operator_seed: [u8; 32], world: &str, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "listing-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW,
            expires_at: None,
        },
        &operator,
    )
}

fn build_announcement(
    world_seed: [u8; 32],
    visibility: Visibility,
    subject: Subject,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "harbor".to_owned(),
            description: "property test listing".to_owned(),
            subject,
            occupancy: Occupancy::HasRoom,
            tags: vec!["calm".to_owned()],
            visibility,
            issued_at: NOW.saturating_sub(60),
            expires_at: NOW.saturating_add(3_600),
            seq,
            facts_hash,
        },
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Unbound world and app announcements verify for `Direct` and (when
    /// `Listed`) `Registry` sources, refuse `Unlisted` in `Registry`, and
    /// preserve exact `world_id`, `subject`, `Unbound` facts, and BLAKE3
    /// `content_address`.
    #[test]
    fn verify_listing_world_and_app_unbound_and_registry_visibility(
        world_seed in any::<[u8; 32]>(),
        target_id in any::<[u8; 32]>(),
        is_app in any::<bool>(),
        is_listed in any::<bool>(),
        is_registry in any::<bool>(),
        seq in 1u64..=10_000,
    ) {
        let visibility = if is_listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let source = if is_registry {
            ListingSource::Registry
        } else {
            ListingSource::Direct
        };
        let subject = if is_app {
            Subject::Program {
                content_hash: target_id,
            }
        } else {
            Subject::Endpoint {
                node_id: target_id,
                relay: Some("https://relay.example".to_owned()),
            }
        };

        let Some(ann) = build_announcement(world_seed, visibility, subject, None, seq) else {
            prop_assert!(false, "valid announcement must sign");
            return Ok(());
        };
        let Ok(packet) = ann.to_bytes() else {
            prop_assert!(false, "signed announcement must serialize");
            return Ok(());
        };
        let expected_addr = *blake3::hash(&packet).as_bytes();

        let outcome = verify_listing(&ann, None, source, NOW);
        if source == ListingSource::Registry && visibility != Visibility::Listed {
            prop_assert_eq!(outcome, Err(ListingRefusal::UnlistedInRegistry));
            prop_assert_eq!(
                ListingRefusal::UnlistedInRegistry.code(),
                "listing.unlisted_in_registry"
            );
        } else {
            let Ok(listing) = outcome else {
                prop_assert!(false, "valid unbound announcement must verify");
                return Ok(());
            };
            prop_assert_eq!(listing.world_id(), ann.announcement.world_id);
            prop_assert_eq!(listing.content_address, expected_addr);
            prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
            prop_assert_eq!(listing.operator(), None);
            let expected_subject = if is_app {
                ListingSubject::App {
                    content_hash: target_id,
                }
            } else {
                ListingSubject::World { node_id: target_id }
            };
            prop_assert_eq!(listing.subject, expected_subject);
        }
    }

    /// `verify_listing` enforces every facts-binding invariant: matching hash
    /// + valid signature yields `Verified`, missing record yields
    /// `FactsMissing`, mismatched/unbound hash yields `FactsMismatch`, forged
    /// signature yields `FactsSignature`, and app facts binding yields
    /// `FactsOnApp`.
    #[test]
    fn verify_listing_facts_binding_and_all_refusals(
        world_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        world_name in "[a-z0-9_-]{1,20}",
        epoch in 1u64..=10_000,
        hash_flip_idx in 0usize..32,
        sig_flip_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let record = build_facts(operator_seed, &world_name, epoch);
        let digest = record.facts.digest_bytes();

        let Some(bound_world) = build_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(digest),
            1,
        ) else {
            prop_assert!(false, "bound world announcement must sign");
            return Ok(());
        };

        // 1. Verified world facts.
        let Ok(verified) =
            verify_listing(&bound_world, Some(&record), ListingSource::Registry, NOW)
        else {
            prop_assert!(false, "matching signed facts must verify");
            return Ok(());
        };
        prop_assert_eq!(&verified.facts, &ListingFacts::Verified(record.clone()));
        prop_assert_eq!(verified.operator(), Some(&record.facts.operator));

        // 2. Missing facts when bound.
        let missing = verify_listing(&bound_world, None, ListingSource::Registry, NOW);
        prop_assert_eq!(missing, Err(ListingRefusal::FactsMissing));
        prop_assert_eq!(ListingRefusal::FactsMissing.code(), "listing.facts_missing");

        // 3. Mismatched bound hash.
        let mut wrong_hash = digest;
        wrong_hash[hash_flip_idx] ^= flip_mask;
        let Some(wrong_bound) = build_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            Some(wrong_hash),
            2,
        ) else {
            prop_assert!(false, "wrong-bound announcement must sign");
            return Ok(());
        };
        let mismatch = verify_listing(&wrong_bound, Some(&record), ListingSource::Registry, NOW);
        prop_assert_eq!(mismatch, Err(ListingRefusal::FactsMismatch));
        prop_assert_eq!(ListingRefusal::FactsMismatch.code(), "listing.facts_mismatch");

        // 4. Unbound announcement + supplied facts -> FactsMismatch.
        let Some(unbound_world) = build_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            3,
        ) else {
            prop_assert!(false, "unbound announcement must sign");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&unbound_world, Some(&record), ListingSource::Registry, NOW),
            Err(ListingRefusal::FactsMismatch)
        );

        // 5. Forged operator signature -> FactsSignature.
        let mut forged = record.clone();
        forged.signature[sig_flip_idx] ^= flip_mask;
        let sig_err = verify_listing(&bound_world, Some(&forged), ListingSource::Registry, NOW);
        prop_assert_eq!(sig_err, Err(ListingRefusal::FactsSignature));
        prop_assert_eq!(ListingRefusal::FactsSignature.code(), "listing.facts_signature");

        // 6. App announcement binding facts -> FactsOnApp (even when facts is None).
        let Some(app_with_facts) = build_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Program {
                content_hash: node_id,
            },
            Some(digest),
            4,
        ) else {
            prop_assert!(false, "app announcement must sign");
            return Ok(());
        };
        prop_assert_eq!(
            verify_listing(&app_with_facts, None, ListingSource::Direct, NOW),
            Err(ListingRefusal::FactsOnApp)
        );
        prop_assert_eq!(ListingRefusal::FactsOnApp.code(), "listing.facts_on_app");
    }

    /// Expired or tampered announcements fail with `ListingRefusal::Announcement`
    /// (`listing.announcement`) before any listing is produced.
    #[test]
    fn verify_listing_rejects_expired_and_tampered_announcements(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        past_expiry_offset in 0u64..=86_400,
    ) {
        let Some(ann) = build_announcement(
            world_seed,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            None,
            10,
        ) else {
            prop_assert!(false, "announcement must sign");
            return Ok(());
        };

        let expired_now = ann
            .announcement
            .expires_at
            .saturating_add(past_expiry_offset);
        let expired_res = verify_listing(&ann, None, ListingSource::Direct, expired_now);
        prop_assert!(matches!(expired_res, Err(ListingRefusal::Announcement(_))));
        if let Err(err) = expired_res {
            prop_assert_eq!(err.code(), "listing.announcement");
        }

        let mut tampered = ann;
        tampered.announcement.seq = tampered.announcement.seq.wrapping_add(1);
        let tampered_res = verify_listing(&tampered, None, ListingSource::Direct, NOW);
        prop_assert!(matches!(tampered_res, Err(ListingRefusal::Announcement(_))));
    }
}
