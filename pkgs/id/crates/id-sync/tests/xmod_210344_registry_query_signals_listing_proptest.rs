//! Cross-module property-based tests for `registry_query`, `registry_signals`, and `listing`.
//!
//! Producer batch `20261223-210344` (Rank #3, seed `a39750100ea9`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::registry::{RegistryEntry, RegistryList, SignedRegistryList};
use id_sync::registry_query::{attributed_search, fresh_search, list_freshness, staleness_bound};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn make_signed_announcement(
    sk: &SigningKey,
    node_id: [u8; 32],
    name: &str,
    visibility: Visibility,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "world description".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(sk, ann).expect("announcement signs")
}

fn sign_registry_list(reg_sk: &SigningKey, list: RegistryList) -> SignedRegistryList {
    let body = list.encode_body().expect("registry list encodes");
    let sig = reg_sk.sign(&body).to_bytes();
    let signed = SignedRegistryList {
        list,
        signature: sig,
    };
    signed.verify().expect("signed registry list verifies");
    signed
}

proptest! {
    #[test]
    fn listing_verify_enforces_visibility_and_subject_mapping(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9_-]{2,20}",
        issued_at in 1_000u64..100_000,
    ) {
        let sk = SigningKey::from_bytes(&world_seed);
        let listed = make_signed_announcement(
            &sk,
            node_id,
            &name,
            Visibility::Listed,
            Occupancy::HasRoom,
            issued_at,
            issued_at + 3600,
            1,
        );
        let ok = verify_listing(&listed, None, ListingSource::Registry, issued_at + 10)
            .expect("listed world verifies in registry");
        prop_assert_eq!(ok.world_id(), sk.verifying_key().to_bytes());
        prop_assert_eq!(ok.subject, ListingSubject::World { node_id });
        prop_assert_eq!(ok.facts, ListingFacts::Unbound);

        // Unlisted world is refused from Registry source, accepted from Direct source.
        let unlisted = make_signed_announcement(
            &sk,
            node_id,
            &name,
            Visibility::Unlisted,
            Occupancy::HasRoom,
            issued_at,
            issued_at + 3600,
            1,
        );
        prop_assert_eq!(
            verify_listing(&unlisted, None, ListingSource::Registry, issued_at + 10),
            Err(ListingRefusal::UnlistedInRegistry)
        );
        prop_assert!(verify_listing(&unlisted, None, ListingSource::Direct, issued_at + 10).is_ok());

        // App (Program) subject maps to ListingSubject::App.
        let app_ann = SignedAnnouncement::sign(
            &sk,
            Announcement {
                world_id: sk.verifying_key().to_bytes(),
                name,
                description: "app".to_owned(),
                subject: Subject::Program { content_hash },
                occupancy: Occupancy::HasRoom,
                tags: Vec::new(),
                visibility: Visibility::Listed,
                issued_at,
                expires_at: issued_at + 3600,
                seq: 1,
                facts_hash: None,
            },
        )
        .expect("app announcement signs");
        let app_listing = verify_listing(&app_ann, None, ListingSource::Registry, issued_at + 10)
            .expect("app listing verifies");
        prop_assert_eq!(app_listing.subject, ListingSubject::App { content_hash });
    }

    #[test]
    fn registry_query_fresh_search_and_staleness_bounds(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-z]{4,12}",
        published_at in 1_000u64..100_000,
    ) {
        let reg_sk = SigningKey::from_bytes(&reg_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let ann = make_signed_announcement(
            &world_sk,
            node_id,
            &name,
            Visibility::Listed,
            Occupancy::HasRoom,
            published_at,
            published_at + 7200,
            1,
        );

        let list = RegistryList {
            registry_key: reg_sk.verifying_key().to_bytes(),
            policy: "open".to_owned(),
            seq: 1,
            published_at,
            entries: vec![RegistryEntry {
                announcement: ann,
                included_at: published_at,
                registry_seq: 1,
            }],
            tombstones: Vec::new(),
        };
        let bound = staleness_bound(&list);
        prop_assert!(bound > 0);
        let signed = sign_registry_list(&reg_sk, list);

        // Fresh at published_at + 1.
        prop_assert!(list_freshness(&signed, published_at + 1).is_ok());
        let fresh_lists = [signed.clone()];
        let res_fresh = fresh_search(&fresh_lists, &name, Some(Occupancy::HasRoom), published_at + 1);
        prop_assert_eq!(res_fresh.lists.len(), 1);
        prop_assert!(res_fresh.refused.is_empty());
        prop_assert_eq!(res_fresh.rows.len(), 1);

        // Stale well past staleness_bound.
        let stale_now = published_at.saturating_add(bound).saturating_add(10);
        prop_assert!(list_freshness(&signed, stale_now).is_err());
        let stale_lists = [signed];
        let res_stale = fresh_search(&stale_lists, &name, None, stale_now);
        prop_assert!(res_stale.lists.is_empty());
        prop_assert_eq!(res_stale.refused.len(), 1);
        prop_assert!(res_stale.rows.is_empty());
    }

    #[test]
    fn registry_signals_curators_history_and_continuity_invariants(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        t0 in 10_000u64..100_000,
    ) {
        let reg_sk = SigningKey::from_bytes(&reg_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_id = world_sk.verifying_key().to_bytes();

        let ann = make_signed_announcement(
            &world_sk,
            node_id,
            "signal-world",
            Visibility::Listed,
            Occupancy::NearFull,
            t0,
            t0 + 7200,
            1,
        );
        let list = RegistryList {
            registry_key: reg_sk.verifying_key().to_bytes(),
            policy: "curated".to_owned(),
            seq: 1,
            published_at: t0,
            entries: vec![RegistryEntry {
                announcement: ann,
                included_at: t0,
                registry_seq: 1,
            }],
            tombstones: Vec::new(),
        };
        let signed = sign_registry_list(&reg_sk, list);
        let lists = vec![signed];

        let sl = SignalLists::verified(&lists).expect("signal lists verify");
        let curators = sl.curators(&world_id, t0 + 10);
        prop_assert_eq!(curators.len(), 1);

        let hist = sl.history(&world_id);
        prop_assert_eq!(hist.len(), 1);
        prop_assert!(!hist[0].relisted());
        prop_assert!(matches!(hist[0].current(), Some(HistoryState::Listed { .. })), "expected Included");

        let cont = sl.continuity(&world_id);
        prop_assert_eq!(cont.span_seconds(), 0);

        let sigs = sl.signals(&world_id, t0 + 10);
        prop_assert_eq!(sigs.curators.len(), 1);
    }

    #[test]
    fn listing_and_registry_query_end_to_end_consistency(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-z]{3,10}",
        now in 10_000u64..100_000,
    ) {
        let reg_sk = SigningKey::from_bytes(&reg_seed);
        let world_sk = SigningKey::from_bytes(&world_seed);
        let ann = make_signed_announcement(
            &world_sk,
            node_id,
            &name,
            Visibility::Listed,
            Occupancy::HasRoom,
            now - 10,
            now + 3600,
            1,
        );
        let list = RegistryList {
            registry_key: reg_sk.verifying_key().to_bytes(),
            policy: "open".to_owned(),
            seq: 1,
            published_at: now - 5,
            entries: vec![RegistryEntry {
                announcement: ann,
                included_at: now - 5,
                registry_seq: 1,
            }],
            tombstones: Vec::new(),
        };
        let signed = sign_registry_list(&reg_sk, list);
        let signed_arr = [signed];
        let rows = attributed_search(&signed_arr, &name, None, now);
        prop_assert_eq!(rows.len(), 1);

        let row = &rows[0];
        prop_assert_eq!(row.listed_by(), vec![reg_sk.verifying_key().to_bytes()]);
        let verified_listing = verify_listing(&row.shown.announcement, None, ListingSource::Registry, now)
            .expect("search row verifies as registry listing");
        prop_assert_eq!(verified_listing.world_id(), world_sk.verifying_key().to_bytes());
    }
}
