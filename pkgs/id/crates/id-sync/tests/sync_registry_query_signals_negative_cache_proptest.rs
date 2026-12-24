//! Cross-module property-based tests for `registry_query`, `registry_signals`,
//! and `negative_cache` in `id-sync`.
//!
//! Covers:
//! - Attributed multi-registry search highest-seq selection, per-registry standing
//!   ordering, and freshness age calculation (`registry_query`).
//! - Stale list refusal boundary against `staleness_bound` (`registry_query`).
//! - Verified `SignalLists` delist/relist history, contested state detection, and
//!   continuity span invariants (`registry_signals`).
//! - `NegativeResolutionCache` zero-TTL non-retention, expiry boundary, and byte
//!   budget accounting (`negative_cache`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn signed_world(
    seed: u8,
    name: &str,
    occupancy: Occupancy,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let world_id = key.verifying_key().to_bytes();
    let announcement = Announcement {
        world_id,
        name: name.to_owned(),
        description: format!("world-{name}"),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement).expect("valid announcement signs")
}

fn publish_single(
    reg_seed: u8,
    world: SignedAnnouncement,
    include_at: u64,
    publish_at: u64,
) -> SignedRegistryList {
    let reg_key = SigningKey::from_bytes(&[reg_seed; 32]);
    let mut reg = Registry::new(reg_key, "open policy").expect("valid policy");
    reg.include(world, include_at).expect("include succeeds");
    reg.publish(publish_at).expect("publish succeeds")
}

