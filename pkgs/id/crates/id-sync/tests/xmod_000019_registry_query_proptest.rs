//! Property-based tests for attributed registry search and freshness
//! (`id_sync::registry_query`, Refs #10712).
//!
//! Covers union-by-highest-`seq` arbitration with per-registry attribution
//! order preservation, non-veto tombstones and `Standing::Silent`, expired
//! entry fallback, fixed `(name, world_id)` ordering independent of
//! freshness, saturating `RowFreshness` age, `staleness_bound` and
//! `list_freshness` boundaries, `fresh_search` stale-list exclusion, and
//! conjunctive text/occupancy filtering against the shown announcement.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    ListFreshness, RowFreshness, Standing, attributed_search, fresh_search, list_freshness,
    staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_registry(seed: u8) -> Option<Registry> {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), "curated worlds").ok()
}

fn make_world(
    seed: u8,
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> Option<SignedAnnouncement> {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &sk,
        Announcement {
            world_id: sk.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [8u8; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["discovery".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_highest_seq_wins_and_attribution_preserves_registry_order(
        seq1 in 1u64..10_000u64,
        seq2 in 1u64..10_000u64,
        inc_offset1 in 10u64..50u64,
        inc_offset2 in 10u64..50u64,
    ) {
        prop_assume!(seq1 != seq2);
        let (Some(mut r1), Some(mut r2)) = (make_registry(1), make_registry(2)) else {
            prop_assert!(false, "registry construction");
            return Ok(());
        };
        let (Some(w1), Some(w2)) = (
            make_world(11, "harbor", seq1, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
            make_world(11, "harbor", seq2, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
        ) else {
            prop_assert!(false, "world signing");
            return Ok(());
        };
        let t1 = BASE_NOW - inc_offset1;
        let t2 = BASE_NOW - inc_offset2;
        prop_assert!(r1.include(w1, t1).is_ok());
        prop_assert!(r2.include(w2, t2).is_ok());

        let (Ok(l1), Ok(l2)) = (r1.publish(BASE_NOW - 5), r2.publish(BASE_NOW - 5)) else {
            prop_assert!(false, "list publish");
            return Ok(());
        };
        let lists = [l1, l2];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq1.max(seq2));
        prop_assert_eq!(row.listed_by(), vec![key_bytes(1), key_bytes(2)]);
        prop_assert_eq!(row.attribution.len(), 2);
        prop_assert_eq!(row.attribution[0].0, key_bytes(1));
        prop_assert_eq!(row.attribution[1].0, key_bytes(2));
        prop_assert!(matches!(
            row.attribution[0].1,
            Standing::Listed { seq, included_at, .. } if seq == seq1 && included_at == t1
        ), "assertion failed");
        prop_assert!(matches!(
            row.attribution[1].1,
            Standing::Listed { seq, included_at, .. } if seq == seq2 && included_at == t2
        ), "assertion failed");
    }

    #[test]
    fn prop_tombstone_is_opinion_not_veto_and_absent_registry_is_silent(
        reason in "[a-z ]{3,20}",
        seq in 1u64..500u64,
    ) {
        let (Some(mut r1), Some(mut r2), Some(mut r3)) =
            (make_registry(1), make_registry(2), make_registry(3))
        else {
            prop_assert!(false, "registry construction");
            return Ok(());
        };
        let (Some(w1), Some(w2)) = (
            make_world(11, "harbor", seq, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
            make_world(11, "harbor", seq, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
        ) else {
            prop_assert!(false, "world signing");
            return Ok(());
        };
        prop_assert!(r1.include(w1, BASE_NOW - 50).is_ok());
        prop_assert!(r1.delist(key_bytes(11), &reason, BASE_NOW - 20).is_ok());
        prop_assert!(r2.include(w2, BASE_NOW - 40).is_ok());

        let (Ok(l1), Ok(l2), Ok(l3)) = (
            r1.publish(BASE_NOW - 10),
            r2.publish(BASE_NOW - 10),
            r3.publish(BASE_NOW - 10),
        ) else {
            prop_assert!(false, "publish");
            return Ok(());
        };

        let all = [l1.clone(), l2, l3.clone()];
        let rows = attributed_search(&all, "harbor", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert!(matches!(
            &row.attribution[0],
            (k, Standing::Delisted { reason: got, .. }) if *k == key_bytes(1) && got == &reason
        ), "assertion failed");
        prop_assert!(matches!(
            row.attribution[1],
            (k, Standing::Listed { seq: got, .. }) if k == key_bytes(2) && got == seq
        ), "assertion failed");
        prop_assert_eq!(&row.attribution[2], &(key_bytes(3), Standing::Silent));
        prop_assert_eq!(row.listed_by(), vec![key_bytes(2)]);

        // Without any live lister, no row is returned.
        let no_live = [l1, l3];
        prop_assert!(attributed_search(&no_live, "harbor", None, BASE_NOW).is_empty());
    }

    #[test]
    fn prop_expired_higher_seq_falls_back_to_live_copy_and_leaves_expired_registry_silent(
        seq_low in 1u64..100u64,
        seq_delta in 1u64..100u64,
        short_ttl in 60u64..500u64,
        extra_ttl in 60u64..1_000u64,
    ) {
        let seq_high = seq_low + seq_delta;
        let long_ttl = short_ttl + extra_ttl;
        let (Some(mut r1), Some(mut r2)) = (make_registry(1), make_registry(2)) else {
            prop_assert!(false, "registry construction");
            return Ok(());
        };
        let (Some(w_long), Some(w_short)) = (
            make_world(11, "harbor", seq_low, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + long_ttl),
            make_world(11, "harbor", seq_high, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + short_ttl),
        ) else {
            prop_assert!(false, "world signing");
            return Ok(());
        };
        prop_assert!(r1.include(w_long, BASE_NOW - 50).is_ok());
        prop_assert!(r2.include(w_short, BASE_NOW - 40).is_ok());

        let (Ok(l1), Ok(l2)) = (r1.publish(BASE_NOW - 10), r2.publish(BASE_NOW - 10)) else {
            prop_assert!(false, "publish");
            return Ok(());
        };
        let lists = [l1, l2];

        let before = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(before.len(), 1);
        prop_assert_eq!(before[0].shown.announcement.announcement.seq, seq_high);

        let mid = attributed_search(&lists, "", None, BASE_NOW + short_ttl);
        prop_assert_eq!(mid.len(), 1);
        prop_assert_eq!(mid[0].shown.announcement.announcement.seq, seq_low);
        prop_assert_eq!(&mid[0].attribution[1], &(key_bytes(2), Standing::Silent));
        prop_assert_eq!(mid[0].listed_by(), vec![key_bytes(1)]);

        prop_assert!(attributed_search(&lists, "", None, BASE_NOW + long_ttl).is_empty());
    }

    #[test]
    fn prop_ordering_is_by_name_then_world_id_independent_of_freshness(
        names in prop::collection::vec("[a-z]{3,8}", 3..=5),
        seqs in prop::collection::vec(1u64..1_000u64, 5),
        ages in prop::collection::vec(1u64..5_000u64, 5),
    ) {
        let Some(mut reg) = make_registry(1) else {
            prop_assert!(false, "registry");
            return Ok(());
        };
        let mut expected_keys = Vec::new();
        for (idx, name) in names.iter().enumerate() {
            let seed = 20u8 + (idx as u8);
            let issued_at = BASE_NOW - ages[idx];
            let Some(w) = make_world(
                seed,
                name,
                seqs[idx],
                Occupancy::HasRoom,
                issued_at,
                BASE_NOW + 3_600,
            ) else {
                prop_assert!(false, "world signing");
                return Ok(());
            };
            prop_assert!(reg.include(w, BASE_NOW - 10).is_ok());
            expected_keys.push((name.clone(), key_bytes(seed)));
        }
        expected_keys.sort();

        let Ok(list) = reg.publish(BASE_NOW - 5) else {
            prop_assert!(false, "publish");
            return Ok(());
        };
        let lists = [list];
        let attr_rows = attributed_search(&lists, "", None, BASE_NOW);
        let fresh = fresh_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(&fresh.rows, &attr_rows);

        let actual_keys: Vec<(String, [u8; 32])> = attr_rows
            .iter()
            .map(|r| {
                (
                    r.shown.announcement.announcement.name.clone(),
                    r.shown.announcement.announcement.world_id,
                )
            })
            .collect();
        prop_assert_eq!(actual_keys, expected_keys);
    }

    #[test]
    fn prop_row_freshness_saturates_age_at_zero(
        seq in 1u64..10_000u64,
        issued_back in 1u64..5_000u64,
        query_time in (BASE_NOW - 10_000)..(BASE_NOW + 10_000),
    ) {
        let issued_at = BASE_NOW - issued_back;
        let Some(mut reg) = make_registry(1) else {
            prop_assert!(false, "registry");
            return Ok(());
        };
        let Some(w) = make_world(11, "harbor", seq, Occupancy::HasRoom, issued_at, BASE_NOW + 3_600) else {
            prop_assert!(false, "world");
            return Ok(());
        };
        prop_assert!(reg.include(w, BASE_NOW - 5).is_ok());
        let Ok(list) = reg.publish(BASE_NOW - 1) else {
            prop_assert!(false, "publish");
            return Ok(());
        };
        let lists = [list];
        let rows = attributed_search(&lists, "", None, BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(
            rows[0].freshness(query_time),
            RowFreshness {
                seq,
                issued_at,
                age: query_time.saturating_sub(issued_at),
            }
        );
    }

    #[test]
    fn prop_staleness_bound_and_list_freshness_enforce_max_entry_lifetime(
        lt1 in 120u64..1_000u64,
        lt2 in 120u64..1_000u64,
        extra_past in 1u64..500u64,
    ) {
        let Some(mut reg) = make_registry(1) else {
            prop_assert!(false, "registry");
            return Ok(());
        };
        let (Some(w1), Some(w2)) = (
            make_world(11, "alpha", 1, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW - 60 + lt1),
            make_world(12, "beta", 1, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW - 60 + lt2),
        ) else {
            prop_assert!(false, "worlds");
            return Ok(());
        };
        prop_assert!(reg.include(w1, BASE_NOW - 50).is_ok());
        prop_assert!(reg.include(w2, BASE_NOW - 40).is_ok());
        let published_at = BASE_NOW - 10;
        let Ok(list) = reg.publish(published_at) else {
            prop_assert!(false, "publish");
            return Ok(());
        };

        let expected_bound = lt1.max(lt2);
        prop_assert_eq!(staleness_bound(&list.list), expected_bound);

        // Before published_at: copy_age saturates at 0 and list is fresh.
        prop_assert_eq!(
            list_freshness(&list, published_at - 5),
            Ok(ListFreshness {
                registry_key: key_bytes(1),
                seq: list.list.seq,
                published_at,
                copy_age: 0,
            })
        );
        // At exact bound: still fresh.
        prop_assert!(list_freshness(&list, published_at + expected_bound).is_ok());
        // Past bound: refused with StaleList carrying bound and non-empty Display.
        let past_now = published_at + expected_bound + extra_past;
        let Err(stale) = list_freshness(&list, past_now) else {
            prop_assert!(false, "past bound must be refused");
            return Ok(());
        };
        prop_assert_eq!(stale.bound, expected_bound);
        prop_assert_eq!(stale.list.copy_age, expected_bound + extra_past);
        prop_assert!(stale.to_string().contains("stale copy"));
    }

    #[test]
    fn prop_fresh_search_drops_stale_list_and_keeps_fresh_list(
        short_lt in 120u64..400u64,
        extra_lt in 120u64..1_000u64,
    ) {
        let long_lt = short_lt + extra_lt;
        let (Some(mut r1), Some(mut r2)) = (make_registry(1), make_registry(2)) else {
            prop_assert!(false, "registries");
            return Ok(());
        };
        let (Some(w1), Some(w2)) = (
            make_world(11, "harbor", 1, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW - 60 + short_lt),
            make_world(11, "harbor", 2, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW - 60 + long_lt),
        ) else {
            prop_assert!(false, "worlds");
            return Ok(());
        };
        prop_assert!(r1.include(w1, BASE_NOW - 50).is_ok());
        prop_assert!(r2.include(w2, BASE_NOW - 40).is_ok());
        let published_at = BASE_NOW - 10;
        let (Ok(l1), Ok(l2)) = (r1.publish(published_at), r2.publish(published_at)) else {
            prop_assert!(false, "publish");
            return Ok(());
        };

        let lists = [l1, l2];
        let check_now = published_at + short_lt + 1;
        let res = fresh_search(&lists, "harbor", None, check_now);
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.lists[0].registry_key, key_bytes(2));
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert_eq!(res.refused[0].list.registry_key, key_bytes(1));
        prop_assert_eq!(res.rows.len(), 1);
        prop_assert_eq!(res.rows[0].attribution.len(), 1);
        prop_assert_eq!(res.rows[0].attribution[0].0, key_bytes(2));
    }

    #[test]
    fn prop_filters_match_shown_announcement_only(
        old_name in "[a-m]{4,8}",
        new_name in "[n-z]{4,8}",
    ) {
        let (Some(mut r1), Some(mut r2)) = (make_registry(1), make_registry(2)) else {
            prop_assert!(false, "registries");
            return Ok(());
        };
        let (Some(w_old), Some(w_new)) = (
            make_world(11, &old_name, 1, Occupancy::Full, BASE_NOW - 60, BASE_NOW + 3_600),
            make_world(11, &new_name, 2, Occupancy::HasRoom, BASE_NOW - 60, BASE_NOW + 3_600),
        ) else {
            prop_assert!(false, "worlds");
            return Ok(());
        };
        prop_assert!(r1.include(w_old, BASE_NOW - 50).is_ok());
        prop_assert!(r2.include(w_new, BASE_NOW - 40).is_ok());
        let (Ok(l1), Ok(l2)) = (r1.publish(BASE_NOW - 10), r2.publish(BASE_NOW - 10)) else {
            prop_assert!(false, "publish");
            return Ok(());
        };
        let lists = [l1, l2];

        prop_assert!(attributed_search(&lists, &old_name, None, BASE_NOW).is_empty());
        prop_assert!(attributed_search(&lists, "", Some(Occupancy::Full), BASE_NOW).is_empty());

        let upper_padded = format!("  {}  ", new_name.to_uppercase());
        let matched = attributed_search(&lists, &upper_padded, Some(Occupancy::HasRoom), BASE_NOW);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0].shown.announcement.announcement.name.as_str(), new_name.as_str());
    }
}

#[test]
fn empty_list_staleness_bound_defaults_to_max_lifetime_seconds() {
    let Some(mut reg) = make_registry(9) else {
        assert!(false, "registry");
        return;
    };
    let Ok(list) = reg.publish(BASE_NOW) else {
        assert!(false, "publish");
        return;
    };
    assert_eq!(staleness_bound(&list.list), MAX_LIFETIME_SECONDS);
    assert!(list_freshness(&list, BASE_NOW + MAX_LIFETIME_SECONDS).is_ok());
    assert!(list_freshness(&list, BASE_NOW + MAX_LIFETIME_SECONDS + 1).is_err());
}
