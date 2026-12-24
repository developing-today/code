#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `registry_query`, `registry_signals`,
//! and `registry_view`.
//!
//! Run 15 (`2026-12-22T21:03:14Z`), Refs #10712, #18466, #18468.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use id_sync::registry_view::{
    DetailError, RegistryFilter, RegistryView, SHORT_ID_CHARS, detail, normalized_name, query,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn signed_world(
    world_seed: u8,
    name: &str,
    desc: &str,
    tags: Vec<String>,
    occupancy: Occupancy,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    let body = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: desc.to_owned(),
        subject: Subject::Endpoint {
            node_id: [world_seed.wrapping_add(1); 32],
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
    SignedAnnouncement::sign(&key, body).unwrap()
}

proptest! {
    #[test]
    fn registry_query_freshness_bound_and_attributed_union_invariants(
        reg_a_seed in 1u8..40u8,
        reg_b_seed in 41u8..80u8,
        world_a_seed in 81u8..120u8,
        world_b_seed in 121u8..160u8,
        life_a in 100u64..10_000u64,
        life_b in 100u64..10_000u64,
        seq_low in 1u64..50u64,
        seq_delta in 1u64..50u64,
        age_offset in 0u64..20_000u64,
    ) {
        let seq_high = seq_low + seq_delta;
        let w_a_low = signed_world(world_a_seed, "Alpha", "first", vec!["calm".to_owned()], Occupancy::HasRoom, NOW - 10, life_a, seq_low);
        let w_a_high = signed_world(world_a_seed, "Alpha", "updated", vec!["calm".to_owned()], Occupancy::HasRoom, NOW - 5, life_a, seq_high);
        let w_b = signed_world(world_b_seed, "Beta", "second", vec!["busy".to_owned()], Occupancy::Full, NOW - 10, life_b, 1);

        let mut empty_reg = Registry::new(SigningKey::from_bytes(&[reg_a_seed; 32]), "empty").unwrap();
        let empty_list = empty_reg.publish(NOW).unwrap();
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);

        let mut reg_a = Registry::new(SigningKey::from_bytes(&[reg_a_seed; 32]), "policy-a").unwrap();
        reg_a.include(w_a_low, NOW).unwrap();
        reg_a.include(w_b.clone(), NOW).unwrap();
        let list_a = reg_a.publish(NOW).unwrap();

        let mut reg_b = Registry::new(SigningKey::from_bytes(&[reg_b_seed; 32]), "policy-b").unwrap();
        reg_b.include(w_a_high, NOW).unwrap();
        reg_b.delist(w_b.announcement.world_id, "off-topic", NOW).unwrap();
        let list_b = reg_b.publish(NOW).unwrap();

        // Staleness bound equals max announcement lifetime in the list.
        let expected_bound_a = life_a.max(life_b);
        prop_assert_eq!(staleness_bound(&list_a.list), expected_bound_a);

        let probe_now = NOW + age_offset;
        let fresh_res = list_freshness(&list_a, probe_now);
        prop_assert_eq!(fresh_res.is_ok(), age_offset <= expected_bound_a);

        // Attributed search unions worlds, picks highest seq, orders by (name, world_id),
        // and preserves per-registry standing in input order.
        let registries = vec![list_a.clone(), list_b.clone()];
        let rows = attributed_search(&registries, "", None, NOW);
        prop_assert_eq!(rows.len(), 2);
        prop_assert_eq!(&rows[0].shown.announcement.announcement.name, "Alpha");
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, seq_high);
        prop_assert_eq!(rows[0].listed_by().len(), 2);
        prop_assert_eq!(&rows[1].shown.announcement.announcement.name, "Beta");
        prop_assert!(matches!(rows[1].attribution[0].1, Standing::Listed { .. }), "expected Listed");
        prop_assert!(matches!(rows[1].attribution[1].1, Standing::Delisted { .. }), "expected Delisted");

        // fresh_search partitions served + refused without dropping any registry.
        let fs = fresh_search(&registries, "", None, probe_now);
        prop_assert_eq!(fs.lists.len() + fs.refused.len(), registries.len());
    }

    #[test]
    fn registry_signals_history_relist_contested_and_continuity(
        reg_a_seed in 1u8..40u8,
        reg_b_seed in 41u8..80u8,
        world_seed in 81u8..120u8,
        t_step in 10u64..120u64,
    ) {
        let w1 = signed_world(world_seed, "Harbor", "v1", vec![], Occupancy::HasRoom, NOW - 100, 3_600, 1);
        let w2 = signed_world(world_seed, "Harbor", "v2", vec![], Occupancy::HasRoom, NOW - 100 + t_step, 3_600, 2);
        let wid = w1.announcement.world_id;

        // Registry A: Listed -> Delisted -> Listed (relisted).
        let mut reg_a = Registry::new(SigningKey::from_bytes(&[reg_a_seed; 32]), "curated").unwrap();
        reg_a.include(w1, NOW).unwrap();
        let snap_a1 = reg_a.publish(NOW).unwrap();
        reg_a.delist(wid, "cooldown", NOW + 1).unwrap();
        let snap_a2 = reg_a.publish(NOW + 1).unwrap();
        reg_a.include(w2, NOW + 2).unwrap();
        let snap_a3 = reg_a.publish(NOW + 2).unwrap();

        // Registry B: Delisted.
        let mut reg_b = Registry::new(SigningKey::from_bytes(&[reg_b_seed; 32]), "strict").unwrap();
        reg_b.delist(wid, "declined", NOW + 2).unwrap();
        let snap_b1 = reg_b.publish(NOW + 2).unwrap();

        // Permutation order of snapshots must not affect verified signals.
        let fwd_lists = vec![snap_a1.clone(), snap_a2.clone(), snap_a3.clone(), snap_b1.clone()];
        let rev_lists = vec![snap_b1, snap_a3, snap_a2, snap_a1];
        let sig_fwd = SignalLists::verified(&fwd_lists).unwrap().signals(&wid, NOW + 3);
        let sig_rev = SignalLists::verified(&rev_lists).unwrap().signals(&wid, NOW + 3);

        prop_assert_eq!(sig_fwd.curators.clone(), sig_rev.curators);
        prop_assert_eq!(sig_fwd.history.clone(), sig_rev.history);
        prop_assert_eq!(sig_fwd.continuity.clone(), sig_rev.continuity);
        prop_assert!(sig_fwd.contested);
        prop_assert_eq!(sig_fwd.curators.len(), 1);

        let reg_a_key = SigningKey::from_bytes(&[reg_a_seed; 32]).verifying_key().to_bytes();
        let hist_a = sig_fwd.history.iter().find(|h| h.registry_key == reg_a_key).unwrap();
        prop_assert!(hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected Listed");

        prop_assert_eq!(sig_fwd.continuity.links.len(), 2);
        prop_assert_eq!(sig_fwd.continuity.span_seconds(), t_step);
        prop_assert!(sig_fwd.continuity.regressions.is_empty());
        prop_assert!(sig_fwd.continuity.conflicting_seqs.is_empty());
    }

    #[test]
    fn registry_view_normalization_lookalikes_detail_and_json_roundtrip(
        raw_name in "[A-Za-z0-9 ]{1,24}",
        reg_seed in 1u8..60u8,
        w1_seed in 61u8..120u8,
        w2_seed in 121u8..180u8,
        bad_hex in "[^0-9a-fA-F]{1,12}",
    ) {
        // normalized_name is idempotent and trims/collapses ASCII whitespace.
        let once = normalized_name(&raw_name);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert!(!once.starts_with(' ') && !once.ends_with(' '));
        prop_assert!(!once.contains("  "));

        // Two worlds with names that normalize identically are flagged as lookalikes.
        let w1 = signed_world(w1_seed, "  Harbor  Bay ", "desc 1", vec!["tagA".to_owned()], Occupancy::HasRoom, NOW - 10, 3_600, 1);
        let w2 = signed_world(w2_seed, "harbor bay", "desc 2", vec!["tagB".to_owned()], Occupancy::Full, NOW - 10, 3_600, 1);
        let w1_hex = hex_encode(&w1.announcement.world_id);
        let w2_hex = hex_encode(&w2.announcement.world_id);

        let mut reg = Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), "open").unwrap();
        reg.include(w1, NOW).unwrap();
        reg.include(w2, NOW).unwrap();
        let list: SignedRegistryList = reg.publish(NOW).unwrap();

        let filter = RegistryFilter {
            q: String::new(),
            tag: Some("TAGA".to_owned()),
            occupancy: None,
        };
        let view = query(&[list.clone()], &filter, NOW);
        prop_assert_eq!(view.rows.len(), 1);
        prop_assert_eq!(&view.rows[0].world_id, &w1_hex);
        prop_assert_eq!(view.rows[0].world_id_short.len(), SHORT_ID_CHARS);
        prop_assert!(w1_hex.starts_with(&view.rows[0].world_id_short));
        prop_assert_eq!(view.rows[0].tag_hint.as_deref(), Some("taga"));
        prop_assert_eq!(&view.rows[0].lookalikes, &vec![w2_hex]);

        // JSON round-trip preserves full RegistryView.
        let json = serde_json::to_string(&view).unwrap();
        let decoded: RegistryView = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, view);

        // detail() handles exact hex match and rejects non-hex input.
        let det = detail(&[list.clone()], &w1_hex, NOW).unwrap();
        prop_assert_eq!(det.rows.len(), 1);
        prop_assert_eq!(&det.rows[0].world_id, &w1_hex);
        let non_hex = detail(&[list], &bad_hex, NOW).unwrap_err();
        prop_assert!(matches!(non_hex, DetailError::NotHex(_)));
    }
}
