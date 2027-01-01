//! Property-based edge tests for `id_worlds::kitty_still` (Refs #20785).

use std::borrow::Cow;
use std::collections::HashMap;

use image::{ExtendedColorType, ImageEncoder as _};
use proptest::prelude::*;

use id_worlds::kitty_graphics::{GraphicsGate, MAX_STILL_PIXELS, PayloadClass, StillPayload};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES, StillLookupError,
    StillPrepError, StillSource, lookup_still, prepare_still,
};

struct MapSource(HashMap<blake3::Hash, Vec<u8>>);

impl StillSource for MapSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.0
            .get(content)
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

fn gate_for(png: bool, rgba: bool, zlib: bool) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Png, png);
    gate.record_answer(PayloadClass::Rgba, rgba);
    gate.record_answer(PayloadClass::RgbaZlib, zlib);
    gate
}

fn build_ppm_p6(width: u32, height: u32, seed: u8) -> Vec<u8> {
    let mut out = format!("P6\n{width} {height}\n255\n").into_bytes();
    let count = usize::try_from(width.saturating_mul(height)).unwrap_or(0);
    for idx in 0..count {
        let low = u8::try_from(idx % 251).unwrap_or(0);
        out.extend_from_slice(&[seed.wrapping_add(low), low, seed]);
    }
    out
}

