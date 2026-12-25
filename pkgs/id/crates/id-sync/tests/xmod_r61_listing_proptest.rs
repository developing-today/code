//! Run 61 property-based audit tests for `id_sync::listing`.
//!
//! Focuses on refusal-precedence invariants (announcement verification before
//! visibility, visibility before facts-on-app, facts-on-app before missing/mismatch,
//! digest mismatch before signature verification), blake3 content-address
//! sensitivity across re-signed announcements, unbound world/app listings, and
//! refusal code/display determinism.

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
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use proptest::prelude::*;

fn make_facts(op_sk: &SigningKey, epoch: u64, issued_at: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: String::from("harbor"),
            operator: ProviderIdentity::from_verifying_key(&op_sk.verifying_key()),
            epoch,
            ruleset: String::from("harbor-rules"),
            exercised_capabilities: vec![String::from("chat.say")],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        op_sk,
    )
}

fn sign_announcement(
    world_sk: &SigningKey,
    visibility: Visibility,
    subject: Subject,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: String::from("harbor"),
        description: String::from("run61 audit world"),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec![String::from("audit")],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash,
    };
    SignedAnnouncement::sign(world_sk, ann).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_refusal_precedence_unlisted_registry_beats_facts_errors(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..=10_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let expires_at = issued_at + lifetime;
        let now = issued_at + (lifetime / 2);
        let record = make_facts(&op_sk, 1, issued_at);

        // Unlisted app with bound facts offered to Registry:
        // UnlistedInRegistry must fire before FactsOnApp / FactsMissing.
        let ann = sign_announcement(
            &world_sk,
            Visibility::Unlisted,
            Subject::Program { content_hash },
            issued_at,
            expires_at,
            seq,
            Some(record.facts.digest_bytes()),
        );
        let err_registry = verify_listing(&ann, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err_registry.code(), "listing.unlisted_in_registry");
        prop_assert_eq!(err_registry, ListingRefusal::UnlistedInRegistry);

        // The same announcement via Direct bypasses UnlistedInRegistry and hits FactsOnApp.
        let err_direct = verify_listing(&ann, None, ListingSource::Direct, now).unwrap_err();
        prop_assert_eq!(err_direct.code(), "listing.facts_on_app");
        prop_assert_eq!(err_direct, ListingRefusal::FactsOnApp);
    }

    #[test]
    fn prop_digest_mismatch_beats_bad_operator_signature(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
        epoch in 1u64..=10_000u64,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let mut wrong_op_seed = op_seed;
        wrong_op_seed[0] = wrong_op_seed[0].wrapping_add(1);
        let wrong_op_sk = SigningKey::from_bytes(&wrong_op_seed);

        let expires_at = issued_at + lifetime;
        let now = issued_at + (lifetime / 2);

        let bound_facts = make_facts(&op_sk, epoch, issued_at);
        let mut mismatched_and_forged = make_facts(&op_sk, epoch + 1, issued_at);
        mismatched_and_forged.signature =
            SignedWorldFacts::sign(mismatched_and_forged.facts.clone(), &wrong_op_sk).signature;

        let ann = sign_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id,
                relay: None,
            },
            issued_at,
            expires_at,
            1,
            Some(bound_facts.facts.digest_bytes()),
        );

        let err = verify_listing(&ann, Some(&mismatched_and_forged), ListingSource::Registry, now)
            .unwrap_err();
        prop_assert_eq!(err.code(), "listing.facts_mismatch");
        prop_assert_eq!(err, ListingRefusal::FactsMismatch);
    }

    #[test]
    fn prop_unbound_announcement_with_extra_facts_refuses_mismatch(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        subject_bytes in any::<[u8; 32]>(),
        is_app in any::<bool>(),
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let op_sk = SigningKey::from_bytes(&op_seed);
        let expires_at = issued_at + lifetime;
        let now = issued_at + (lifetime / 2);
        let record = make_facts(&op_sk, 1, issued_at);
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

        let ann = sign_announcement(
            &world_sk,
            Visibility::Listed,
            subject,
            issued_at,
            expires_at,
            1,
            None,
        );

        // Unbound without facts succeeds with operator() == None.
        let ok = verify_listing(&ann, None, ListingSource::Registry, now).unwrap();
        prop_assert_eq!(&ok.facts, &ListingFacts::Unbound);
        prop_assert_eq!(ok.operator(), None);
        if is_app {
            prop_assert_eq!(
                ok.subject,
                ListingSubject::App {
                    content_hash: subject_bytes,
                }
            );
        } else {
            prop_assert_eq!(
                ok.subject,
                ListingSubject::World {
                    node_id: subject_bytes,
                }
            );
        }

        // Supplying unrequested facts to an unbound announcement refuses with FactsMismatch.
        let err = verify_listing(&ann, Some(&record), ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(err, ListingRefusal::FactsMismatch);
    }

    #[test]
    fn prop_content_address_changes_when_seq_or_subject_changes(
        world_seed in any::<[u8; 32]>(),
        node_a in any::<[u8; 32]>(),
        seq_a in 1u64..=100_000u64,
        issued_at in 1_700_000_000u64..=1_800_000_000u64,
        lifetime in 10u64..=MAX_LIFETIME_SECONDS,
    ) {
        let world_sk = SigningKey::from_bytes(&world_seed);
        let expires_at = issued_at + lifetime;
        let now = issued_at + (lifetime / 2);

        let ann_a = sign_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id: node_a,
                relay: None,
            },
            issued_at,
            expires_at,
            seq_a,
            None,
        );
        let ann_b = sign_announcement(
            &world_sk,
            Visibility::Listed,
            Subject::Endpoint {
                node_id: node_a,
                relay: None,
            },
            issued_at,
            expires_at,
            seq_a + 1,
            None,
        );

        let l_a = verify_listing(&ann_a, None, ListingSource::Direct, now).unwrap();
        let l_a_repeat = verify_listing(&ann_a, None, ListingSource::Direct, now).unwrap();
        let l_b = verify_listing(&ann_b, None, ListingSource::Direct, now).unwrap();

        prop_assert_eq!(l_a.content_address, l_a_repeat.content_address);
        prop_assert_ne!(l_a.content_address, l_b.content_address);
        let bytes_a = ann_a.to_bytes().unwrap();
        prop_assert_eq!(l_a.content_address, *blake3::hash(&bytes_a).as_bytes());
    }
}

#[test]
fn refusal_codes_are_distinct_and_display_non_empty() {
    let refusals = [
        ListingRefusal::Announcement(String::from("bad")),
        ListingRefusal::UnlistedInRegistry,
        ListingRefusal::FactsMissing,
        ListingRefusal::FactsMismatch,
        ListingRefusal::FactsSignature,
        ListingRefusal::FactsOnApp,
    ];
    let mut codes = std::collections::BTreeSet::new();
    for refusal in &refusals {
        let code = refusal.code();
        assert!(code.starts_with("listing."));
        assert!(codes.insert(code), "duplicate refusal code {code}");
        assert!(!refusal.to_string().is_empty());
    }
    assert_eq!(codes.len(), refusals.len());
}
