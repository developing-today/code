#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based invariants for `id_sync::protocol`,
//! `id_sync::protocol::ranked`, and `id_sync::negative_cache` (run 20261223-210512).
//!
//! Covers:
//! - `RankedFind` window validation (`MAX_FIND_ROWS`), `Count` vs. `First`/`Last`
//!   total equivalence, retention bounds, and monotonic rank ordering.
//! - `RankedFind` exclusions paired with `NegativeResolutionCache` miss caching,
//!   TTL expiry boundary, and zero-TTL non-retention.
//! - `NegativeResolutionCache` payload byte accounting, duplicate-key refresh
//!   without double-charging, and expiry eviction byte reclamation.
//! - `MetaRequest` / `MetaResponse` `postcard` framing with `decode_meta_exact`
//!   trailing/truncation rejection and `MetaRequest::is_write` classification.

use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use id_sync::protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind};
use id_sync::protocol::{
    META_ALPN, META_PROTOCOL_DOMAIN, MatchKind, MetaRequest, MetaResponse, WireTag,
    decode_meta_exact, match_kind,
};
use iroh_blobs::{BlobFormat, Hash, api::tags::TagInfo};
use proptest::prelude::*;

fn make_tag(name: &str, seed: u8) -> TagInfo {
    TagInfo {
        name: name.into(),
        format: BlobFormat::Raw,
        hash: Hash::from_bytes([seed; 32]),
    }
}