proptest! {
    #[test]
    fn attributed_search_picks_highest_seq_and_preserves_order(
        seq_a in 1u64..1000,
        seq_b in 1u64..1000,
        now_offset in 0u64..3600,
    ) {
        let issued_at = 1_760_000_000u64;
        let lifetime = 86_400u64;
        let now = issued_at + now_offset;

        let world_a = signed_world(0x11, "alpha", Occupancy::HasRoom, seq_a, issued_at, lifetime);
        let world_b = signed_world(0x11, "alpha", Occupancy::HasRoom, seq_b, issued_at, lifetime);
        let list_a = publish_single(0xA1, world_a, issued_at, issued_at);
        let list_b = publish_single(0xB2, world_b, issued_at, issued_at);

        let registries = [list_a.clone(), list_b.clone()];
        let rows = attributed_search(&registries, "alpha", Some(Occupancy::HasRoom), now);

        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.attribution.len(), 2);
        prop_assert_eq!(row.attribution[0].0, list_a.list.registry_key);
        prop_assert_eq!(row.attribution[1].0, list_b.list.registry_key);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected Listed");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_b), "expected Listed");
        prop_assert_eq!(row.listed_by().len(), 2);

        let freshness = row.freshness(now);
        prop_assert_eq!(freshness.seq, seq_a.max(seq_b));
        prop_assert_eq!(freshness.issued_at, issued_at);
        prop_assert_eq!(freshness.age, now_offset);
    }

    #[test]
    fn fresh_search_refuses_lists_older_than_staleness_bound(
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        excess_age in 1u64..=86_400,
    ) {
        let issued_at = 1_760_000_000u64;
        let world = signed_world(0x22, "beta", Occupancy::NearFull, 1, issued_at, lifetime);
        let list = publish_single(0xC3, world, issued_at, issued_at);

        prop_assert_eq!(staleness_bound(&list.list), lifetime);

        let at_bound = issued_at.saturating_add(lifetime);
        let ok_fresh = list_freshness(&list, at_bound).expect("list at exact bound is accepted");
        prop_assert_eq!(ok_fresh.copy_age, lifetime);

        let stale_now = at_bound.saturating_add(excess_age);
        let stale_err = list_freshness(&list, stale_now).expect_err("list past bound is refused");
        prop_assert_eq!(stale_err.bound, lifetime);
        prop_assert_eq!(stale_err.list.copy_age, lifetime.saturating_add(excess_age));

        let lists = [list];
        let search = fresh_search(&lists, "", None, stale_now);
        prop_assert!(search.lists.is_empty());
        prop_assert_eq!(search.refused.len(), 1);
        prop_assert!(search.rows.is_empty());
    }

    #[test]
    fn signal_lists_tracks_delist_relist_and_continuity_span(
        seq1 in 1u64..500,
        seq_gap in 1u64..500,
        time_gap in 1u64..3600,
    ) {
        let t0 = 1_760_000_000u64;
        let t1 = t0 + time_gap;
        let t2 = t1 + time_gap;
        let lifetime = 86_400u64;

        let w1 = signed_world(0x33, "gamma", Occupancy::HasRoom, seq1, t0, lifetime);
        let world_id = w1.announcement.world_id;
        let w2 = signed_world(0x33, "gamma", Occupancy::HasRoom, seq1 + seq_gap, t2, lifetime);

        let mut reg = Registry::new(SigningKey::from_bytes(&[0xD4; 32]), "curated")
            .expect("valid policy");
        reg.include(w1, t0).expect("initial include");
        let snap1 = reg.publish(t0).expect("snap1");
        reg.delist(world_id, "maintenance", t1).expect("delist");
        let snap2 = reg.publish(t1).expect("snap2");
        reg.include(w2, t2).expect("relist");
        let snap3 = reg.publish(t2).expect("snap3");

        let snapshots = [snap3, snap1, snap2];
        let verified = SignalLists::verified(&snapshots).expect("all snapshots verify");
        let signals = verified.signals(&world_id, t2 + 10);

        prop_assert_eq!(signals.world_id, world_id);
        prop_assert_eq!(signals.curators.len(), 1);
        prop_assert_eq!(signals.curators[0].announcement_seq, seq1 + seq_gap);
        prop_assert!(!signals.contested);
        prop_assert_eq!(signals.history.len(), 1);
        prop_assert!(signals.history[0].relisted());
        prop_assert!(matches!(
            signals.history[0].current(),
            Some(HistoryState::Listed { announcement_seq, .. }) if *announcement_seq == seq1 + seq_gap
        ), "expected Listed");
        prop_assert_eq!(signals.continuity.links.len(), 2);
        prop_assert_eq!(signals.continuity.span_seconds(), t2 - t0);
        prop_assert!(signals.continuity.regressions.is_empty());
        prop_assert!(signals.continuity.conflicting_seqs.is_empty());
    }

    #[test]
    fn signal_lists_marks_contested_when_registries_disagree(
        seq in 1u64..1000,
    ) {
        let now = 1_760_000_000u64;
        let world = signed_world(0x44, "delta", Occupancy::Full, seq, now, 86_400);
        let world_id = world.announcement.world_id;

        let list_a = publish_single(0xE5, world, now, now);
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[0xF6; 32]), "strict")
            .expect("valid policy");
        reg_b.delist(world_id, "policy mismatch", now).expect("delist");
        let list_b = reg_b.publish(now).expect("publish delist");

        let lists = [list_a, list_b];
        let verified = SignalLists::verified(&lists).expect("lists verify");
        let signals = verified.signals(&world_id, now + 1);

        prop_assert!(signals.contested);
        prop_assert_eq!(signals.curators.len(), 1);
        prop_assert_eq!(signals.history.len(), 2);
    }

    #[test]
    fn negative_cache_enforces_zero_ttl_expiry_and_budget(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        now in 0u64..1_000_000,
        ttl in 1u64..86_400,
    ) {
        prop_assume!(key_a != key_b);
        let mut cache = NegativeResolutionCache::new();

        cache.insert(key_a, now, 0);
        prop_assert!(!cache.contains(&key_a, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        cache.insert(key_a, now, ttl);
        cache.insert(key_b, now, ttl);
        prop_assert!(cache.contains(&key_a, now));
        prop_assert!(cache.contains(&key_b, now + ttl - 1));
        prop_assert!(cache.payload_bytes() <= MAX_NEGATIVE_CACHE_BYTES);
        prop_assert!(cache.payload_bytes() > 0);

        prop_assert!(!cache.contains(&key_a, now + ttl));
        prop_assert!(!cache.contains(&key_b, now + ttl));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }
}
