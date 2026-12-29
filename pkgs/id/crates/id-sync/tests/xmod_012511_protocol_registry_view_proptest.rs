#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `protocol::ranked`, `registry`, and `registry_view`.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{
    DetailError, RegistryFilter, SHORT_ID_CHARS, StandingView, detail, normalized_name, query,
    statements,
};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;

fn make_listed_announcement(
    seed: [u8; 32],
    name: &str,
    description: &str,
    occupancy: Occupancy,
    tags: Vec<String>,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags,
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).expect("valid listed announcement")
}

fn hex_lower(bytes: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn registry_publish_roundtrip_and_view_query_agreement(
        reg_seed in any::<[u8; 32]>(),
        world_a_seed in any::<[u8; 32]>(),
        world_b_seed in any::<[u8; 32]>(),
        occ_idx in 0u8..3,
        now in 1_700_000_000u64..1_800_000_000u64,
        lifetime in 120u64..3600u64,
        seq in 1u64..500u64,
    ) {
        prop_assume!(world_a_seed != world_b_seed);
        let occupancy = match occ_idx {
            0 => Occupancy::HasRoom,
            1 => Occupancy::NearFull,
            _ => Occupancy::Full,
        };
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, "open community directory").unwrap();

        let ann_a = make_listed_announcement(
            world_a_seed,
            "  Alpha   World ",
            "first world",
            occupancy,
            vec!["alpha".to_owned(), "coop".to_owned()],
            now,
            lifetime,
            seq,
        );
        let ann_b = make_listed_announcement(
            world_b_seed,
            "Beta World",
            "second world",
            Occupancy::HasRoom,
            vec!["beta".to_owned()],
            now,
            lifetime,
            seq,
        );

        let world_a = ann_a.announcement.world_id;
        let world_b = ann_b.announcement.world_id;
        reg.include(ann_a, now).unwrap();
        reg.include(ann_b, now).unwrap();

        let published = reg.publish(now).unwrap();
        let encoded = published.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&encoded).unwrap();
        decoded.verify().unwrap();
        prop_assert_eq!(&published, &decoded);

        let view = query(std::slice::from_ref(&decoded), &RegistryFilter::default(), now);
        prop_assert_eq!(view.rows.len(), 2);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());

        let hex_a = hex_lower(&world_a);
        let row_a = view.rows.iter().find(|r| r.world_id == hex_a).unwrap();
        prop_assert_eq!(row_a.world_id_short.len(), SHORT_ID_CHARS);
        prop_assert_eq!(row_a.occupancy, occupancy);
        prop_assert_eq!(normalized_name(&row_a.name), "alpha world");
        prop_assert!(matches!(
            row_a.attribution.first().map(|a| &a.standing),
            Some(StandingView::Listed { seq: s, .. }) if *s == seq
        ), "expected Listed");

        // Delisting world_a records a tombstone and removes it from live view rows.
        reg.delist(world_a, "moderation test", now + 1).unwrap();
        // Retiring world_b quietly removes it without leaving a tombstone.
        prop_assert!(reg.retire_quietly(&world_b));
        prop_assert!(!reg.retire_quietly(&world_b));

        let after = reg.publish(now + 1).unwrap();
        prop_assert!(after.list.tombstone(&world_a).is_some());
        prop_assert!(after.list.tombstone(&world_b).is_none());
        let after_view = query(&[after], &RegistryFilter::default(), now + 1);
        prop_assert!(after_view.rows.is_empty());
    }

    #[test]
    fn registry_import_respects_local_tombstone_and_newer_seq(
        src_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        w_tomb_seed in any::<[u8; 32]>(),
        w_newer_seed in any::<[u8; 32]>(),
        w_fresh_seed in any::<[u8; 32]>(),
        now in 1_700_000_000u64..1_800_000_000u64,
        base_seq in 2u64..100u64,
    ) {
        prop_assume!(src_seed != dst_seed);
        prop_assume!(w_tomb_seed != w_newer_seed && w_tomb_seed != w_fresh_seed && w_newer_seed != w_fresh_seed);

        let mut src = Registry::new(SigningKey::from_bytes(&src_seed), "source").unwrap();
        let mut dst = Registry::new(SigningKey::from_bytes(&dst_seed), "dest").unwrap();

        let ann_tomb = make_listed_announcement(w_tomb_seed, "Tomb", "d", Occupancy::HasRoom, vec![], now, 600, base_seq);
        let ann_old = make_listed_announcement(w_newer_seed, "Newer", "d", Occupancy::HasRoom, vec![], now, 600, base_seq);
        let ann_new = make_listed_announcement(w_newer_seed, "Newer", "d", Occupancy::HasRoom, vec![], now, 600, base_seq + 1);
        let ann_fresh = make_listed_announcement(w_fresh_seed, "Fresh", "d", Occupancy::NearFull, vec![], now, 600, base_seq);

        let id_tomb = ann_tomb.announcement.world_id;
        let id_newer = ann_old.announcement.world_id;
        let id_fresh = ann_fresh.announcement.world_id;

        src.include(ann_tomb, now).unwrap();
        src.include(ann_old, now).unwrap();
        src.include(ann_fresh, now).unwrap();
        let src_list = src.publish(now).unwrap();

        dst.delist(id_tomb, "blocked locally", now).unwrap();
        dst.include(ann_new, now).unwrap();

        let src_key = src.registry_key();
        let report = dst.import(&src_list, Some(&src_key), now, |_| true).unwrap();

        prop_assert_eq!(report.delisted_here, vec![id_tomb]);
        prop_assert_eq!(report.kept_own, vec![id_newer]);
        prop_assert_eq!(report.included, vec![id_fresh]);
        prop_assert!(report.expired.is_empty());
        prop_assert!(report.declined.is_empty());
    }

    #[test]
    fn protocol_ranked_find_window_bounds_and_registry_name_alignment(
        names in prop::collection::vec("[A-Za-z0-9 ]{1,24}", 1..40),
        limit in 0u32..25u32,
        prefer_name in any::<bool>(),
    ) {
        // Rejecting windows beyond MAX_FIND_ROWS is fail-closed.
        prop_assert!(RankedFind::new("a", prefer_name, Some(FindWindow::First(MAX_FIND_ROWS + 1)), &[]).is_err());

        let tags: Vec<TagInfo> = names
            .iter()
            .enumerate()
            .map(|(i, raw)| {
                let norm = normalized_name(raw);
                let label = if norm.is_empty() { format!("w{i}") } else { norm };
                TagInfo {
                    name: label.into(),
                    format: BlobFormat::Raw,
                    hash: Hash::from_bytes([(i as u8).wrapping_mul(17); 32]),
                }
            })
            .collect();

        let mut unbounded = RankedFind::new("a", prefer_name, None, &[]).unwrap();
        let mut first_win = RankedFind::new("a", prefer_name, Some(FindWindow::First(limit)), &[]).unwrap();
        let mut last_win = RankedFind::new("a", prefer_name, Some(FindWindow::Last(limit)), &[]).unwrap();
        let mut count_win = RankedFind::new("a", prefer_name, Some(FindWindow::Count), &[]).unwrap();

        for item in &tags {
            let fresh = || TagInfo { name: item.name.clone(), format: item.format, hash: item.hash };
            unbounded.push(fresh()).unwrap();
            first_win.push(fresh()).unwrap();
            last_win.push(fresh()).unwrap();
            count_win.push(fresh()).unwrap();
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_first, rows_first) = first_win.finish();
        let (total_last, rows_last) = last_win.finish();
        let (total_count, rows_count) = count_win.finish();

        prop_assert_eq!(total_first, total_all);
        prop_assert_eq!(total_last, total_all);
        prop_assert_eq!(total_count, total_all);
        prop_assert!(rows_count.is_empty());
        prop_assert!(rows_first.len() <= limit as usize);
        prop_assert!(rows_last.len() <= limit as usize);
        prop_assert_eq!(format!("{:?}", rows_first.as_slice()), format!("{:?}", &rows_all[..rows_all.len().min(limit as usize)]));
        prop_assert_eq!(
            format!("{:?}", rows_last.as_slice()),
            format!("{:?}", &rows_all[rows_all.len().saturating_sub(limit as usize)..])
        );
    }

    #[test]
    fn registry_view_detail_prefix_and_statements_partition(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        now in 1_700_000_000u64..1_800_000_000u64,
    ) {
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy text").unwrap();
        let ann = make_listed_announcement(
            world_seed,
            "Solo World",
            "desc",
            Occupancy::HasRoom,
            vec!["solo".to_owned()],
            now,
            600,
            1,
        );
        let world_id = ann.announcement.world_id;
        reg.include(ann, now).unwrap();
        let list = reg.publish(now).unwrap();

        prop_assert!(matches!(detail(std::slice::from_ref(&list), "not-hex!", now), Err(DetailError::NotHex(_))));
        let full_hex = hex_lower(&world_id);
        let det = detail(std::slice::from_ref(&list), &full_hex, now).unwrap();
        prop_assert_eq!(det.rows.len(), 1);
        prop_assert_eq!(&det.rows[0].world_id, &full_hex);

        let (fresh, refused) = statements(&[list], now);
        prop_assert_eq!(fresh.len(), 1);
        prop_assert!(refused.is_empty());
    }
}
