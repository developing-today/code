//! Cross-module property-based tests for `registry`, `registry_query`,
//! `registry_view`, and `registry_signals`.
//!
//! Verifies CBOR & JSON round-trips, exact staleness-bound refusal boundaries,
//! 1-to-1 agreement between `registry_query::fresh_search` and `registry_view::query`,
//! `normalized_name` idempotence, and `SignalLists` curator/history/relist/contested/
//! continuity invariants across multi-snapshot signed registry lists.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{Standing, fresh_search, list_freshness, staleness_bound};
use id_sync::registry_signals::{HistoryState, SignalLists};
use id_sync::registry_view::{
    RegistryFilter, RegistryView, StandingView, normalized_name, query as view_query,
};
use proptest::prelude::*;

fn make_signed_announcement(
    seed: u8,
    name: String,
    description: String,
    tags: Vec<String>,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at + lifetime,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `SignedRegistryList::to_bytes` -> `from_bytes` -> `verify` round-trips losslessly,
    /// and `registry_query::fresh_search` agrees 1-to-1 with `registry_view::query` on
    /// served lists, refused lists, row counts, and `Standing` -> `StandingView` attribution.
    #[test]
    fn prop_signed_registry_list_cbor_roundtrip_and_query_view_agreement(
        name_a in "[A-Za-z0-9 ]{1,24}",
        name_b in "[A-Za-z0-9 ]{1,24}",
        desc_a in "[A-Za-z0-9 ]{0,40}",
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        filter_occ in prop::option::of(arb_occupancy()),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 60u64..86_400,
    ) {
        let now = issued_at + 10;
        let ann_a = make_signed_announcement(
            1,
            name_a,
            desc_a,
            vec!["alpha".to_string()],
            occ_a,
            issued_at,
            lifetime,
            1,
        );
        let ann_b = make_signed_announcement(
            2,
            name_b,
            "second world".to_string(),
            vec!["beta".to_string()],
            occ_b,
            issued_at,
            lifetime,
            1,
        );

        let mut reg1 = Registry::new(SigningKey::from_bytes(&[10; 32]), "open policy").unwrap();
        reg1.include(ann_a.clone(), now).unwrap();
        reg1.include(ann_b.clone(), now).unwrap();
        let list1 = reg1.publish(now).unwrap();

        // CBOR wire round-trip + signature verification.
        let encoded = list1.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&encoded).unwrap();
        prop_assert_eq!(&decoded, &list1);
        decoded.verify().unwrap();

        let lists = [decoded];
        let q_res = fresh_search(&lists, "", filter_occ, now);
        let filter = RegistryFilter {
            q: String::new(),
            tag: None,
            occupancy: filter_occ,
        };
        let v_res = view_query(&lists, &filter, now);

        prop_assert_eq!(q_res.lists.len(), v_res.lists.len());
        prop_assert_eq!(q_res.refused.len(), v_res.refused.len());
        prop_assert_eq!(q_res.rows.len(), v_res.rows.len());

        // Every attributed row's Standing maps identically to StandingView.
        for (q_row, v_row) in q_res.rows.iter().zip(v_res.rows.iter()) {
            prop_assert_eq!(q_row.attribution.len(), v_row.attribution.len());
            for ((_, q_st), v_attr) in q_row.attribution.iter().zip(v_row.attribution.iter()) {
                prop_assert_eq!(StandingView::from(q_st), v_attr.standing.clone());
                if let Standing::Listed { seq, .. } = q_st {
                    prop_assert_eq!(*seq, v_row.seq);
                }
            }
        }
    }

    /// Exact staleness boundary: `now == published_at + bound` is still fresh, while
    /// `now == published_at + bound + 1` is refused as `StaleList` by `list_freshness`,
    /// `fresh_search`, and `registry_view::query`.
    #[test]
    fn prop_staleness_boundary_exact_refusal(
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 60u64..86_400,
    ) {
        let ann = make_signed_announcement(
            3,
            "Boundary World".to_string(),
            "desc".to_string(),
            vec![],
            Occupancy::HasRoom,
            issued_at,
            lifetime,
            1,
        );
        let mut reg = Registry::new(SigningKey::from_bytes(&[11; 32]), "policy").unwrap();
        reg.include(ann, issued_at).unwrap();
        let list = reg.publish(issued_at).unwrap();

        let bound = staleness_bound(&list.list);
        prop_assert_eq!(bound, lifetime);

        let at_bound = issued_at + bound;
        let fresh = list_freshness(&list, at_bound).unwrap();
        prop_assert_eq!(fresh.copy_age, bound);

        let past_bound = at_bound + 1;
        let err = list_freshness(&list, past_bound).unwrap_err();
        prop_assert_eq!(err.bound, bound);
        prop_assert_eq!(err.list.copy_age, bound + 1);

        let lists = [list];
        let q_stale = fresh_search(&lists, "", None, past_bound);
        prop_assert!(q_stale.lists.is_empty());
        prop_assert_eq!(q_stale.refused.len(), 1);
        prop_assert!(q_stale.rows.is_empty());

        let v_stale = view_query(&lists, &RegistryFilter::default(), past_bound);
        prop_assert!(v_stale.lists.is_empty());
        prop_assert_eq!(v_stale.refused.len(), 1);
        prop_assert!(v_stale.rows.is_empty());
    }

    /// Multi-snapshot `SignalLists` invariants: curator inclusion reflects newest snapshot,
    /// `relisted()` detects `Delisted -> Listed` transitions, `contested` holds iff one
    /// registry delists while another lists live, and `continuity` tracks ascending `seq`
    /// and flags `issued_at` clock regressions.
    #[test]
    fn prop_signals_curators_history_relist_and_contested_invariants(
        base_t in 1_700_000_000u64..1_800_000_000,
        lifetime in 3_600u64..86_400,
        reason in "[a-z ]{1,32}",
    ) {
        let ann1 = make_signed_announcement(
            5,
            "Signal World".to_string(),
            "v1".to_string(),
            vec!["sig".to_string()],
            Occupancy::HasRoom,
            base_t,
            lifetime,
            1,
        );
        let world_id = ann1.announcement.world_id;
        // Seq 2 with an intentionally earlier issued_at to exercise regression tracking.
        let ann2_regressed = make_signed_announcement(
            5,
            "Signal World".to_string(),
            "v2".to_string(),
            vec!["sig".to_string()],
            Occupancy::HasRoom,
            base_t - 5,
            lifetime,
            2,
        );

        // Registry 1: list (seq 1) -> delist -> relist (seq 2).
        let mut r1 = Registry::new(SigningKey::from_bytes(&[21; 32]), "r1 policy").unwrap();
        r1.include(ann1.clone(), base_t).unwrap();
        let r1_s1 = r1.publish(base_t).unwrap();
        r1.delist(world_id, &reason, base_t + 10).unwrap();
        let r1_s2 = r1.publish(base_t + 10).unwrap();
        r1.include(ann2_regressed, base_t + 20).unwrap();
        let r1_s3 = r1.publish(base_t + 20).unwrap();

        // Registry 2: list -> delist (remains delisted, making the world contested).
        let mut r2 = Registry::new(SigningKey::from_bytes(&[22; 32]), "r2 policy").unwrap();
        r2.include(ann1, base_t).unwrap();
        let r2_s1 = r2.publish(base_t).unwrap();
        r2.delist(world_id, &reason, base_t + 15).unwrap();
        let r2_s2 = r2.publish(base_t + 15).unwrap();

        let snapshots = [r1_s1, r1_s2, r1_s3, r2_s1, r2_s2];
        let verified = SignalLists::verified(&snapshots).unwrap();
        let sig = verified.signals(&world_id, base_t + 30);

        prop_assert_eq!(sig.world_id, world_id);
        prop_assert_eq!(sig.curators.len(), 1);
        prop_assert_eq!(sig.curators[0].registry_key, r1.registry_key());
        prop_assert!(sig.contested);

        let r1_hist = sig
            .history
            .iter()
            .find(|h| h.registry_key == r1.registry_key())
            .unwrap();
        prop_assert!(r1_hist.relisted());
        prop_assert!(matches!(r1_hist.current(), Some(HistoryState::Listed { .. })), "expected Listed");

        let r2_hist = sig
            .history
            .iter()
            .find(|h| h.registry_key == r2.registry_key())
            .unwrap();
        prop_assert!(!r2_hist.relisted());
        prop_assert!(matches!(r2_hist.current(), Some(HistoryState::Delisted { .. })), "expected Delisted");

        prop_assert_eq!(sig.continuity.links.len(), 2);
        prop_assert_eq!(sig.continuity.links[0].seq, 1);
        prop_assert_eq!(sig.continuity.links[1].seq, 2);
        prop_assert_eq!(sig.continuity.regressions.clone(), vec![2]);
        prop_assert_eq!(sig.continuity.span_seconds(), 5);
    }

    /// `normalized_name` is idempotent and case/whitespace invariant, and `RegistryView`
    /// round-trips losslessly through `serde_json`.
    #[test]
    fn prop_normalized_name_idempotence_and_registry_view_json_roundtrip(
        words in prop::collection::vec("[A-Za-z0-9]{1,8}", 1..5),
        extra_spaces in 1usize..4,
    ) {
        let sep = " ".repeat(extra_spaces);
        let raw = format!("  {}  ", words.join(&sep));
        let norm1 = normalized_name(&raw);
        let norm2 = normalized_name(&norm1);
        prop_assert_eq!(&norm1, &norm2);
        prop_assert_eq!(&norm1, &normalized_name(&raw.to_uppercase()));

        let view = view_query(&[], &RegistryFilter::default(), 1_700_000_000);
        let json = serde_json::to_string(&view).unwrap();
        let decoded: RegistryView = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, view);
    }
}
