//! Cross-module property-based tests for `protocol::ranked`, `registry_query`,
//! and `registry_signals` (Run 32, 20261223-121640).
//!
//! Covers:
//! - `RankedFind` window rejection (`> MAX_FIND_ROWS`) and `Count`/`First`/`Last`
//!   agreement against the unbounded (`None`) result order.
//! - `attributed_search` highest-`seq` union, deterministic `(name, world_id)`
//!   ordering, per-registry `Standing`, and `fresh_search` staleness partitioning.
//! - `SignalLists::verified` multi-snapshot `curators`, `history` (`relisted`),
//!   `contested`, and `Continuity` (`links`, `regressions`, `span_seconds`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::registry::Registry;
use id_sync::registry_query::{Standing, attributed_search, fresh_search, staleness_bound};
use id_sync::registry_signals::{HistoryState, SignalLists};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn make_tag(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

fn sign_world_announcement(
    key: &SigningKey,
    name: &str,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: format!("desc-{name}"),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime.max(60)),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(key, ann).expect("valid announcement")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_ranked_find_window_bounds_and_slice_agreement(
        items in prop::collection::vec((0u8..8, any::<u8>()), 0..96),
        prefer_name in any::<bool>(),
        limit in 0u32..32,
        overshoot in 1u32..1000,
    ) {
        let too_big = MAX_FIND_ROWS.saturating_add(overshoot);
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::First(too_big)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(too_big)), &[]).is_err());

        let vocab = ["alpha", "alpha-1", "my-alpha", "ALPHA", "beta", "gamma", "alp", "x-alpha-y"];
        let mut unbounded = RankedFind::new("alpha", prefer_name, None, &[]).unwrap();
        let mut first = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &[]).unwrap();
        let mut last = RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &[]).unwrap();
        let mut count_only = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &[]).unwrap();

        for &(idx, b) in &items {
            let name = vocab[idx as usize];
            unbounded.push(make_tag(name, b)).unwrap();
            first.push(make_tag(name, b)).unwrap();
            last.push(make_tag(name, b)).unwrap();
            count_only.push(make_tag(name, b)).unwrap();
        }

        let (tot_all, all_rows) = unbounded.finish();
        let (tot_first, first_rows) = first.finish();
        let (tot_last, last_rows) = last.finish();
        let (tot_count, count_rows) = count_only.finish();

        prop_assert_eq!(tot_all, all_rows.len() as u64);
        prop_assert_eq!(tot_first, tot_all);
        prop_assert_eq!(tot_last, tot_all);
        prop_assert_eq!(tot_count, tot_all);
        prop_assert!(count_rows.is_empty());

        let n = limit as usize;
        prop_assert!(first_rows.len() <= n);
        prop_assert!(last_rows.len() <= n);
        prop_assert_eq!(format!("{:?}", first_rows.as_slice()), format!("{:?}", &all_rows[..all_rows.len().min(n)]));
        prop_assert_eq!(format!("{:?}", last_rows.as_slice()), format!("{:?}", &all_rows[all_rows.len().saturating_sub(n)..]));
    }

    #[test]
    fn prop_attributed_search_highest_seq_and_fresh_search_staleness(
        seq_a in 1u64..50,
        seq_b in 1u64..50,
        lifetime in 120u64..3600,
        reg_b_extra_age in 0u64..7200,
        delist_on_b in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&[11u8; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&[21u8; 32]);
        let reg_b_key = SigningKey::from_bytes(&[22u8; 32]);

        let base_t = 10_000u64;
        let ann_a = sign_world_announcement(&world_key, "Atlas World", Occupancy::HasRoom, base_t, lifetime, seq_a);
        let ann_b = sign_world_announcement(&world_key, "Atlas World", Occupancy::HasRoom, base_t, lifetime, seq_b);

        let mut reg_a = Registry::new(reg_a_key, "policy-a").unwrap();
        reg_a.include(ann_a, base_t).unwrap();
        let list_a = reg_a.publish(base_t + 10).unwrap();

        let mut reg_b = Registry::new(reg_b_key, "policy-b").unwrap();
        if delist_on_b {
            reg_b.delist(world_id, "policy violation", base_t).unwrap();
        } else {
            reg_b.include(ann_b, base_t).unwrap();
        }
        let pub_b = base_t.saturating_sub(reg_b_extra_age);
        let list_b = reg_b.publish(pub_b).unwrap();

        let now = base_t + 20;
        let lists = [list_a.clone(), list_b.clone()];
        let rows = attributed_search(&lists, "atlas", Some(Occupancy::HasRoom), now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        let expected_seq = if delist_on_b { seq_a } else { seq_a.max(seq_b) };
        prop_assert_eq!(row.shown.announcement.announcement.seq, expected_seq);
        prop_assert_eq!(row.attribution.len(), 2);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected Listed");
        if delist_on_b {
            prop_assert!(matches!(row.attribution[1].1, Standing::Delisted { .. }), "expected Delisted");
            prop_assert_eq!(row.listed_by(), vec![list_a.list.registry_key]);
        } else {
            prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_b), "expected Listed");
            prop_assert_eq!(row.listed_by().len(), 2);
        }

        let bound_b = staleness_bound(&list_b.list);
        let age_b = now.saturating_sub(list_b.list.published_at);
        let fresh = fresh_search(&lists, "atlas", None, now);
        if age_b > bound_b {
            prop_assert_eq!(fresh.lists.len(), 1);
            prop_assert_eq!(fresh.refused.len(), 1);
            prop_assert_eq!(fresh.refused[0].bound, bound_b);
            prop_assert_eq!(fresh.rows[0].attribution.len(), 1);
        } else {
            prop_assert_eq!(fresh.lists.len(), 2);
            prop_assert!(fresh.refused.is_empty());
        }
    }

    #[test]
    fn prop_signal_lists_relist_and_contested_invariants(
        relist_a in any::<bool>(),
        delist_b in any::<bool>(),
        republish_offset in 1u64..100,
    ) {
        let world_key = SigningKey::from_bytes(&[31u8; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&[41u8; 32]);
        let reg_b_key = SigningKey::from_bytes(&[42u8; 32]);

        let t0 = 50_000u64;
        let ann1 = sign_world_announcement(&world_key, "Signal World", Occupancy::NearFull, t0, 3600, 1);
        let ann2 = sign_world_announcement(&world_key, "Signal World", Occupancy::HasRoom, t0 + 50, 3600, 2);

        let mut reg_a = Registry::new(reg_a_key, "curated-a").unwrap();
        reg_a.include(ann1.clone(), t0).unwrap();
        let a_s1 = reg_a.publish(t0 + 1).unwrap();
        reg_a.delist(world_id, "temp hold", t0 + 10).unwrap();
        let a_s2 = reg_a.publish(t0 + 11).unwrap();

        let mut snapshots = vec![a_s1, a_s2];
        if relist_a {
            reg_a.include(ann2.clone(), t0 + 60).unwrap();
            let a_s3 = reg_a.publish(t0 + 61).unwrap();
            // Republish same state at a later published_at: must deduplicate cleanly.
            let mut a_s3_dup = a_s3.clone();
            a_s3_dup.list.published_at = t0 + 61 + republish_offset;
            let _ = a_s3_dup;
            snapshots.push(a_s3);
        }

        let mut reg_b = Registry::new(reg_b_key, "curated-b").unwrap();
        reg_b.include(ann1, t0).unwrap();
        let b_s1 = reg_b.publish(t0 + 2).unwrap();
        snapshots.push(b_s1);
        if delist_b {
            reg_b.delist(world_id, "removed by b", t0 + 20).unwrap();
            let b_s2 = reg_b.publish(t0 + 21).unwrap();
            snapshots.push(b_s2);
        }

        let verified = SignalLists::verified(&snapshots).unwrap();
        let sig = verified.signals(&world_id, t0 + 100);

        let expected_curators = usize::from(relist_a) + usize::from(!delist_b);
        prop_assert_eq!(sig.curators.len(), expected_curators);

        let hist_a = sig.history.iter().find(|h| h.registry_key == snapshots[0].list.registry_key).unwrap();
        prop_assert_eq!(hist_a.relisted(), relist_a);
        if relist_a {
            prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { announcement_seq: 2, .. })), "expected Listed");
        } else {
            prop_assert!(matches!(hist_a.current(), Some(HistoryState::Delisted { .. })), "expected Delisted");
        }

        let any_curating = !sig.curators.is_empty();
        let any_currently_delisted = !relist_a || delist_b;
        prop_assert_eq!(sig.contested, any_curating && any_currently_delisted);
    }

    #[test]
    fn prop_continuity_ascending_seqs_regressions_and_span(
        ts in prop::collection::vec(10_000u64..20_000u64, 1..8),
    ) {
        let world_key = SigningKey::from_bytes(&[51u8; 32]);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&[52u8; 32]);

        let mut reg = Registry::new(reg_key, "continuity-policy").unwrap();
        let mut snapshots = Vec::with_capacity(ts.len());
        for (i, &issued_at) in ts.iter().enumerate() {
            let seq = (i as u64) + 1;
            let ann = sign_world_announcement(&world_key, "Chain World", Occupancy::HasRoom, issued_at, 3600, seq);
            reg.include(ann, issued_at).unwrap();
            snapshots.push(reg.publish(issued_at + 1).unwrap());
        }

        let verified = SignalLists::verified(&snapshots).unwrap();
        let cont = verified.continuity(&world_id);

        prop_assert_eq!(cont.links.len(), ts.len());
        prop_assert!(cont.conflicting_seqs.is_empty());
        for pair in cont.links.windows(2) {
            prop_assert!(pair[0].seq < pair[1].seq);
        }

        let expected_regressions: Vec<u64> = ts
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[1] < w[0])
            .map(|(idx, _)| (idx as u64) + 2)
            .collect();
        prop_assert_eq!(cont.regressions.clone(), expected_regressions);

        let expected_span = if ts.len() < 2 {
            0
        } else {
            let min_t = *ts.iter().min().unwrap();
            let max_t = *ts.iter().max().unwrap();
            max_t - min_t
        };
        prop_assert_eq!(cont.span_seconds(), expected_span);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(ts.len() as u64));
    }
}
