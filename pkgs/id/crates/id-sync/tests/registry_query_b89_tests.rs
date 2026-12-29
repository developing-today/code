#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};

fn signed_world(seed: u8, name: &str, seq: u64, expires_at: u64) -> SignedAnnouncement {
    let sk = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: sk.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "Query world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [seed; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["query".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_000,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&sk, ann).unwrap()
}

#[test]
fn list_freshness_accepts_fresh_and_refuses_stale_copy() {
    let key = SigningKey::from_bytes(&[71; 32]);
    let mut reg = Registry::new(key, "policy").unwrap();
    let w = signed_world(72, "World 72", 1, 5_000);
    reg.include(w, 1_200).unwrap();
    let list = reg.publish(1_500).unwrap();

    let bound = staleness_bound(&list.list);
    assert!(bound > 0);
    let fresh = list_freshness(&list, 1_500 + bound).unwrap();
    assert_eq!(fresh.copy_age, bound);

    let stale = list_freshness(&list, 1_500 + bound + 1).unwrap_err();
    assert_eq!(stale.bound, bound);
    assert_eq!(stale.list.copy_age, bound + 1);
}

#[test]
fn attributed_search_reports_listed_and_delisted_standings() {
    let k1 = SigningKey::from_bytes(&[73; 32]);
    let k2 = SigningKey::from_bytes(&[74; 32]);
    let mut r1 = Registry::new(k1.clone(), "p1").unwrap();
    let mut r2 = Registry::new(k2.clone(), "p2").unwrap();
    let w = signed_world(75, "Shared World", 2, 10_000);
    let wid = w.announcement.world_id;

    r1.include(w.clone(), 1_200).unwrap();
    r2.include(w, 1_200).unwrap();
    r2.delist(wid, "conflict", 1_300).unwrap();
    let l1 = r1.publish(1_400).unwrap();
    let l2 = r2.publish(1_400).unwrap();

    let lists = [l1, l2];
    let rows = attributed_search(&lists, "shared", None, 1_500);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].listed_by(), vec![k1.verifying_key().to_bytes()]);
    assert_eq!(rows[0].freshness(1_500).age, 500);
    assert!(rows[0].attribution.iter().any(|(k, s)| {
        *k == k2.verifying_key().to_bytes()
            && matches!(s, Standing::Delisted { reason, .. } if reason == "conflict")
    }));
}

#[test]
fn fresh_search_partitions_fresh_and_stale_lists() {
    let k1 = SigningKey::from_bytes(&[76; 32]);
    let k2 = SigningKey::from_bytes(&[77; 32]);
    let mut r1 = Registry::new(k1, "fresh").unwrap();
    let mut r2 = Registry::new(k2, "stale").unwrap();
    // The staleness bound is per-list (max entry lifetime, registry_query.rs
    // staleness_bound): give the stale registry a short-lived world so its
    // list goes stale while the fresh registry's long-lived world is still
    // live and shown at `now` (search filters expired announcements).
    let w_fresh = signed_world(79, "Beacon", 1, 100_000);
    let w_stale = signed_world(78, "Beacon", 1, 5_000);
    r1.include(w_fresh, 10_000).unwrap();
    r2.include(w_stale, 1_000).unwrap();

    let fresh_list = r1.publish(10_000).unwrap();
    let stale_list = r2.publish(1_000).unwrap();
    let bound = staleness_bound(&stale_list.list);
    assert_eq!(bound, 4_000);
    let now = 20_000;

    let lists = [fresh_list, stale_list];
    let res = fresh_search(&lists, "beacon", None, now);
    assert_eq!(res.lists.len(), 1);
    assert_eq!(res.refused.len(), 1);
    assert_eq!(res.rows.len(), 1);
}