fn build_png(width: u32, height: u32, seed: u8) -> Result<Vec<u8>, TestCaseError> {
    let count = usize::try_from(width.saturating_mul(height))
        .map_err(|err| TestCaseError::fail(format!("pixel count conversion failed: {err}")))?;
    let mut rgba = Vec::with_capacity(count.saturating_mul(4));
    for idx in 0..count {
        let low = u8::try_from(idx % 251).unwrap_or(0);
        rgba.extend_from_slice(&[seed.wrapping_add(low), low, seed, 255]);
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|err| TestCaseError::fail(format!("PNG encode failed: {err}")))?;
    Ok(out)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn cell_budget_fallback_and_saturating_pixel_box(
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop::option::of((any::<u16>(), any::<u16>()))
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
    fn prepare_still_empty_gate_and_budget_error_precedence(
        columns in 0u16..8,
        rows in 0u16..8,
        garbage in prop::collection::vec(b'a'..=b'z', 1..64)
    ) {
        let empty_gate = gate_for(false, false, false);
        let any_budget = CellBudget {
            columns,
            rows,
            cell_px: None,
        };
        // Gate rejecting all classes short-circuits before reading asset or budget.
        prop_assert_eq!(prepare_still(&[], any_budget, &empty_gate), Ok(None));
        prop_assert_eq!(prepare_still(&garbage, any_budget, &empty_gate), Ok(None));

        let full_gate = gate_for(true, true, true);
        let zero_col = CellBudget {
            columns: 0,
            rows: rows.max(1),
            cell_px: None,
        };
        prop_assert_eq!(
            prepare_still(&garbage, zero_col, &full_gate),
            Err(StillPrepError::EmptyBudget)
        );

        let valid_budget = CellBudget {
            columns: columns.max(1),
            rows: rows.max(1),
            cell_px: None,
        };
        prop_assert_eq!(
            prepare_still(&[], valid_budget, &full_gate),
            Err(StillPrepError::EmptyAsset)
        );
        prop_assert_eq!(
            prepare_still(&garbage, valid_budget, &full_gate),
            Err(StillPrepError::NotPng)
        );
    }

    #[test]
    fn prepare_still_ppm_p6_conversion_geometry_and_payload_selection(
        src_w in 1u32..=20,
        src_h in 1u32..=20,
        seed in any::<u8>(),
        columns in 1u16..=8,
        rows in 1u16..=8,
        cell_px in prop::option::of((1u16..=12, 1u16..=12)),
        accepts_png in any::<bool>(),
        accepts_rgba in any::<bool>(),
        accepts_zlib in any::<bool>()
    ) {
        prop_assume!(accepts_png || accepts_rgba || accepts_zlib);
        let ppm = build_ppm_p6(src_w, src_h, seed);
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let gate = gate_for(accepts_png, accepts_rgba, accepts_zlib);
        let still = prepare_still(&ppm, budget, &gate)
            .map_err(|err| TestCaseError::fail(format!("prepare_still failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some(PreparedStill)"))?;

        prop_assert!(!still.is_passthrough());
        let (box_w, box_h) = budget.pixel_box();
        prop_assert!(still.width() >= 1 && still.width() <= src_w && still.width() <= box_w);
        prop_assert!(still.height() >= 1 && still.height() <= src_h && still.height() <= box_h);
        prop_assert!(u64::from(still.width()).saturating_mul(u64::from(still.height())) <= MAX_STILL_PIXELS);
        prop_assert!(still.columns() >= 1 && still.columns() <= columns);
        prop_assert!(still.rows() >= 1 && still.rows() <= rows);
        prop_assert_eq!(still.placement().columns, Some(still.columns()));
        prop_assert_eq!(still.placement().rows, Some(still.rows()));

        let expected_rgba_len = usize::try_from(
            still.width().saturating_mul(still.height()).saturating_mul(4),
        )
        .map_err(|err| TestCaseError::fail(format!("rgba len overflow: {err}")))?;
        match still.payload() {
            StillPayload::Rgba {
                data,
                width,
                height,
                compress,
            } => {
                prop_assert!(accepts_zlib || accepts_rgba);
                prop_assert_eq!(compress, accepts_zlib);
                prop_assert_eq!(width, still.width());
                prop_assert_eq!(height, still.height());
                prop_assert_eq!(data.len(), expected_rgba_len);
            }
            StillPayload::Png(bytes) => {
                prop_assert!(accepts_png && !accepts_zlib && !accepts_rgba);
                prop_assert!(!bytes.is_empty());
            }
        }
    }

    #[test]
    fn prepare_still_png_passthrough_vs_downscale_invariants(
        src_w in 4u32..=18,
        src_h in 4u32..=18,
        seed in any::<u8>()
    ) {
        let png = build_png(src_w, src_h, seed)?;
        let full_gate = gate_for(true, true, true);

        // Generous budget: PNG passes through untouched.
        let large_budget = CellBudget {
            columns: 10,
            rows: 10,
            cell_px: Some((10, 10)),
        };
        let passthrough = prepare_still(&png, large_budget, &full_gate)
            .map_err(|err| TestCaseError::fail(format!("passthrough failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some for passthrough"))?;
        prop_assert!(passthrough.is_passthrough());
        prop_assert_eq!(passthrough.payload(), StillPayload::Png(&png));
        prop_assert_eq!((passthrough.width(), passthrough.height()), (src_w, src_h));

        // Tighter budget (2x2 px box): must shrink and cannot pass through.
        let tiny_budget = CellBudget {
            columns: 2,
            rows: 2,
            cell_px: Some((1, 1)),
        };
        let shrunk = prepare_still(&png, tiny_budget, &full_gate)
            .map_err(|err| TestCaseError::fail(format!("downscale failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some for downscale"))?;
        prop_assert!(!shrunk.is_passthrough());
        prop_assert!(shrunk.width() >= 1 && shrunk.width() <= 2);
        prop_assert!(shrunk.height() >= 1 && shrunk.height() <= 2);
    }

    #[test]
    fn lookup_still_missing_mismatch_and_valid_roundtrip(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        other_payload in prop::collection::vec(any::<u8>(), 0..512)
    ) {
        let valid_hash = blake3::hash(&payload);
        let other_hash = blake3::hash(&other_payload);
        let missing_hash = blake3::hash(b"definitely-not-stored-in-map-source");

        let mut map = HashMap::new();
        map.insert(valid_hash, payload.clone());
        let source = MapSource(map);

        let found = lookup_still(&source, &valid_hash)
            .map_err(|err| TestCaseError::fail(format!("valid lookup_still failed: {err}")))?;
        prop_assert_eq!(found.as_ref(), payload.as_slice());

        if missing_hash != valid_hash {
            prop_assert_eq!(
                lookup_still(&source, &missing_hash),
                Err(StillLookupError::Missing(missing_hash))
            );
        }

        if other_hash != valid_hash {
            let mut tampered = HashMap::new();
            tampered.insert(valid_hash, other_payload);
            let bad_source = MapSource(tampered);
            prop_assert_eq!(
                lookup_still(&bad_source, &valid_hash),
                Err(StillLookupError::HashMismatch {
                    expected: valid_hash,
                    actual: other_hash,
                })
            );
        }
    }
}

#[test]
fn lookup_still_refuses_asset_over_max_bytes() {
    let oversized_len = MAX_ASSET_BYTES.saturating_add(1);
    let oversized = vec![0u8; oversized_len];
    let key = blake3::hash(b"oversized-entry");
    let mut map = HashMap::new();
    map.insert(key, oversized);
    let source = MapSource(map);
    assert_eq!(
        lookup_still(&source, &key),
        Err(StillLookupError::TooLarge {
            content: key,
            len: oversized_len,
        })
    );
}