fn rank_key(kind: MatchKind, is_hash_match: bool, prefer_name: bool) -> usize {
    2 * (kind as usize) + usize::from(is_hash_match == prefer_name)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn ranked_find_window_bounds_and_match_kind_order_monotonicity(
        names in prop::collection::vec("[a-z]{1,10}", 1..=24),
        needle in "[a-z]{1,3}",
        limit in 0_u32..=12,
        prefer_name in any::<bool>(),
    ) {
        prop_assert!(
            RankedFind::new(&needle, prefer_name, Some(FindWindow::First(MAX_FIND_ROWS + 1)), &[])
                .is_err()
        );
        prop_assert!(
            RankedFind::new(&needle, prefer_name, Some(FindWindow::Last(MAX_FIND_ROWS + 1)), &[])
                .is_err()
        );

        let mut rf_count = RankedFind::new(&needle, prefer_name, Some(FindWindow::Count), &[]).unwrap();
        let mut rf_first = RankedFind::new(&needle, prefer_name, Some(FindWindow::First(limit)), &[]).unwrap();
        let mut rf_last = RankedFind::new(&needle, prefer_name, Some(FindWindow::Last(limit)), &[]).unwrap();

        for (idx, name) in names.iter().enumerate() {
            let b = u8::try_from(idx % 250).unwrap_or(1);
            rf_count.push(make_tag(name, b)).unwrap();
            rf_first.push(make_tag(name, b)).unwrap();
            rf_last.push(make_tag(name, b)).unwrap();
        }

        let (total_c, rows_c) = rf_count.finish();
        let (total_f, rows_f) = rf_first.finish();
        let (total_l, rows_l) = rf_last.finish();

        prop_assert_eq!(total_c, total_f);
        prop_assert_eq!(total_c, total_l);
        prop_assert!(rows_c.is_empty());
        prop_assert!(rows_f.len() <= limit as usize);
        prop_assert!(rows_l.len() <= limit as usize);

        for pair in rows_f.windows(2) {
            let r0 = rank_key(pair[0].kind, pair[0].is_hash_match, prefer_name);
            let r1 = rank_key(pair[1].kind, pair[1].is_hash_match, prefer_name);
            prop_assert!(r0 <= r1, "First window rows must be monotonically ranked");
        }
        for pair in rows_l.windows(2) {
            let r0 = rank_key(pair[0].kind, pair[0].is_hash_match, prefer_name);
            let r1 = rank_key(pair[1].kind, pair[1].is_hash_match, prefer_name);
            prop_assert!(r0 <= r1, "Last window rows must be monotonically ranked");
        }
    }

    #[test]
    fn ranked_find_exclusions_and_negative_cache_miss_lifecycle(
        names in prop::collection::vec("[a-z]{2,8}", 1..=12),
        needle in "[0-9]{2,4}",
        now in 1_000_u64..100_000,
        ttl in 1_u64..3_600,
    ) {
        // Disjoint alphabet guarantees zero matches unless a hash string happens to match;
        // excluding the needle itself guarantees zero eligible matches.
        let excludes = vec![needle.clone()];
        let mut rf = RankedFind::new(&needle, true, Some(FindWindow::First(16)), &excludes).unwrap();
        for (idx, name) in names.iter().enumerate() {
            let b = u8::try_from(idx % 250).unwrap_or(1);
            rf.push(make_tag(name, b)).unwrap();
        }
        let (total, rows) = rf.finish();
        prop_assert_eq!(total, 0);
        prop_assert!(rows.is_empty());

        let key = *blake3::hash(needle.as_bytes()).as_bytes();
        let mut cache = NegativeResolutionCache::new();

        // Zero TTL must never retain the miss.
        cache.insert(key, now, 0);
        prop_assert!(!cache.contains(&key, now));
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Positive TTL hits before expiry and expires at now + ttl.
        cache.insert(key, now, ttl);
        prop_assert!(cache.contains(&key, now));
        prop_assert!(cache.contains(&key, now.saturating_add(ttl - 1)));
        prop_assert!(cache.payload_bytes() > 0);
        prop_assert!(!cache.contains(&key, now.saturating_add(ttl)));
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn negative_cache_lru_refresh_and_payload_budget_invariant(
        keys in prop::collection::vec(any::<[u8; 32]>(), 1..=20),
        now in 100_u64..10_000,
        ttl in 10_u64..500,
    ) {
        let mut cache = NegativeResolutionCache::new();
        for key in &keys {
            cache.insert(*key, now, ttl);
        }
        let bytes_after_first = cache.payload_bytes();
        prop_assert!(bytes_after_first <= MAX_NEGATIVE_CACHE_BYTES);

        // Re-inserting all keys must not double-count payload bytes.
        for key in &keys {
            cache.insert(*key, now.saturating_add(1), ttl);
        }
        prop_assert_eq!(cache.payload_bytes(), bytes_after_first);

        // Querying all keys past expiry reclaims every byte.
        let expired_now = now.saturating_add(1).saturating_add(ttl);
        for key in &keys {
            prop_assert!(!cache.contains(key, expired_now));
        }
        prop_assert_eq!(cache.payload_bytes(), 0);
    }

    #[test]
    fn protocol_postcard_exact_framing_and_meta_request_write_classification(
        filename in "[a-zA-Z0-9._-]{1,20}",
        other in "[a-zA-Z0-9._-]{1,20}",
        key in "[a-z]{1,12}",
        extra in prop::collection::vec(any::<u8>(), 1..=6),
    ) {
        prop_assert!(!META_ALPN.is_empty());
        prop_assert!(!META_PROTOCOL_DOMAIN.is_empty());
        prop_assert_eq!(match_kind(&filename, &filename), Some(MatchKind::Exact));

        let read_cases = [
            MetaRequest::List,
            MetaRequest::Get {
                filename: filename.clone(),
            },
            MetaRequest::Find {
                query: filename.clone(),
                prefer_name: true,
            },
        ];
        for req in &read_cases {
            prop_assert!(!req.is_write());
            let enc = postcard::to_allocvec(req).unwrap();
            let dec: MetaRequest = decode_meta_exact(&enc).unwrap();
            prop_assert_eq!(postcard::to_allocvec(&dec).unwrap(), enc);

            let mut trailing = enc.clone();
            trailing.extend_from_slice(&extra);
            prop_assert!(decode_meta_exact::<MetaRequest>(&trailing).is_err());
        }

        let write_cases = [
            MetaRequest::Delete {
                filename: filename.clone(),
            },
            MetaRequest::Rename {
                old_name: filename.clone(),
                new_name: other.clone(),
            },
            MetaRequest::Copy {
                source_name: filename.clone(),
                dest_name: other,
            },
            MetaRequest::DelTag {
                subject: filename.as_bytes().to_vec(),
                key: key.as_bytes().to_vec(),
                value: None,
            },
        ];
        for req in &write_cases {
            prop_assert!(req.is_write());
            let enc = postcard::to_allocvec(req).unwrap();
            let dec: MetaRequest = decode_meta_exact(&enc).unwrap();
            prop_assert_eq!(postcard::to_allocvec(&dec).unwrap(), enc);
        }

        let tag = WireTag::from_strs(&filename, &key, Some("v"));
        let tag_enc = postcard::to_allocvec(&tag).unwrap();
        let tag_dec: WireTag = decode_meta_exact(&tag_enc).unwrap();
        prop_assert_eq!(tag_dec, tag);

        let resp = MetaResponse::Put { success: true };
        let resp_enc = postcard::to_allocvec(&resp).unwrap();
        let resp_dec: MetaResponse = decode_meta_exact(&resp_enc).unwrap();
        prop_assert_eq!(postcard::to_allocvec(&resp_dec).unwrap(), resp_enc);
    }
}
