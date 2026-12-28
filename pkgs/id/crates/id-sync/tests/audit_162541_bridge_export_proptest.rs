//! Property-based tests for `id_sync::bridge_export`.
//!
//! Covers JSON wire round-trips and malformed-payload refusal for
//! `ExportObjectWire` and `ExportBlobWire`, `export_page_limit` clamping
//! and monotonicity across extreme `usize` boundaries, and `body_hash_hex`
//! determinism, formatting, and single-bit avalanche invariants.
//!
//! Refs #29830.

use id_sync::bridge::{BridgeLimits, body_hash_hex};
use id_sync::bridge_export::{
    ExportBlobWire, ExportObjectWire, MAX_EXPORT_PAGE, export_page_limit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ExportObjectWire` and `ExportBlobWire` round-trip losslessly through
    /// JSON, and invalid JSON inputs are rejected cleanly without panicking.
    #[test]
    fn prop_export_wire_json_roundtrip_and_malformed_rejection(
        hash in "[0-9a-f]{64}",
        signer in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        blob_refs in prop::collection::vec("[0-9a-f]{64}", 0..=8),
        obj_bytes in prop::collection::vec(any::<u8>(), 0..=256),
        blob_bytes in prop::collection::vec(any::<u8>(), 0..=256),
        garbage in "[\\x20-\\x7e]{0,64}",
    ) {
        let obj = ExportObjectWire {
            hash: hash.clone(),
            signer,
            signature,
            blob_refs,
            bytes: obj_bytes,
        };
        let obj_json = serde_json::to_string(&obj)
            .map_err(|err| TestCaseError::fail(format!("object serialize failed: {err}")))?;
        let decoded_obj: ExportObjectWire = serde_json::from_str(&obj_json)
            .map_err(|err| TestCaseError::fail(format!("object deserialize failed: {err}")))?;
        prop_assert_eq!(decoded_obj.hash, obj.hash);
        prop_assert_eq!(decoded_obj.signer, obj.signer);
        prop_assert_eq!(decoded_obj.signature, obj.signature);
        prop_assert_eq!(decoded_obj.blob_refs, obj.blob_refs);
        prop_assert_eq!(decoded_obj.bytes, obj.bytes);

        let blob = ExportBlobWire {
            hash,
            bytes: blob_bytes,
        };
        let blob_json = serde_json::to_string(&blob)
            .map_err(|err| TestCaseError::fail(format!("blob serialize failed: {err}")))?;
        let decoded_blob: ExportBlobWire = serde_json::from_str(&blob_json)
            .map_err(|err| TestCaseError::fail(format!("blob deserialize failed: {err}")))?;
        prop_assert_eq!(decoded_blob.hash, blob.hash);
        prop_assert_eq!(decoded_blob.bytes, blob.bytes);

        let broken = format!("not-json-{garbage}");
        prop_assert!(serde_json::from_str::<ExportObjectWire>(&broken).is_err());
        prop_assert!(serde_json::from_str::<ExportBlobWire>(&broken).is_err());
    }

    /// `export_page_limit` always clamps into `1..=MAX_EXPORT_PAGE`, never
    /// overflows or divides by zero on extreme inputs, and is monotone in both
    /// response budget (non-decreasing) and per-event budget (non-increasing).
    #[test]
    fn prop_export_page_limit_bounds_extremes_and_monotonicity(
        ev_a in any::<usize>(),
        ev_b in any::<usize>(),
        resp_a in any::<usize>(),
        resp_b in any::<usize>(),
    ) {
        let (ev_lo, ev_hi) = if ev_a <= ev_b { (ev_a, ev_b) } else { (ev_b, ev_a) };
        let (resp_lo, resp_hi) = if resp_a <= resp_b {
            (resp_a, resp_b)
        } else {
            (resp_b, resp_a)
        };

        let limits_lo = BridgeLimits {
            max_event_bytes: ev_lo,
            ..BridgeLimits::default()
        };
        let limits_hi = BridgeLimits {
            max_event_bytes: ev_hi,
            ..BridgeLimits::default()
        };

        let p_lo_lo = export_page_limit(&limits_lo, resp_lo);
        let p_lo_hi = export_page_limit(&limits_lo, resp_hi);
        let p_hi_hi = export_page_limit(&limits_hi, resp_hi);

        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&p_lo_lo));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&p_lo_hi));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&p_hi_hi));
        prop_assert!(p_lo_lo <= p_lo_hi);
        prop_assert!(p_hi_hi <= p_lo_hi);

        let zero_limits = BridgeLimits {
            max_event_bytes: 0,
            ..BridgeLimits::default()
        };
        let max_limits = BridgeLimits {
            max_event_bytes: usize::MAX,
            ..BridgeLimits::default()
        };
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&export_page_limit(&zero_limits, 0)));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&export_page_limit(&zero_limits, usize::MAX)));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&export_page_limit(&max_limits, 0)));
        prop_assert!((1..=MAX_EXPORT_PAGE).contains(&export_page_limit(&max_limits, usize::MAX)));
    }

    /// `body_hash_hex` is deterministic, emits 64 lowercase hex characters,
    /// and changes when any single bit of a non-empty payload is flipped.
    #[test]
    fn prop_body_hash_hex_format_determinism_and_bit_avalanche(
        mut payload in prop::collection::vec(any::<u8>(), 1..=256),
        flip_idx in any::<usize>(),
        bit in 0_u8..8_u8,
    ) {
        let h1 = body_hash_hex(&payload);
        let h2 = body_hash_hex(&payload);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);
        prop_assert!(h1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let idx = flip_idx % payload.len();
        payload[idx] ^= 1_u8 << bit;
        let h_flipped = body_hash_hex(&payload);
        prop_assert_ne!(h1, h_flipped);
    }
}
