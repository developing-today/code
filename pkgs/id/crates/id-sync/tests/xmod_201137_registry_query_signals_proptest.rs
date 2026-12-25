//! Cross-module property-based tests for `registry`, `registry_query`, and
//! `registry_signals`.
//!
//! Producer batch `20261222-201137` (Rank 1).

use ed25519_dalek::SigningKey;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::SignalLists;

fn key_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_announcement(
    world_key: &SigningKey,
    name: &str,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let world_id = world_key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: "proptest world".to_owned(),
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
    SignedAnnouncement::sign(world_key, ann)
        .map_err(failed("valid signed announcement"))
}

proptest! {
    #[test]
    fn registry_publish_roundtrip_delist_and_resume(
        reg_seed in key_strategy(),
        world_seed in key_strategy(),
        name in "[a-z][a-z0-9-]{2,20}",
        reason in "[a-z ]{3,32}",
        issued_at in 1_000u64..100_000,
        lifetime in 60u64..MAX_LIFETIME_SECONDS,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let ann = make_announcement(&world_key, &name, Occupancy::HasRoom, issued_at, lifetime, 1)?;

        let mut reg = Registry::new(reg_key.clone(), "open test policy").map_err(failed("new registry"))?;
        let seq1 = reg.include(ann, issued_at).map_err(failed("include world"))?;
        prop_assert_eq!(seq1, 1);

        let published = reg.publish(issued_at).map_err(failed("publish list"))?;
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published.list.entry(&world_id).is_some());
        prop_assert!(published.list.tombstone(&world_id).is_none());

        // Wire round-trip preserves exact signed list.
        let bytes = published.to_bytes().map_err(failed("encode list"))?;
        let decoded = SignedRegistryList::from_bytes(&bytes).map_err(failed("decode list"))?;
        prop_assert_eq!(&decoded, &published);

        // Resume preserves state and advances sequence on delist.
        let mut resumed = Registry::resume(reg_key, &decoded).map_err(failed("resume registry"))?;
        let seq2 = resumed.delist(world_id, &reason, issued_at + 1).map_err(failed("delist world"))?;
        prop_assert!(seq2 > seq1);
        let published2 = resumed.publish(issued_at + 1).map_err(failed("publish after delist"))?;
        prop_assert!(published2.list.entry(&world_id).is_none());
        prop_assert!(published2.list.tombstone(&world_id).is_some());
    }

    #[test]
    fn registry_query_freshness_attribution_and_signals(
        reg1_seed in key_strategy(),
        reg2_seed in key_strategy(),
        world_seed in key_strategy(),
        name in "[a-z][a-z0-9]{3,16}",
        issued_at in 10_000u64..500_000,
        lifetime in 120u64..3600,
    ) {
        prop_assume!(reg1_seed != reg2_seed);
        let reg1_key = SigningKey::from_bytes(&reg1_seed);
        let reg2_key = SigningKey::from_bytes(&reg2_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let ann1 = make_announcement(&world_key, &name, Occupancy::HasRoom, issued_at, lifetime, 1)?;
        let ann2 = make_announcement(&world_key, &name, Occupancy::NearFull, issued_at + 10, lifetime, 2)?;

        let mut reg1 = Registry::new(reg1_key, "policy one").map_err(failed("reg1"))?;
        reg1.include(ann1.clone(), issued_at).map_err(failed("include ann1"))?;
        let list1_v1 = reg1.publish(issued_at).map_err(failed("publish reg1 v1"))?;
        reg1.include(ann2, issued_at + 10).map_err(failed("include ann2"))?;
        let list1_v2 = reg1.publish(issued_at + 10).map_err(failed("publish reg1 v2"))?;

        let mut reg2 = Registry::new(reg2_key, "policy two").map_err(failed("reg2"))?;
        reg2.include(ann1, issued_at).map_err(failed("include reg2"))?;
        reg2.delist(world_id, "policy violation", issued_at + 5).map_err(failed("delist reg2"))?;
        let list2 = reg2.publish(issued_at + 10).map_err(failed("publish reg2"))?;

        let now = issued_at + 15;
        let bound = staleness_bound(&list1_v2.list);
        prop_assert!(list_freshness(&list1_v2, now).is_ok());
        prop_assert!(list_freshness(&list1_v2, list1_v2.list.published_at.saturating_add(bound).saturating_add(1)).is_err());

        // Attributed search reports reg1 as Listed and reg2 as Delisted.
        let lists = vec![list1_v2.clone(), list2.clone()];
        let rows = attributed_search(&lists, &name, Some(Occupancy::NearFull), now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.listed_by(), vec![list1_v2.list.registry_key]);
        prop_assert!(row.attribution.iter().any(|(k, s)| {
            *k == list2.list.registry_key && matches!(s, Standing::Delisted { .. })
        }), "expected Delisted");

        // Fresh search agrees when lists are fresh and refuses when far in the future.
        let fresh = fresh_search(&lists, &name, None, now);
        prop_assert_eq!(fresh.lists.len(), 2);
        prop_assert!(fresh.refused.is_empty());
        prop_assert_eq!(fresh.rows.len(), 1);

        // list2 holds only a tombstone (no entries), so its staleness bound
        // is the MAX_LIFETIME_SECONDS fallback (registry_query.rs
        // staleness_bound unwrap_or) — far_future must pass BOTH bounds.
        let bound2 = staleness_bound(&list2.list);
        let far_future = list1_v2
            .list
            .published_at
            .saturating_add(bound)
            .max(list2.list.published_at.saturating_add(bound2))
            .saturating_add(10);
        let stale = fresh_search(&lists, &name, None, far_future);
        prop_assert_eq!(stale.refused.len(), 2);
        prop_assert!(stale.rows.is_empty());

        // SignalLists computes curators, history, and monotonic continuity.
        let history_lists = vec![list1_v1, list1_v2, list2];
        let sig_lists = SignalLists::verified(&history_lists).map_err(failed("verify signal lists"))?;
        let sigs = sig_lists.signals(&world_id, now);
        prop_assert_eq!(sigs.world_id, world_id);
        prop_assert_eq!(sigs.curators.len(), 1);
        prop_assert!(sigs.continuity.latest().is_some());
        prop_assert_eq!(sigs.continuity.latest().map(|l| l.seq), Some(2));
        prop_assert_eq!(sigs.continuity.span_seconds(), 10);
    }
}
