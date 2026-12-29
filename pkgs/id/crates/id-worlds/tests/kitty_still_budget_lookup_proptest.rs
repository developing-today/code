//! Complementary property-based tests for `id_worlds::kitty_still` (Refs #20785).
//!
//! Covers `CellBudget` fallback and saturating `pixel_box()`, `prepare_still` empty-gate
//! short-circuiting and header error gates, binary `P6` PPM aspect-preserving fitting and
//! payload-class priority (`RgbaZlib` > `Rgba` > re-encoded `Png`), and `lookup_still`
//! content-addressed integrity checks (`Missing`, `TooLarge`, `HashMismatch`, exact match).

use std::borrow::Cow;
use std::collections::HashMap;

use id_worlds::kitty_graphics::{GraphicsGate, MAX_STILL_PIXELS, PayloadClass, StillPayload};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES, StillLookupError,
    StillPrepError, StillSource, lookup_still, prepare_still,
};
use proptest::prelude::*;

fn gate_with(classes: &[PayloadClass]) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    for class in PayloadClass::ALL {
        gate.record_answer(class, classes.contains(&class));
    }
    gate
}

fn make_p6_ppm(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let header = format!("P6\n{width} {height}\n255\n");
    let pixels = usize::try_from(width)
        .unwrap_or(0)
        .saturating_mul(usize::try_from(height).unwrap_or(0));
    let mut out = Vec::with_capacity(header.len().saturating_add(pixels.saturating_mul(3)));
    out.extend_from_slice(header.as_bytes());
    for _ in 0..pixels {
        out.extend_from_slice(&rgb);
    }
    out
}

struct MapStillSource {
    blobs: HashMap<blake3::Hash, Vec<u8>>,
}

impl StillSource for MapStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.blobs
            .get(content)
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

