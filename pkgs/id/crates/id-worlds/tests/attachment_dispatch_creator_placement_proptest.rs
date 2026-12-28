//! Property-based tests for `attachment_dispatch` and `creator_placement` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::creator_placement::{
    CONTINUITY_WINDOW_DAYS, DAY_MS, ListingFacts, PlacementSignals, RECENCY_FRESH_DAYS,
    RECENCY_RECENT_DAYS, Recency, SignalKind, compute_signals, transparency_completeness,
    update_recency, verify_served,
};
use id_worlds::program_bundle::ProgramIdentity;
use proptest::prelude::*;

const BASE_NOW_MS: u64 = 1_800_000_000_000;

fn cap_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn make_identity(name: &str, version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: "aa".repeat(32),
        name: name.to_owned(),
        version,
        content_hash: "bb".repeat(32),
    }
}

fn make_dispatch(entity_id: &str) -> AttachmentDispatch {
    let mut attach_capable = BTreeMap::new();
    attach_capable.insert("genre".to_owned(), cap_set(&["author-a"]));
    let mut dispatch = AttachmentDispatch::new(
        cap_set(&["chat.say", "records.read", "audio.play"]),
        attach_capable,
    );
    dispatch.register_entity(EntityRecord {
        entity_id: entity_id.to_owned(),
        class: "genre".to_owned(),
        owner: "owner-1".to_owned(),
        held_caps: cap_set(&["chat.say", "records.read", "audio.play"]),
    });
    dispatch
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_staged_attach_invisible_until_tick_and_in_flight_snapshot_isolated(
        entity_id in "[a-z]{3,10}-[0-9]{1,3}",
        library_id in "lib-[a-z0-9]{3,10}",
        major in 0u64..=10,
        minor in 0u64..=20,
        patch in 0u64..=20,
        req_caps in prop::collection::btree_set(
            prop::sample::select(vec![
                "chat.say".to_owned(),
                "records.read".to_owned(),
                "audio.play".to_owned(),
            ]),
            0..=3,
        ),
    ) {
        let mut dispatch = make_dispatch(&entity_id);
        let ver_str = format!("{major}.{minor}.{patch}");
        let version = LibraryVersion::parse(&ver_str).expect("valid semver");

        dispatch
            .attach(
                "owner-1",
                &entity_id,
                LibraryOffer {
                    library_id: library_id.clone(),
                    version: version.clone(),
                    requirements: req_caps,
                    declares_migration: false,
                },
            )
            .expect("valid attach stages");

        // Before tick boundary: staged attach must remain invisible.
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        let refusal = dispatch
            .resolve_invocation(&entity_id, &library_id)
            .expect_err("staged attach cannot dispatch before begin_tick");
        prop_assert_eq!(
            &refusal,
            &InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            }
        );
        prop_assert!(refusal.to_string().contains(&library_id));
        prop_assert!(refusal.to_string().contains(&entity_id));

        // After tick boundary: attachment resolves and carries exact version.
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        let active = dispatch
            .resolve_invocation(&entity_id, &library_id)
            .expect("active attachment resolves after begin_tick");
        prop_assert_eq!(&active.version, &version);

        // Snapshot isolation across detach + next tick.
        let in_flight = dispatch.snapshot().clone();
        dispatch
            .detach("owner-1", &entity_id, &library_id)
            .expect("detach stages");
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));

        dispatch.begin_tick();
        prop_assert!(in_flight.is_attached(&entity_id, &library_id));
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id,
                library_id,
            })
        );
    }

    #[test]
    fn prop_attach_above_ceiling_refused_and_never_visible(
        entity_id in "[a-z]{3,8}-[0-9]{1,2}",
        library_id in "lib-[a-z0-9]{3,8}",
    ) {
        let mut dispatch = make_dispatch(&entity_id);
        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version: LibraryVersion::parse("1.0.0").expect("semver"),
            requirements: cap_set(&["net.raw_socket"]),
            declares_migration: false,
        };
        prop_assert!(dispatch.attach("owner-1", &entity_id, offer).is_err());
        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());
    }

    #[test]
    fn prop_compute_signals_permutation_and_review_invariance(
        first_listed_days_ago in 0u64..=90,
        pub_days_ago in prop::collection::vec(0u64..=90, 0..=12),
        worlds in prop::collection::vec(
            prop::sample::select(vec!["w1".to_owned(), "w2".to_owned(), "w3".to_owned()]),
            0..=4,
        ),
        transparency_worlds in prop::collection::vec(
            prop::sample::select(vec!["w1".to_owned(), "w2".to_owned(), "w3".to_owned()]),
            0..=4,
        ),
    ) {
        let times: Vec<u64> = pub_days_ago
            .iter()
            .map(|&d| BASE_NOW_MS.saturating_sub(d.saturating_mul(DAY_MS)))
            .collect();
        let mut reversed_times = times.clone();
        reversed_times.reverse();

        let facts = ListingFacts {
            identity: make_identity("quiz", 1),
            first_listed_at_ms: BASE_NOW_MS
                .saturating_sub(first_listed_days_ago.saturating_mul(DAY_MS)),
            publication_times_ms: times,
            worlds,
            transparency_worlds,
            under_review: false,
        };
        let mut facts_rev = facts.clone();
        facts_rev.publication_times_ms = reversed_times;
        let mut facts_review = facts.clone();
        facts_review.under_review = true;

        let sig = compute_signals(&facts, BASE_NOW_MS);
        prop_assert_eq!(sig, compute_signals(&facts_rev, BASE_NOW_MS));
        prop_assert_eq!(sig, compute_signals(&facts_review, BASE_NOW_MS));
        prop_assert_eq!(sig.continuity.window_days, CONTINUITY_WINDOW_DAYS);
        prop_assert_eq!(verify_served(&sig, &facts, BASE_NOW_MS), Ok(()));

        let encoded = serde_json::to_string(&sig).expect("serialize signals");
        let decoded: PlacementSignals = serde_json::from_str(&encoded).expect("deserialize signals");
        prop_assert_eq!(decoded, sig);
    }

    #[test]
    fn prop_verify_served_detects_exact_mismatched_signal_subset(
        mask in 1u8..=7,
    ) {
        let facts = ListingFacts {
            identity: make_identity("arcade", 3),
            first_listed_at_ms: BASE_NOW_MS - 40 * DAY_MS,
            publication_times_ms: vec![
                BASE_NOW_MS - 25 * DAY_MS,
                BASE_NOW_MS - 18 * DAY_MS,
                BASE_NOW_MS - 11 * DAY_MS,
                BASE_NOW_MS - 4 * DAY_MS,
            ],
            worlds: vec!["w1".to_owned()],
            transparency_worlds: vec!["w1".to_owned()],
            under_review: false,
        };
        let truthful = compute_signals(&facts, BASE_NOW_MS);
        let mut served = truthful;
        let mut expected = Vec::new();

        if (mask & 1) != 0 {
            served.continuity.continuous = !served.continuity.continuous;
            expected.push(SignalKind::Continuity);
        }
        if (mask & 2) != 0 {
            served.update_recency.recency = match served.update_recency.recency {
                Recency::Fresh => Recency::Stale,
                Recency::Recent | Recency::Stale => Recency::Fresh,
            };
            expected.push(SignalKind::UpdateRecency);
        }
        if (mask & 4) != 0 {
            served.transparency.complete = !served.transparency.complete;
            expected.push(SignalKind::Transparency);
        }

        let err = verify_served(&served, &facts, BASE_NOW_MS).expect_err("tampered signal detected");
        prop_assert_eq!(err.mismatched, expected);
        prop_assert_eq!(err.served, served);
        prop_assert_eq!(err.recomputed, truthful);
    }

    #[test]
    fn prop_recency_thresholds_and_vacuous_transparency(
        age in 0u64..=60,
    ) {
        let facts = ListingFacts {
            identity: make_identity("recency-check", 1),
            first_listed_at_ms: BASE_NOW_MS - 90 * DAY_MS,
            publication_times_ms: vec![BASE_NOW_MS - age * DAY_MS],
            worlds: Vec::new(),
            transparency_worlds: Vec::new(),
            under_review: false,
        };
        let rec = update_recency(&facts, BASE_NOW_MS);
        prop_assert_eq!(rec.age_days, Some(age));
        let expected_class = if age <= RECENCY_FRESH_DAYS {
            Recency::Fresh
        } else if age <= RECENCY_RECENT_DAYS {
            Recency::Recent
        } else {
            Recency::Stale
        };
        prop_assert_eq!(rec.recency, expected_class);

        let trans = transparency_completeness(&facts);
        prop_assert_eq!(trans.worlds, 0);
        prop_assert_eq!(trans.logged_worlds, 0);
        prop_assert!(trans.complete);
    }
}
