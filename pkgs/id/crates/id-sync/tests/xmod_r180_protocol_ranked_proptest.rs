//! Property-based tests for `id_sync::protocol::ranked` (Run 180, Refs #4406).

use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use iroh_blobs::api::tags::TagInfo;
use iroh_blobs::{BlobFormat, Hash};
use proptest::prelude::*;

fn find_window_strategy() -> impl Strategy<Value = FindWindow> {
    prop_oneof![
        Just(FindWindow::Count),
        any::<u32>().prop_map(FindWindow::First),
        any::<u32>().prop_map(FindWindow::Last),
    ]
}

fn tag_info(name: &str, hash_byte: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([hash_byte; 32]),
    }
}

proptest! {
    #[test]
    fn find_window_rows_and_serde_roundtrip(window in find_window_strategy()) {
        let expected_rows = match window {
            FindWindow::Count => 0,
            FindWindow::First(n) | FindWindow::Last(n) => n,
        };
        prop_assert_eq!(window.rows(), expected_rows);

        let Ok(json) = serde_json::to_vec(&window) else {
            return Err(TestCaseError::fail("FindWindow JSON serialization should succeed"));
        };
        let Ok(from_json) = serde_json::from_slice::<FindWindow>(&json) else {
            return Err(TestCaseError::fail("FindWindow JSON deserialization should succeed"));
        };
        prop_assert_eq!(from_json, window);

        let Ok(pc) = postcard::to_allocvec(&window) else {
            return Err(TestCaseError::fail("FindWindow postcard serialization should succeed"));
        };
        let Ok(from_pc) = postcard::from_bytes::<FindWindow>(&pc) else {
            return Err(TestCaseError::fail("FindWindow postcard deserialization should succeed"));
        };
        prop_assert_eq!(from_pc, window);
    }

    #[test]
    fn ranked_find_rejects_window_over_max_find_rows(
        excess in 1_u32..=100_000_u32,
        prefer_name in any::<bool>(),
    ) {
        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(over)), &[]).is_err());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::First(MAX_FIND_ROWS)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Last(MAX_FIND_ROWS)), &[]).is_ok());
        prop_assert!(RankedFind::new("q", prefer_name, Some(FindWindow::Count), &[]).is_ok());
    }

    #[test]
    fn ranked_find_window_slices_match_unbounded_order(
        entries in prop::collection::vec((0_usize..8_usize, any::<u8>()), 0..64),
        prefer_name in any::<bool>(),
        limit in 0_u32..=16_u32,
    ) {
        let vocab = ["alpha", "Alpha-1", "my-alpha", "beta", "ALPHA", "gamma", "alpha_z", "delta"];
        let Ok(mut unbounded) = RankedFind::new("alpha", prefer_name, None, &[]) else {
            return Err(TestCaseError::fail("unbounded RankedFind::new should succeed"));
        };
        let Ok(mut count_only) = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &[]) else {
            return Err(TestCaseError::fail("Count RankedFind::new should succeed"));
        };
        let Ok(mut first_n) = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &[]) else {
            return Err(TestCaseError::fail("First RankedFind::new should succeed"));
        };
        let Ok(mut last_n) = RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &[]) else {
            return Err(TestCaseError::fail("Last RankedFind::new should succeed"));
        };

        for &(idx, hb) in &entries {
            let name = vocab[idx];
            prop_assert!(unbounded.push(tag_info(name, hb)).is_ok());
            prop_assert!(count_only.push(tag_info(name, hb)).is_ok());
            prop_assert!(first_n.push(tag_info(name, hb)).is_ok());
            prop_assert!(last_n.push(tag_info(name, hb)).is_ok());
        }

        let (total_all, rows_all) = unbounded.finish();
        let (total_cnt, rows_cnt) = count_only.finish();
        let (total_first, rows_first) = first_n.finish();
        let (total_last, rows_last) = last_n.finish();

        prop_assert_eq!(total_cnt, total_all);
        prop_assert!(rows_cnt.is_empty());

        prop_assert_eq!(total_first, total_all);
        let lim = limit as usize;
        let expected_first = &rows_all[..rows_all.len().min(lim)];
        prop_assert!(rows_first.iter().map(|m| (&m.hash, &m.name, m.kind, m.is_hash_match)).eq(expected_first.iter().map(|m| (&m.hash, &m.name, m.kind, m.is_hash_match))));

        prop_assert_eq!(total_last, total_all);
        let expected_last = &rows_all[rows_all.len().saturating_sub(lim)..];
        prop_assert!(rows_last.iter().map(|m| (&m.hash, &m.name, m.kind, m.is_hash_match)).eq(expected_last.iter().map(|m| (&m.hash, &m.name, m.kind, m.is_hash_match))));
    }

    #[test]
    fn ranked_find_exclusions_filter_matching_names(
        entries in prop::collection::vec((0_usize..6_usize, any::<u8>()), 0..48),
        prefer_name in any::<bool>(),
    ) {
        let vocab = ["doc-a", "doc-secret-1", "SECRET-doc", "doc-b", "other", "doc-c"];
        let exclude = vec!["Secret".to_owned()];
        let Ok(mut scan) = RankedFind::new("doc", prefer_name, Some(FindWindow::First(64)), &exclude) else {
            return Err(TestCaseError::fail("RankedFind::new with exclude should succeed"));
        };
        for &(idx, hb) in &entries {
            prop_assert!(scan.push(tag_info(vocab[idx], hb)).is_ok());
        }
        let (_total, rows) = scan.finish();
        for m in rows {
            prop_assert!(!m.name.to_lowercase().contains("secret"));
        }
    }
}
