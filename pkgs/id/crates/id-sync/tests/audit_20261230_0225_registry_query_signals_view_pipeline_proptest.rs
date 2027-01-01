//! Property-based tests for `id-sync` attributed registry search, registry
//! signals (curators, tombstone history, republication continuity), and
//! registry view filtering/lookalikes (`registry_query`, `registry_signals`,
//! `registry_view`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use id_sync::registry_view::{
    RegistryFilter, SHORT_ID_CHARS, StandingView, normalized_name, query,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn sign_world(
    seed: u8,
    name: &str,
    description: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy,
            tags,
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn pubkey_for(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn attributed_search_shows_highest_seq_and_fresh_search_refuses_stale_lists(
        seq_low in 1u64..500,
        seq_delta in 1u64..500,
        lifetime in 600u64..7_200,
        occupancy in arb_occupancy(),
        world_name in "[A-Za-z][a-z0-9 ]{1,16}",
    ) {
        let seq_high = seq_low + seq_delta;
        let issued = BASE_NOW - 100;
        let expires = issued + lifetime;

        let mut reg_a = Registry::new(SigningKey::from_bytes(&[1u8; 32]), "policy-a").unwrap();
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[2u8; 32]), "policy-b").unwrap();
        let mut reg_stale = Registry::new(SigningKey::from_bytes(&[3u8; 32]), "policy-stale").unwrap();

        let ann_low = sign_world(11, &world_name, "alpha desc", vec!["coop".to_owned()], occupancy, seq_low, issued, expires);
        let ann_high = sign_world(11, &world_name, "alpha desc", vec!["coop".to_owned()], occupancy, seq_high, issued, expires);

        reg_a.include(ann_low.clone(), BASE_NOW - 50).unwrap();
        reg_b.include(ann_high, BASE_NOW - 40).unwrap();
        reg_stale.include(ann_low, issued).unwrap();

        let list_a = reg_a.publish(BASE_NOW - 10).unwrap();
        let list_b = reg_b.publish(BASE_NOW - 10).unwrap();
        // Publish stale list far in the past so copy_age > staleness_bound.
        let list_stale = reg_stale.publish(issued.saturating_sub(lifetime + 100)).unwrap();

        prop_assert_eq!(staleness_bound(&list_a.list), lifetime);
        prop_assert!(list_freshness(&list_a, BASE_NOW).is_ok());
        prop_assert!(list_freshness(&list_stale, BASE_NOW).is_err());

        let lists = vec![list_a, list_b, list_stale];
        let fresh = fresh_search(&lists, "", Some(occupancy), BASE_NOW);
        prop_assert_eq!(fresh.lists.len(), 2);
        prop_assert_eq!(fresh.refused.len(), 1);
        prop_assert_eq!(fresh.rows.len(), 1);

        let row = &fresh.rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_high);
        prop_assert_eq!(row.freshness(BASE_NOW).seq, seq_high);
        prop_assert_eq!(row.freshness(BASE_NOW).age, 100);
        prop_assert_eq!(row.listed_by(), vec![pubkey_for(1), pubkey_for(2)]);

        // Unfiltered attributed_search over the two fresh lists preserves registry order.
        let raw_rows = attributed_search(&lists[..2], "", None, BASE_NOW);
        prop_assert_eq!(raw_rows.len(), 1);
        prop_assert_eq!(raw_rows[0].attribution.len(), 2);
        prop_assert_eq!(raw_rows[0].attribution[0].0, pubkey_for(1));
        prop_assert_eq!(raw_rows[0].attribution[1].0, pubkey_for(2));
        prop_assert!(matches!(raw_rows[0].attribution[0].1, Standing::Listed { seq, .. } if seq == seq_low), "expected the asserted variant");
        prop_assert!(matches!(raw_rows[0].attribution[1].1, Standing::Listed { seq, .. } if seq == seq_high), "expected the asserted variant");
    }

    #[test]
    fn registry_signals_tracks_relist_contestation_and_continuity_span(
        seq1 in 1u64..100,
        seq_gap in 1u64..100,
        time_gap in 10u64..300,
    ) {
        let seq2 = seq1 + seq_gap;
        let t1 = BASE_NOW - 500;
        let t2 = t1 + time_gap;
        let wid = pubkey_for(21);

        let mut reg_a = Registry::new(SigningKey::from_bytes(&[4u8; 32]), "curated-a").unwrap();
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[5u8; 32]), "curated-b").unwrap();

        let ann1 = sign_world(21, "harbor", "desc", vec!["rpg".to_owned()], Occupancy::HasRoom, seq1, t1, BASE_NOW + 3_600);
        let ann2 = sign_world(21, "harbor", "desc", vec!["rpg".to_owned()], Occupancy::HasRoom, seq2, t2, BASE_NOW + 3_600);

        // Registry A: listed -> delisted -> relisted.
        reg_a.include(ann1.clone(), t1 + 1).unwrap();
        let snap_a1 = reg_a.publish(t1 + 2).unwrap();
        reg_a.delist(wid, "temporary maintenance", t1 + 5).unwrap();
        let snap_a2 = reg_a.publish(t1 + 6).unwrap();
        reg_a.include(ann2, t2 + 1).unwrap();
        let snap_a3 = reg_a.publish(t2 + 2).unwrap();

        // Registry B: listed -> delisted (creates contestation against A's latest snapshot).
        reg_b.include(ann1, t1 + 1).unwrap();
        let snap_b1 = reg_b.publish(t1 + 2).unwrap();
        reg_b.delist(wid, "policy mismatch", t2 + 3).unwrap();
        let snap_b2 = reg_b.publish(t2 + 4).unwrap();

        let snapshots = vec![snap_a1, snap_a2, snap_a3, snap_b1, snap_b2];
        let Ok(verified) = SignalLists::verified(&snapshots) else {
            return Err(TestCaseError::fail("valid signed snapshots must verify"));
        };

        let sig = verified.signals(&wid, BASE_NOW);
        prop_assert_eq!(sig.world_id, wid);
        prop_assert!(sig.contested);
        prop_assert_eq!(sig.curators.len(), 1);
        prop_assert_eq!(sig.curators[0].registry_key, pubkey_for(4));

        // Continuity chain has 2 distinct links in ascending seq with exact span.
        prop_assert_eq!(sig.continuity.links.len(), 2);
        prop_assert_eq!(sig.continuity.links[0].seq, seq1);
        prop_assert_eq!(sig.continuity.links[1].seq, seq2);
        prop_assert_eq!(sig.continuity.span_seconds(), time_gap);
        prop_assert!(sig.continuity.regressions.is_empty());
        prop_assert_eq!(sig.continuity.latest().map(|l| l.seq), Some(seq2));

        // Registry A history shows relisted() == true and current Listed.
        let Some(hist_a) = sig.history.iter().find(|h| h.registry_key == pubkey_for(4)) else {
            return Err(TestCaseError::fail("registry A history must be present"));
        };
        prop_assert!(hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected the asserted variant");

        // Registry B history shows relisted() == false and current Delisted.
        let Some(hist_b) = sig.history.iter().find(|h| h.registry_key == pubkey_for(5)) else {
            return Err(TestCaseError::fail("registry B history must be present"));
        };
        prop_assert!(!hist_b.relisted());
        prop_assert!(matches!(hist_b.current(), Some(HistoryState::Delisted { .. })), "expected the asserted variant");
    }

    #[test]
    fn registry_view_normalizes_names_detects_lookalikes_and_filters_conjunctively(
        word_a in "[A-Za-z]{2,8}",
        word_b in "[A-Za-z]{2,8}",
        tag in "[a-z]{3,8}",
        occupancy in arb_occupancy(),
    ) {
        let name_a = format!("  {word_a}   {word_b}  ");
        let name_b = format!("{} {}", word_a.to_uppercase(), word_b.to_lowercase());

        // Normalization is case/whitespace-invariant and idempotent.
        let norm_a = normalized_name(&name_a);
        let norm_b = normalized_name(&name_b);
        prop_assert_eq!(&norm_a, &norm_b);
        prop_assert_eq!(normalized_name(&norm_a), norm_a);

        // Two distinct worlds with colliding normalized names appear as lookalikes.
        let mut reg = Registry::new(SigningKey::from_bytes(&[6u8; 32]), "open-policy").unwrap();
        let w1 = sign_world(31, &name_a, "first world", vec![tag.clone()], occupancy, 1, BASE_NOW - 60, BASE_NOW + 3_600);
        let w2 = sign_world(32, &name_b, "second world", vec![tag.clone()], occupancy, 1, BASE_NOW - 60, BASE_NOW + 3_600);
        reg.include(w1, BASE_NOW - 30).unwrap();
        reg.include(w2, BASE_NOW - 20).unwrap();
        let list = reg.publish(BASE_NOW - 10).unwrap();

        let filter = RegistryFilter {
            q: word_a.to_lowercase(),
            tag: Some(tag.to_uppercase()),
            occupancy: Some(occupancy),
        };
        let view = query(&[list], &filter, BASE_NOW);
        prop_assert_eq!(view.rows.len(), 2);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());

        for row in &view.rows {
            prop_assert_eq!(row.world_id_short.len(), SHORT_ID_CHARS);
            prop_assert!(row.world_id.starts_with(&row.world_id_short));
            prop_assert_eq!(row.lookalikes.len(), 1);
            prop_assert_ne!(&row.lookalikes[0], &row.world_id);
            prop_assert_eq!(row.tag_hint.as_deref(), Some(tag.as_str()));
        }

        // StandingView conversion preserves Silent variant.
        prop_assert_eq!(StandingView::from(&Standing::Silent), StandingView::Silent);
    }
}
