//! Property-based tests for `kitty_still` cell budgets, gate short-circuiting,
//! asset validation, and fitted P6 PPM preparation (Refs #20785).

#![allow(missing_docs, clippy::unwrap_used, clippy::expect_used)]

use std::borrow::Cow;
use std::collections::HashMap;

use id_worlds::kitty_graphics::{GraphicsGate, MAX_STILL_PIXELS, PayloadClass, StillPayload};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillLookupError, StillPrepError,
    StillSource, lookup_still, prepare_still,
};
use image::{ExtendedColorType, ImageEncoder as _};
use proptest::prelude::*;

fn make_p6_ppm(width: u32, height: u32, fill: [u8; 3]) -> Vec<u8> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    let pixels = (width as usize).saturating_mul(height as usize);
    out.reserve(pixels.saturating_mul(3));
    for _ in 0..pixels {
        out.extend_from_slice(&fill);
    }
    out
}

fn rgba_gate() -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Rgba, true);
    gate
}

fn make_gate(png: bool, rgba: bool, zlib: bool) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Png, png);
    gate.record_answer(PayloadClass::Rgba, rgba);
    gate.record_answer(PayloadClass::RgbaZlib, zlib);
    gate
}

fn make_png(width: u32, height: u32, seed: u8) -> Vec<u8> {
    let capacity = usize::try_from(width)
        .unwrap_or(0)
        .saturating_mul(usize::try_from(height).unwrap_or(0))
        .saturating_mul(4);
    let mut rgba = Vec::with_capacity(capacity);
    for y in 0..height {
        for x in 0..width {
            rgba.extend_from_slice(&[
                seed.wrapping_add(u8::try_from(x).unwrap_or(u8::MAX)),
                seed.wrapping_add(u8::try_from(y).unwrap_or(u8::MAX)),
                128,
                255,
            ]);
        }
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, width, height, ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn make_ppm_p6_gradient(width: u32, height: u32, seed: u8) -> Vec<u8> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    for y in 0..height {
        for x in 0..width {
            out.push(seed.wrapping_add(u8::try_from(x).unwrap_or(u8::MAX)));
            out.push(seed.wrapping_add(u8::try_from(y).unwrap_or(u8::MAX)));
            out.push(64);
        }
    }
    out
}

#[derive(Debug)]
struct MapSource(HashMap<blake3::Hash, Vec<u8>>);

impl StillSource for MapSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.0.get(content).map(|v| Cow::Borrowed(v.as_slice()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_cell_budget_size_and_pixel_box_fallbacks(
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop::option::of((any::<u16>(), any::<u16>())),
    ) {
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let expected_cell = match cell_px {
            Some((w, h)) if w > 0 && h > 0 => (u32::from(w), u32::from(h)),
            _ => (
                u32::from(FALLBACK_CELL_WIDTH_PX),
                u32::from(FALLBACK_CELL_HEIGHT_PX),
            ),
        };
        prop_assert_eq!(budget.cell_size(), expected_cell);
        prop_assert_eq!(
            budget.pixel_box(),
            (
                u32::from(columns).saturating_mul(expected_cell.0),
                u32::from(rows).saturating_mul(expected_cell.1),
            )
        );
    }

    #[test]
    fn prop_prepare_still_returns_none_when_gate_accepts_nothing(
        asset in prop::collection::vec(any::<u8>(), 0..=64),
        columns in any::<u16>(),
        rows in any::<u16>(),
    ) {
        let gate = GraphicsGate::new(false);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: None,
        };
        let result = prepare_still(&asset, budget, &gate);
        prop_assert_eq!(result, Ok(None));
    }

    #[test]
    fn prop_prepare_still_rejects_empty_budget_and_non_image_bytes(
        bad_ascii in "[a-z0-9]{1,32}",
        zero_cols in any::<bool>(),
        non_zero in 1u16..=64u16,
    ) {
        let gate = rgba_gate();
        let empty_budget = CellBudget {
            columns: if zero_cols { 0 } else { non_zero },
            rows: if zero_cols { non_zero } else { 0 },
            cell_px: None,
        };
        prop_assert_eq!(
            prepare_still(bad_ascii.as_bytes(), empty_budget, &gate),
            Err(StillPrepError::EmptyBudget)
        );

        let valid_budget = CellBudget {
            columns: non_zero,
            rows: non_zero,
            cell_px: None,
        };
        prop_assert_eq!(
            prepare_still(&[], valid_budget, &gate),
            Err(StillPrepError::EmptyAsset)
        );
        prop_assert_eq!(
            prepare_still(bad_ascii.as_bytes(), valid_budget, &gate),
            Err(StillPrepError::NotPng)
        );
    }

    #[test]
    fn prop_prepare_still_fits_valid_p6_ppm_within_budget_and_never_enlarges(
        src_w in 1u32..=24u32,
        src_h in 1u32..=24u32,
        columns in 1u16..=16u16,
        rows in 1u16..=16u16,
        cell_px in prop::option::of((1u16..=20u16, 1u16..=20u16)),
        fill in any::<[u8; 3]>(),
    ) {
        let asset = make_p6_ppm(src_w, src_h, fill);
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let (box_w, box_h) = budget.pixel_box();
        let gate = rgba_gate();

        let Ok(Some(still)) = prepare_still(&asset, budget, &gate) else {
            return Err(TestCaseError::fail("prepare_still failed on valid P6 PPM"));
        };

        prop_assert!(still.width() >= 1 && still.height() >= 1);
        prop_assert!(still.width() <= src_w && still.height() <= src_h);
        prop_assert!(still.width() <= box_w && still.height() <= box_h);
        prop_assert!(u64::from(still.width()) * u64::from(still.height()) <= MAX_STILL_PIXELS);
        prop_assert!(still.columns() >= 1 && still.columns() <= columns);
        prop_assert!(still.rows() >= 1 && still.rows() <= rows);
        prop_assert!(!still.is_passthrough());

        let placement = still.placement();
        prop_assert_eq!(placement.columns, Some(still.columns()));
        prop_assert_eq!(placement.rows, Some(still.rows()));
    }
}

// Union-merged divergent patch tests (id-worlds-kitty-still-proptest-v1):
// PNG prepare/payload priority, PPM payload class, and lookup_still
// missing/BLAKE3-integrity enforcement not covered above.
proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn png_prepare_invariants_and_payload_priority(
        src_w in 1u32..=32,
        src_h in 1u32..=32,
        cols in 1u16..=8,
        rows in 1u16..=8,
        cell_w in 4u16..=16,
        cell_h in 4u16..=16,
        png_ok in any::<bool>(),
        rgba_ok in any::<bool>(),
        zlib_ok in any::<bool>(),
        seed in any::<u8>(),
    ) {
        prop_assume!(png_ok || rgba_ok || zlib_ok);
        let asset = make_png(src_w, src_h, seed);
        let budget = CellBudget {
            columns: cols,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };
        let gate = make_gate(png_ok, rgba_ok, zlib_ok);
        let prepared = prepare_still(&asset, budget, &gate).unwrap().unwrap();

        let (box_w, box_h) = budget.pixel_box();
        // Never enlarged, always >= 1x1, always within pixel box & pixel cap.
        prop_assert!(prepared.width() >= 1 && prepared.width() <= src_w);
        prop_assert!(prepared.height() >= 1 && prepared.height() <= src_h);
        prop_assert!(prepared.width() <= box_w);
        prop_assert!(prepared.height() <= box_h);
        prop_assert!(u64::from(prepared.width()) * u64::from(prepared.height()) <= MAX_STILL_PIXELS);
        prop_assert!(prepared.columns() >= 1 && prepared.columns() <= cols);
        prop_assert!(prepared.rows() >= 1 && prepared.rows() <= rows);
        let placement = prepared.placement();
        prop_assert_eq!(placement.columns, Some(prepared.columns()));
        prop_assert_eq!(placement.rows, Some(prepared.rows()));

        let fits_unchanged = src_w <= box_w && src_h <= box_h;
        if fits_unchanged && png_ok {
            prop_assert!(prepared.is_passthrough());
            prop_assert!(matches!(prepared.payload(), StillPayload::Png(b) if b == asset.as_slice()));
        } else {
            prop_assert!(!prepared.is_passthrough());
            match prepared.payload() {
                StillPayload::Rgba { data, width, height, compress } => {
                    prop_assert_eq!(width, prepared.width());
                    prop_assert_eq!(height, prepared.height());
                    let expected_len = usize::try_from(width)
                        .unwrap_or(0)
                        .saturating_mul(usize::try_from(height).unwrap_or(0))
                        .saturating_mul(4);
                    prop_assert_eq!(data.len(), expected_len);
                    prop_assert_eq!(compress, zlib_ok);
                    prop_assert!(zlib_ok || rgba_ok);
                }
                StillPayload::Png(bytes) => {
                    prop_assert!(png_ok && !rgba_ok && !zlib_ok);
                    prop_assert!(!bytes.is_empty());
                }
            }
        }
    }

    #[test]
    fn ppm_p6_never_passes_through_and_fits_budget(
        src_w in 1u32..=20,
        src_h in 1u32..=20,
        cols in 1u16..=6,
        rows in 1u16..=6,
        seed in any::<u8>(),
    ) {
        let asset = make_ppm_p6_gradient(src_w, src_h, seed);
        let budget = CellBudget {
            columns: cols,
            rows,
            cell_px: Some((8, 8)),
        };
        let gate = make_gate(true, true, true);
        let prepared = prepare_still(&asset, budget, &gate).unwrap().unwrap();
        let (box_w, box_h) = budget.pixel_box();
        prop_assert!(!prepared.is_passthrough());
        prop_assert!(prepared.width() >= 1 && prepared.width() <= src_w.min(box_w));
        prop_assert!(prepared.height() >= 1 && prepared.height() <= src_h.min(box_h));
        let is_zlib_rgba = matches!(
            prepared.payload(),
            StillPayload::Rgba { compress: true, .. }
        );
        prop_assert!(is_zlib_rgba);
    }

    #[test]
    fn lookup_still_enforces_missing_and_blake3_integrity(
        payload in prop::collection::vec(any::<u8>(), 1..128),
        flip_idx in any::<usize>(),
    ) {
        let hash = blake3::hash(&payload);
        let other_hash = blake3::hash(b"absent-key-sentinel");

        let mut map = HashMap::new();
        map.insert(hash, payload.clone());
        let src = MapSource(map);

        let found = lookup_still(&src, &hash).unwrap();
        prop_assert_eq!(found.as_ref(), payload.as_slice());

        if other_hash != hash {
            prop_assert_eq!(
                lookup_still(&src, &other_hash),
                Err(StillLookupError::Missing(other_hash))
            );
        }

        // Tamper one byte under the same key -> HashMismatch
        let mut tampered = payload;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= 0xFF;
        let actual = blake3::hash(&tampered);
        let mut bad_map = HashMap::new();
        bad_map.insert(hash, tampered);
        let bad_src = MapSource(bad_map);
        prop_assert_eq!(
            lookup_still(&bad_src, &hash),
            Err(StillLookupError::HashMismatch {
                expected: hash,
                actual,
            })
        );
    }
}