proptest! {
    #[test]
    fn prop_cell_budget_fallback_and_pixel_box_invariants(
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in proptest::option::of((any::<u16>(), any::<u16>())),
    ) {
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let (cw, ch) = budget.cell_size();
        match cell_px {
            Some((w, h)) if w > 0 && h > 0 => {
                prop_assert_eq!(cw, u32::from(w));
                prop_assert_eq!(ch, u32::from(h));
            }
            _ => {
                prop_assert_eq!(cw, u32::from(FALLBACK_CELL_WIDTH_PX));
                prop_assert_eq!(ch, u32::from(FALLBACK_CELL_HEIGHT_PX));
            }
        }
        let (bw, bh) = budget.pixel_box();
        prop_assert_eq!(bw, u32::from(columns).saturating_mul(cw));
        prop_assert_eq!(bh, u32::from(rows).saturating_mul(ch));
    }

    #[test]
    fn prop_prepare_still_empty_gate_short_circuits_and_rejects_bad_inputs(
        garbage in prop::collection::vec(0x20u8..0x7fu8, 1..64),
        cols in 1u16..40u16,
        rows in 1u16..20u16,
    ) {
        let none_gate = gate_with(&[]);
        let zero_budget = CellBudget {
            columns: 0,
            rows: 0,
            cell_px: None,
        };
        // Empty gate returns Ok(None) before checking budget or asset bytes.
        prop_assert_eq!(prepare_still(&[], zero_budget, &none_gate), Ok(None));
        prop_assert_eq!(prepare_still(&garbage, zero_budget, &none_gate), Ok(None));

        let png_gate = gate_with(&[PayloadClass::Png]);
        // Zero columns or rows returns EmptyBudget.
        prop_assert_eq!(
            prepare_still(&garbage, zero_budget, &png_gate),
            Err(StillPrepError::EmptyBudget)
        );
        prop_assert_eq!(
            prepare_still(
                &garbage,
                CellBudget {
                    columns: cols,
                    rows: 0,
                    cell_px: None,
                },
                &png_gate,
            ),
            Err(StillPrepError::EmptyBudget)
        );

        let valid_budget = CellBudget {
            columns: cols,
            rows,
            cell_px: None,
        };
        // Empty asset returns EmptyAsset.
        prop_assert_eq!(
            prepare_still(&[], valid_budget, &png_gate),
            Err(StillPrepError::EmptyAsset)
        );

        // Printable ASCII that does not start with P3/P6/BM is rejected as NotPng.
        if !garbage.starts_with(b"P3") && !garbage.starts_with(b"P6") && !garbage.starts_with(b"BM") {
            prop_assert_eq!(
                prepare_still(&garbage, valid_budget, &png_gate),
                Err(StillPrepError::NotPng)
            );
        }
    }

    #[test]
    fn prop_prepare_still_p6_ppm_respects_bounds_and_payload_priority(
        src_w in 1u32..48u32,
        src_h in 1u32..48u32,
        cols in 1u16..10u16,
        rows in 1u16..10u16,
        cell_w in 4u16..16u16,
        cell_h in 4u16..24u16,
        rgb in any::<[u8; 3]>(),
    ) {
        let ppm = make_p6_ppm(src_w, src_h, rgb);
        let budget = CellBudget {
            columns: cols,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };
        let (box_w, box_h) = budget.pixel_box();

        // 1. All classes accepted -> prefers RgbaZlib (compress: true), never passthrough for PPM.
        let all_gate = gate_with(&[PayloadClass::Png, PayloadClass::Rgba, PayloadClass::RgbaZlib]);
        let prepared_zlib = prepare_still(&ppm, budget, &all_gate)
            .map_err(|e| TestCaseError::fail(format!("all_gate failed: {e}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some(PreparedStill)"))?;

        prop_assert!(!prepared_zlib.is_passthrough());
        prop_assert!(prepared_zlib.width() >= 1 && prepared_zlib.width() <= src_w && prepared_zlib.width() <= box_w);
        prop_assert!(prepared_zlib.height() >= 1 && prepared_zlib.height() <= src_h && prepared_zlib.height() <= box_h);
        prop_assert!(u64::from(prepared_zlib.width()).saturating_mul(u64::from(prepared_zlib.height())) <= MAX_STILL_PIXELS);
        prop_assert!(prepared_zlib.columns() >= 1 && prepared_zlib.columns() <= cols);
        prop_assert!(prepared_zlib.rows() >= 1 && prepared_zlib.rows() <= rows);

        let placement = prepared_zlib.placement();
        prop_assert_eq!(placement.columns, Some(prepared_zlib.columns()));
        prop_assert_eq!(placement.rows, Some(prepared_zlib.rows()));

        match prepared_zlib.payload() {
            StillPayload::Rgba { data, width, height, compress } => {
                prop_assert!(compress);
                prop_assert_eq!(width, prepared_zlib.width());
                prop_assert_eq!(height, prepared_zlib.height());
                let expected_len = usize::try_from(width)
                    .unwrap_or(0)
                    .saturating_mul(usize::try_from(height).unwrap_or(0))
                    .saturating_mul(4);
                prop_assert_eq!(data.len(), expected_len);
            }
            StillPayload::Png(_) => return Err(TestCaseError::fail("expected RgbaZlib payload")),
        }

        // 2. Only Rgba + Png accepted -> selects uncompressed Rgba (compress: false).
        let rgba_gate = gate_with(&[PayloadClass::Png, PayloadClass::Rgba]);
        let prepared_rgba = prepare_still(&ppm, budget, &rgba_gate)
            .map_err(|e| TestCaseError::fail(format!("rgba_gate failed: {e}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some(PreparedStill)"))?;
        prop_assert!(matches!(
            prepared_rgba.payload(),
            StillPayload::Rgba { compress: false, .. }
        ), "expected StillPayload::Rgba");

        // 3. Only Png accepted -> re-encodes PPM as owned PNG (not passthrough).
        let png_only_gate = gate_with(&[PayloadClass::Png]);
        let prepared_png = prepare_still(&ppm, budget, &png_only_gate)
            .map_err(|e| TestCaseError::fail(format!("png_only_gate failed: {e}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some(PreparedStill)"))?;
        prop_assert!(!prepared_png.is_passthrough());
        match prepared_png.payload() {
            StillPayload::Png(bytes) => {
                prop_assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
            StillPayload::Rgba { .. } => return Err(TestCaseError::fail("expected re-encoded PNG")),
        }
    }

    #[test]
    fn prop_lookup_still_enforces_missing_hash_match_and_size_cap(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        extra_byte in any::<u8>(),
    ) {
        let good_hash = blake3::hash(&payload);
        let missing_hash = blake3::hash(b"definitely-not-stored-here");

        let mut bad_payload = payload.clone();
        bad_payload[0] ^= 0xff;
        let bad_key = blake3::hash(&[extra_byte, 0x42, 0x99]);
        let actual_bad_hash = blake3::hash(&bad_payload);
        prop_assume!(bad_key != actual_bad_hash);
        prop_assume!(missing_hash != good_hash && missing_hash != bad_key);

        let oversized_key = blake3::hash(b"oversized-still-entry");
        prop_assume!(oversized_key != good_hash && oversized_key != bad_key && oversized_key != missing_hash);

        let mut blobs = HashMap::new();
        blobs.insert(good_hash, payload.clone());
        blobs.insert(bad_key, bad_payload);
        blobs.insert(oversized_key, vec![0u8; MAX_ASSET_BYTES.saturating_add(1)]);
        let source = MapStillSource { blobs };

        // Exact hash match succeeds and returns identical bytes.
        let found = lookup_still(&source, &good_hash)
            .map_err(|e| TestCaseError::fail(format!("good lookup failed: {e}")))?;
        prop_assert_eq!(found.as_ref(), payload.as_slice());

        // Missing content returns Missing(missing_hash).
        prop_assert_eq!(
            lookup_still(&source, &missing_hash),
            Err(StillLookupError::Missing(missing_hash))
        );

        // Mismatched bytes return HashMismatch { expected, actual }.
        prop_assert_eq!(
            lookup_still(&source, &bad_key),
            Err(StillLookupError::HashMismatch {
                expected: bad_key,
                actual: actual_bad_hash,
            })
        );

        // Oversized bytes return TooLarge before hashing.
        prop_assert_eq!(
            lookup_still(&source, &oversized_key),
            Err(StillLookupError::TooLarge {
                content: oversized_key,
                len: MAX_ASSET_BYTES.saturating_add(1),
            })
        );
    }
}
