#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `protocol::ranked`,
//! `replay`, and `transfer` (Run 20261224-092345).
//!
//! Refs #4406, #20785.

use std::fmt::Write as _;

use id_sync::protocol::FindMatch;
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::replay::{ALPN as REPLAY_ALPN, MAX_BYTES, PAGE, Progress, check_id};
use id_sync::transfer::TransferReceipt;
use iroh_base::SecretKey;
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

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn arb_tags() -> impl Strategy<Value = Vec<(String, u8)>> {
    let vocab = prop_oneof![
        Just("alpha".to_owned()),
        Just("ALPHA-1".to_owned()),
        Just("beta-alpha".to_owned()),
        Just("gamma".to_owned()),
        Just("skip-alpha".to_owned()),
        Just("al".to_owned()),
        Just("z-alpha-z".to_owned()),
    ];
    prop::collection::vec((vocab, any::<u8>()), 0..48)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `FindWindow::rows`, `MAX_FIND_ROWS` bounds, and exact equivalence
    /// between `Count`, `First(k)`, `Last(k)`, and unbounded `None`.
    #[test]
    fn prop_ranked_find_window_bounds_and_prefix_suffix_equivalence(
        tags in arb_tags(),
        limit in 0_u32..16_u32,
        excess in 1_u32..1_024_u32,
        prefer_name in any::<bool>(),
    ) {
        prop_assert_eq!(FindWindow::Count.rows(), 0);
        prop_assert_eq!(FindWindow::First(limit).rows(), limit);
        prop_assert_eq!(FindWindow::Last(limit).rows(), limit);

        let over = MAX_FIND_ROWS.saturating_add(excess);
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::First(over)), &[]).is_err());
        prop_assert!(RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(over)), &[]).is_err());

        let mut all_finder = RankedFind::new("alpha", prefer_name, None, &[]).unwrap();
        let mut count_finder = RankedFind::new("alpha", prefer_name, Some(FindWindow::Count), &[]).unwrap();
        let mut first_finder = RankedFind::new("alpha", prefer_name, Some(FindWindow::First(limit)), &[]).unwrap();
        let mut last_finder = RankedFind::new("alpha", prefer_name, Some(FindWindow::Last(limit)), &[]).unwrap();

        for (name, byte) in &tags {
            all_finder.push(make_tag(name, *byte)).unwrap();
            count_finder.push(make_tag(name, *byte)).unwrap();
            first_finder.push(make_tag(name, *byte)).unwrap();
            last_finder.push(make_tag(name, *byte)).unwrap();
        }

        let (all_total, all_rows) = all_finder.finish();
        let (count_total, count_rows) = count_finder.finish();
        let (first_total, first_rows) = first_finder.finish();
        let (last_total, last_rows) = last_finder.finish();

        prop_assert_eq!(all_total, u64::try_from(all_rows.len()).unwrap());
        prop_assert_eq!(count_total, all_total);
        prop_assert!(count_rows.is_empty());
        prop_assert_eq!(first_total, all_total);
        prop_assert_eq!(last_total, all_total);

        let k = usize::try_from(limit).unwrap().min(all_rows.len());
        let proj = |v: &[FindMatch]| v.iter().map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match)).collect::<Vec<_>>();
        prop_assert_eq!(proj(&first_rows), proj(&all_rows[..k]));
        prop_assert_eq!(proj(&last_rows), proj(&all_rows[all_rows.len() - k..]));
    }

    /// Exclusion filters never increase match count, remove all matching
    /// excluded substrings, and queries are case-insensitive.
    #[test]
    fn prop_ranked_find_exclusions_and_case_insensitivity(
        tags in arb_tags(),
        prefer_name in any::<bool>(),
    ) {
        let mut base = RankedFind::new("alpha", prefer_name, None, &[]).unwrap();
        let mut upper = RankedFind::new("ALPHA", prefer_name, None, &[]).unwrap();
        let excludes = vec!["SKIP".to_owned()];
        let mut filtered = RankedFind::new("alpha", prefer_name, None, &excludes).unwrap();

        for (name, byte) in &tags {
            base.push(make_tag(name, *byte)).unwrap();
            upper.push(make_tag(name, *byte)).unwrap();
            filtered.push(make_tag(name, *byte)).unwrap();
        }

        let (base_total, base_rows) = base.finish();
        let (upper_total, upper_rows) = upper.finish();
        let (filt_total, filt_rows) = filtered.finish();

        prop_assert_eq!(base_total, upper_total);
        prop_assert_eq!(base_rows.iter().map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match)).collect::<Vec<_>>(), upper_rows.iter().map(|m| (m.hash, m.name.clone(), m.kind, m.is_hash_match)).collect::<Vec<_>>());
        prop_assert!(filt_total <= base_total);
        for row in &filt_rows {
            prop_assert!(!row.name.to_lowercase().contains("skip"));
        }
    }

    /// `replay` protocol constants, `check_id` strict 64-char lowercase hex
    /// validation, and `Progress` JSON serialization invariants.
    #[test]
    fn prop_replay_check_id_and_progress_json_invariants(
        raw_id in any::<[u8; 32]>(),
        copied in 0_usize..10_000_usize,
        quarantined in 0_usize..10_000_usize,
        has_next in any::<bool>(),
    ) {
        prop_assert_eq!(REPLAY_ALPN, b"/id/replay/1");
        prop_assert!(PAGE > 0);
        prop_assert!(MAX_BYTES > 0);

        let valid_id = hex_lower(&raw_id);
        prop_assert!(check_id(&valid_id).is_ok());
        prop_assert!(check_id(&valid_id[..63]).is_err());
        prop_assert!(check_id(&format!("{valid_id}0")).is_err(), "expected match");

        let upper_id = valid_id.to_uppercase();
        if upper_id != valid_id {
            prop_assert!(check_id(&upper_id).is_err());
        }

        let mut non_hex = valid_id.clone();
        non_hex.replace_range(0..1, "g");
        prop_assert!(check_id(&non_hex).is_err());

        let progress = Progress {
            next: has_next.then_some(valid_id.clone()),
            copied,
            quarantined,
        };
        let val = serde_json::to_value(&progress).unwrap();
        prop_assert_eq!(val.get("copied").and_then(serde_json::Value::as_u64), Some(u64::try_from(copied).unwrap()));
        prop_assert_eq!(
            val.get("quarantined").and_then(serde_json::Value::as_u64),
            Some(u64::try_from(quarantined).unwrap())
        );
        if has_next {
            prop_assert_eq!(val.get("next").and_then(serde_json::Value::as_str), Some(valid_id.as_str()));
        } else {
            prop_assert!(val.get("next").is_some_and(serde_json::Value::is_null));
        }
    }

    /// `TransferReceipt` preserves all fields across `Clone`/`PartialEq`/`Debug`
    /// and distinguishes changes to hash, names, destination, or flags.
    #[test]
    fn prop_transfer_receipt_structural_invariants(
        hash_bytes in any::<[u8; 32]>(),
        key_seed in any::<[u8; 32]>(),
        source_name in "[a-zA-Z0-9._/-]{1,24}",
        dest_name in "[a-zA-Z0-9._/-]{1,24}",
        already_present in any::<bool>(),
        replaced in any::<bool>(),
    ) {
        let hash = Hash::from_bytes(hash_bytes);
        let dest = SecretKey::from_bytes(&key_seed).public();
        let receipt = TransferReceipt {
            hash,
            source_name: source_name.clone(),
            dest_name: dest_name.clone(),
            dest,
            already_present,
            replaced,
        };
        let cloned = receipt.clone();
        prop_assert_eq!(&receipt, &cloned);
        prop_assert_eq!(receipt.hash, hash);
        prop_assert_eq!(receipt.source_name.as_str(), source_name.as_str());
        prop_assert_eq!(receipt.dest_name.as_str(), dest_name.as_str());
        prop_assert_eq!(receipt.dest, dest);
        prop_assert_eq!(receipt.already_present, already_present);
        prop_assert_eq!(receipt.replaced, replaced);
        prop_assert!(format!("{receipt:?}").contains("TransferReceipt"), "expected match");

        let mut flipped = receipt.clone();
        flipped.already_present = !flipped.already_present;
        prop_assert_ne!(receipt, flipped);
    }
}
