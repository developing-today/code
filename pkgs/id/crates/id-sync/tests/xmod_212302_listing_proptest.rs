//! Property-based tests for `id_sync::listing` (Refs #18855).
//!
//! Covers `verify_listing`, `Listing::world_id`, `Listing::operator`,
//! `ListingSource` visibility gating, `ListingSubject` mapping, `ListingFacts`
//! binding/signature checks, `ListingRefusal::code`, and `content_address`.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn make_facts(operator: &SigningKey, issued_at: u64, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "a quiet test world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["calm".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash,
    }
}

proptest! {
    #[test]
    fn world_listing_with_bound_facts_verifies_operator_world_id_and_content_address(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
        epoch in 1u64..10_000,
        is_direct in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, issued_at, epoch);
        let body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            seq,
            Some(record.facts.digest_bytes()),
        );
        let Ok(announcement) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing valid announcement failed"));
        };
        let source = if is_direct {
            ListingSource::Direct
        } else {
            ListingSource::Registry
        };

        let Ok(listing) = verify_listing(&announcement, Some(&record), source, issued_at) else {
            return Err(TestCaseError::fail("expected valid world listing"));
        };
        let Ok(packet) = announcement.to_bytes() else {
            return Err(TestCaseError::fail("encoding signed announcement failed"));
        };

        prop_assert_eq!(listing.world_id(), world_key.verifying_key().to_bytes());
        prop_assert_eq!(
            listing.operator(),
            Some(&ProviderIdentity::from_verifying_key(&op_key.verifying_key()))
        );
        prop_assert_eq!(listing.subject, ListingSubject::World { node_id });
        prop_assert_eq!(listing.facts, ListingFacts::Verified(record));
        prop_assert_eq!(listing.content_address, *blake3::hash(&packet).as_bytes());
    }

    #[test]
    fn unbound_world_and_app_listings_preserve_subject_and_have_no_operator(
        world_seed in any::<[u8; 32]>(),
        subject_bytes in any::<[u8; 32]>(),
        is_app in any::<bool>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let subject = if is_app {
            Subject::Program {
                content_hash: subject_bytes,
            }
        } else {
            Subject::Endpoint {
                node_id: subject_bytes,
                relay: None,
            }
        };
        let body = make_announcement(
            &world_key,
            Visibility::Listed,
            subject,
            issued_at,
            lifetime,
            seq,
            None,
        );
        let Ok(announcement) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing valid announcement failed"));
        };

        let Ok(listing) = verify_listing(&announcement, None, ListingSource::Registry, issued_at) else {
            return Err(TestCaseError::fail("expected valid unbound listing"));
        };
        prop_assert_eq!(&listing.facts, &ListingFacts::Unbound);
        prop_assert_eq!(listing.operator(), None);
        if is_app {
            prop_assert_eq!(
                listing.subject,
                ListingSubject::App {
                    content_hash: subject_bytes
                }
            );
        } else {
            prop_assert_eq!(
                listing.subject,
                ListingSubject::World {
                    node_id: subject_bytes
                }
            );
        }
    }

    #[test]
    fn unlisted_visibility_is_refused_in_registry_and_accepted_direct(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let body = make_announcement(
            &world_key,
            Visibility::Unlisted,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            seq,
            None,
        );
        let Ok(announcement) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing valid announcement failed"));
        };

        let reg = verify_listing(&announcement, None, ListingSource::Registry, issued_at);
        prop_assert_eq!(reg.as_ref(), Err(&ListingRefusal::UnlistedInRegistry));
        if let Err(refusal) = reg {
            prop_assert_eq!(refusal.code(), "listing.unlisted_in_registry");
        }

        let Ok(direct) = verify_listing(&announcement, None, ListingSource::Direct, issued_at) else {
            return Err(TestCaseError::fail("direct unlisted listing should verify"));
        };
        prop_assert_eq!(direct.world_id(), world_key.verifying_key().to_bytes());
    }

    #[test]
    fn facts_binding_refusals_cover_missing_mismatch_unsolicited_and_bad_signature(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        alt_op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        epoch in 1u64..10_000,
    ) {
        prop_assume!(op_seed != alt_op_seed);

        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let alt_op_key = SigningKey::from_bytes(&alt_op_seed);

        let record = make_facts(&op_key, issued_at, epoch);
        let other = make_facts(&op_key, issued_at, epoch + 1);
        let mut wrong_sig = record.clone();
        wrong_sig.signature = SignedWorldFacts::sign(record.facts.clone(), &alt_op_key).signature;

        let bound_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            1,
            Some(record.facts.digest_bytes()),
        );
        let Ok(bound) = SignedAnnouncement::sign(&world_key, bound_body) else {
            return Err(TestCaseError::fail("signing bound announcement failed"));
        };

        let missing = verify_listing(&bound, None, ListingSource::Registry, issued_at);
        prop_assert_eq!(missing.as_ref(), Err(&ListingRefusal::FactsMissing));
        if let Err(refusal) = missing {
            prop_assert_eq!(refusal.code(), "listing.facts_missing");
        }

        let mismatch = verify_listing(&bound, Some(&other), ListingSource::Registry, issued_at);
        prop_assert_eq!(mismatch.as_ref(), Err(&ListingRefusal::FactsMismatch));
        if let Err(refusal) = mismatch {
            prop_assert_eq!(refusal.code(), "listing.facts_mismatch");
        }

        let bad_sig = verify_listing(&bound, Some(&wrong_sig), ListingSource::Registry, issued_at);
        prop_assert_eq!(bad_sig.as_ref(), Err(&ListingRefusal::FactsSignature));
        if let Err(refusal) = bad_sig {
            prop_assert_eq!(refusal.code(), "listing.facts_signature");
        }

        let unbound_body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            2,
            None,
        );
        let Ok(unbound) = SignedAnnouncement::sign(&world_key, unbound_body) else {
            return Err(TestCaseError::fail("signing unbound announcement failed"));
        };
        let unsolicited = verify_listing(&unbound, Some(&record), ListingSource::Registry, issued_at);
        prop_assert_eq!(unsolicited, Err(ListingRefusal::FactsMismatch));
    }

    #[test]
    fn app_announcement_with_facts_hash_always_refused_with_facts_on_app(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        pass_facts in any::<bool>(),
        is_direct in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let record = make_facts(&op_key, issued_at, 1);

        let body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Program { content_hash },
            issued_at,
            lifetime,
            1,
            Some(record.facts.digest_bytes()),
        );
        let Ok(announcement) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing app announcement failed"));
        };
        let source = if is_direct {
            ListingSource::Direct
        } else {
            ListingSource::Registry
        };
        let facts_arg = if pass_facts { Some(&record) } else { None };
        let res = verify_listing(&announcement, facts_arg, source, issued_at);
        prop_assert_eq!(res.as_ref(), Err(&ListingRefusal::FactsOnApp));
        if let Err(refusal) = res {
            prop_assert_eq!(refusal.code(), "listing.facts_on_app");
        }
    }

    #[test]
    fn expired_or_modified_announcement_refused_with_announcement_code(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        extra_secs in 0u64..100_000,
        seq in 1u64..10_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let body = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            seq,
            None,
        );
        let Ok(announcement) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing valid announcement failed"));
        };

        let expired_now = issued_at.saturating_add(lifetime).saturating_add(extra_secs);
        let expired = verify_listing(&announcement, None, ListingSource::Registry, expired_now);
        match expired {
            Err(refusal @ ListingRefusal::Announcement(_)) => {
                prop_assert_eq!(refusal.code(), "listing.announcement");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Announcement refusal for expired listing, got {other:?}"
                )));
            }
        }

        let mut modified = announcement;
        modified.announcement.seq = modified.announcement.seq.wrapping_add(1);
        let bad_sig = verify_listing(&modified, None, ListingSource::Registry, issued_at);
        match bad_sig {
            Err(refusal @ ListingRefusal::Announcement(_)) => {
                prop_assert_eq!(refusal.code(), "listing.announcement");
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected Announcement refusal for modified body, got {other:?}"
                )));
            }
        }
    }

    #[test]
    fn distinct_sequence_numbers_yield_distinct_content_addresses(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..2_000_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq_a in 1u64..10_000,
        seq_b in 1u64..10_000,
    ) {
        prop_assume!(seq_a != seq_b);

        let world_key = SigningKey::from_bytes(&world_seed);
        let body_a = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            seq_a,
            None,
        );
        let body_b = make_announcement(
            &world_key,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            lifetime,
            seq_b,
            None,
        );
        let Ok(ann_a) = SignedAnnouncement::sign(&world_key, body_a) else {
            return Err(TestCaseError::fail("signing ann_a failed"));
        };
        let Ok(ann_b) = SignedAnnouncement::sign(&world_key, body_b) else {
            return Err(TestCaseError::fail("signing ann_b failed"));
        };
        let Ok(listing_a) = verify_listing(&ann_a, None, ListingSource::Registry, issued_at) else {
            return Err(TestCaseError::fail("verifying ann_a failed"));
        };
        let Ok(listing_b) = verify_listing(&ann_b, None, ListingSource::Registry, issued_at) else {
            return Err(TestCaseError::fail("verifying ann_b failed"));
        };
        prop_assert_ne!(listing_a.content_address, listing_b.content_address);
    }
}
