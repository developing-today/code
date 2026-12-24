//! Cross-module property-based integration tests for `registry_signals`,
//! `registry_query`, and `log_sync` (Run 23).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally};
use id_sync::registry::Registry;
use id_sync::registry_query::{fresh_search, list_freshness, staleness_bound};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn make_signed_announcement(
    world_seed: u8,
    name: &str,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: "cross-module audit world".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap()
}

proptest! {
    #[test]
    fn registry_signals_relisted_history_and_continuity_span(
        reg_seed in 1u8..=200,
        world_seed in 201u8..=250,
        base_ts in 1_700_000_000u64..1_800_000_000u64,
        gap in 60u64..7_200u64,
    ) {
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);
        let mut reg = Registry::new(reg_key, "open community policy").unwrap();

        let ann1 = make_signed_announcement(world_seed, "World Alpha", 1, base_ts, 86_400);
        let world_id = ann1.announcement.world_id;
        reg.include(ann1, base_ts).unwrap();
        let snap1 = reg.publish(base_ts + 1).unwrap();

        reg.delist(world_id, "temporary hold", base_ts + 10).unwrap();
        let snap2 = reg.publish(base_ts + 11).unwrap();

        let t2 = base_ts + gap;
        let ann2 = make_signed_announcement(world_seed, "World Alpha", 2, t2, 86_400);
        reg.include(ann2, t2).unwrap();
        let snap3 = reg.publish(t2 + 1).unwrap();

        let lists = vec![snap1, snap2, snap3];
        let verified = SignalLists::verified(&lists).unwrap();
        let signals = verified.signals(&world_id, t2 + 2);

        prop_assert_eq!(signals.world_id, world_id);
        prop_assert_eq!(signals.curators.len(), 1);
        prop_assert!(!signals.contested);
        prop_assert_eq!(signals.history.len(), 1);
        prop_assert!(signals.history[0].relisted());
        prop_assert!(matches!(
            signals.history[0].current(),
            Some(HistoryState::Listed { announcement_seq: 2, .. })
        ), "expected Some");
        prop_assert_eq!(signals.continuity.links.len(), 2);
        prop_assert_eq!(signals.continuity.span_seconds(), gap);
        prop_assert_eq!(signals.continuity.latest().map(|l| l.seq), Some(2));
        prop_assert!(signals.continuity.regressions.is_empty());
        prop_assert!(signals.continuity.conflicting_seqs.is_empty());
    }

    #[test]
    fn registry_query_staleness_bound_and_freshness_boundary(
        reg_seed in 1u8..=100,
        world_seed in 101u8..=200,
        published_at in 1_700_000_000u64..1_800_000_000u64,
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        delta in 0u64..=120u64,
    ) {
        let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);
        let mut reg = Registry::new(reg_key, "freshness policy").unwrap();

        let empty_list = reg.publish(published_at).unwrap();
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);

        let ann = make_signed_announcement(world_seed, "Fresh World", 1, published_at, lifetime);
        reg.include(ann, published_at).unwrap();
        let signed = reg.publish(published_at).unwrap();

        let bound = staleness_bound(&signed.list);
        prop_assert_eq!(bound, lifetime);

        let at_bound = published_at.saturating_add(bound);
        let ok = list_freshness(&signed, at_bound).unwrap();
        prop_assert_eq!(ok.copy_age, bound);

        let past_bound = at_bound.saturating_add(1 + delta);
        let stale = list_freshness(&signed, past_bound).unwrap_err();
        prop_assert_eq!(stale.bound, bound);
        prop_assert_eq!(stale.list.copy_age, bound + 1 + delta);
        prop_assert!(!stale.to_string().is_empty());
    }

    #[test]
    fn registry_query_fresh_search_excludes_stale_lists(
        fresh_seed in 1u8..=80,
        stale_seed in 81u8..=160,
        world_seed in 161u8..=240,
        now in 1_750_000_000u64..1_760_000_000u64,
    ) {
        let fresh_key = SigningKey::from_bytes(&[fresh_seed; 32]);
        let stale_key = SigningKey::from_bytes(&[stale_seed; 32]);
        let mut fresh_reg = Registry::new(fresh_key, "fresh").unwrap();
        let mut stale_reg = Registry::new(stale_key, "stale").unwrap();

        let ann_fresh = make_signed_announcement(world_seed, "Beacon Harbor", 2, now - 10, 3_600);
        let ann_stale = make_signed_announcement(world_seed, "Beacon Harbor", 1, now - 10_000, 600);

        fresh_reg.include(ann_fresh, now - 10).unwrap();
        let fresh_list = fresh_reg.publish(now - 5).unwrap();

        stale_reg.include(ann_stale, now - 10_000).unwrap();
        let stale_list = stale_reg.publish(now - 9_999).unwrap();

        let all = vec![fresh_list.clone(), stale_list];
        let result = fresh_search(&all, "beacon", Some(Occupancy::HasRoom), now);

        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.rows.len(), 1);
        prop_assert_eq!(result.rows[0].listed_by(), vec![fresh_list.list.registry_key]);
        prop_assert_eq!(result.rows[0].freshness(now).seq, 2);
        prop_assert_eq!(result.rows[0].freshness(now).age, 10);
    }

    #[test]
    fn log_sync_tally_and_error_display_invariants(
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
        detail in "[a-z0-9 _-]{1,32}",
    ) {
        let default_tally = Tally::default();
        prop_assert_eq!(default_tally.accepted, 0);
        prop_assert_eq!(default_tally.duplicates, 0);
        prop_assert_eq!(default_tally.held, 0);
        prop_assert_eq!(default_tally.refused, 0);
        prop_assert_eq!(default_tally.forks, 0);
        prop_assert_eq!(default_tally.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let copy = tally;
        prop_assert_eq!(tally, copy);

        let errors = [
            SyncError::Timeout(Duration::from_secs(5)),
            SyncError::Connect(detail.clone()),
            SyncError::Stream(detail.clone()),
            SyncError::Frame(detail.clone()),
            SyncError::PullRefused,
            SyncError::Range(detail.clone()),
            SyncError::Store(detail.clone()),
            SyncError::LogSync(detail),
        ];
        for err in &errors {
            prop_assert!(!err.to_string().is_empty());
        }
    }
}

#[test]
fn log_sync_protocol_constants() {
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));
}
