//! Property-based tests for `id_worlds::kitty_still` cell budget geometry,
//! gate short-circuiting, PNG passthrough vs resize/re-encode preference,
//! PPM P3 non-passthrough fitting, and content-addressed `lookup_still`.

use std::borrow::Cow;

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass, StillPayload};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES,
    StillLookupError, StillPrepError, StillSource, lookup_still, prepare_still,
};
use image::{ExtendedColorType, ImageEncoder as _};
use proptest::prelude::*;

fn gate_with(png: bool, rgba: bool, zlib: bool) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Png, png);
    gate.record_answer(PayloadClass::Rgba, rgba);
    gate.record_answer(PayloadClass::RgbaZlib, zlib);
    gate
}

fn encode_test_png(width: u32, height: u32, fill: [u8; 4]) -> Result<Vec<u8>, TestCaseError> {
    let pixel_count = usize::try_from(width)
        .ok()
        .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
        .ok_or_else(|| TestCaseError::fail("pixel count overflow"))?;
    let mut rgba = Vec::with_capacity(pixel_count.saturating_mul(4));
    for _ in 0..pixel_count {
        rgba.extend_from_slice(&fill);
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, width, height, ExtendedColorType::Rgba8)
        .map_err(|err| TestCaseError::fail(format!("encode_test_png failed: {err}")))?;
    Ok(out)
}

fn encode_test_ppm_p3(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut text = format!("P3\n{width} {height}\n255\n");
    for _ in 0..(width.saturating_mul(height)) {
        text.push_str(&format!("{} {} {} ", rgb[0], rgb[1], rgb[2]));
    }
    text.into_bytes()
}

struct SingleEntrySource {
    key: blake3::Hash,
    bytes: Vec<u8>,
}

impl StillSource for SingleEntrySource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        if *content == self.key {
            Some(Cow::Borrowed(&self.bytes))
        } else {
            None
        }
    }
}

proptest! {
    #[test]
    fn cell_budget_fallback_and_pixel_box_match_specification(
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
    fn closed_gate_short_circuits_before_inspecting_asset_or_budget(
        asset in prop::collection::vec(any::<u8>(), 0..64),
        columns in 0u16..16,
        rows in 0u16..16,
        kitty_enabled in any::<bool>(),
    ) {
        let gate = GraphicsGate::new(kitty_enabled);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: None,
        };
        let res = prepare_still(&asset, budget, &gate);
        prop_assert_eq!(res, Ok(None));
    }

    #[test]
    fn open_gate_rejects_empty_budget_empty_asset_and_unsupported_formats(
        zero_cols in any::<bool>(),
        other_dim in 0u16..20,
        garbage_tail in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let gate = gate_with(true, true, true);
        let empty_budget = if zero_cols {
            CellBudget {
                columns: 0,
                rows: other_dim,
                cell_px: None,
            }
        } else {
            CellBudget {
                columns: other_dim,
                rows: 0,
                cell_px: None,
            }
        };
        prop_assert_eq!(
            prepare_still(b"", empty_budget, &gate),
            Err(StillPrepError::EmptyBudget)
        );

        let valid_budget = CellBudget {
            columns: 4,
            rows: 4,
            cell_px: Some((10, 20)),
        };
        prop_assert_eq!(
            prepare_still(b"", valid_budget, &gate),
            Err(StillPrepError::EmptyAsset)
        );

        let mut unsupported = b"P1\n1 1\n0\n".to_vec();
        unsupported.extend_from_slice(&garbage_tail);
        prop_assert_eq!(
            prepare_still(&unsupported, valid_budget, &gate),
            Err(StillPrepError::NotPng)
        );
    }

    #[test]
    fn png_prepare_still_honors_passthrough_bounds_and_class_precedence(
        width in 1u32..40,
        height in 1u32..40,
        columns in 1u16..8,
        rows in 1u16..8,
        cell_w in 4u16..20,
        cell_h in 4u16..20,
        accepts_png in any::<bool>(),
        accepts_rgba in any::<bool>(),
        accepts_zlib in any::<bool>(),
        fill in any::<[u8; 4]>(),
    ) {
        let png = encode_test_png(width, height, fill)?;
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };
        let gate = gate_with(accepts_png, accepts_rgba, accepts_zlib);

        let prepared_opt = prepare_still(&png, budget, &gate)
            .map_err(|err| TestCaseError::fail(format!("prepare_still failed: {err}")))?;

        if !(accepts_png || accepts_rgba || accepts_zlib) {
            prop_assert!(prepared_opt.is_none());
            return Ok(());
        }

        let Some(prepared) = prepared_opt else {
            return Err(TestCaseError::fail("expected Some(PreparedStill) for open gate"));
        };

        let (box_w, box_h) = budget.pixel_box();
        prop_assert!(prepared.width() >= 1);
        prop_assert!(prepared.height() >= 1);
        prop_assert!(prepared.width() <= width);
        prop_assert!(prepared.height() <= height);
        prop_assert!(prepared.width() <= box_w);
        prop_assert!(prepared.height() <= box_h);
        prop_assert!(prepared.columns() >= 1 && prepared.columns() <= columns);
        prop_assert!(prepared.rows() >= 1 && prepared.rows() <= rows);

        let placement = prepared.placement();
        prop_assert_eq!(placement.columns, Some(prepared.columns()));
        prop_assert_eq!(placement.rows, Some(prepared.rows()));

        let fits_unchanged = width <= box_w && height <= box_h;
        if fits_unchanged && accepts_png {
            prop_assert!(prepared.is_passthrough());
            prop_assert_eq!(prepared.width(), width);
            prop_assert_eq!(prepared.height(), height);
            match prepared.payload() {
                StillPayload::Png(bytes) => prop_assert_eq!(bytes, png.as_slice()),
                StillPayload::Rgba { .. } => {
                    return Err(TestCaseError::fail("expected PNG passthrough payload"));
                }
            }
        } else {
            prop_assert!(!prepared.is_passthrough());
            let expected_rgba_len = usize::try_from(prepared.width())
                .ok()
                .and_then(|w| usize::try_from(prepared.height()).ok().and_then(|h| w.checked_mul(h)))
                .and_then(|px| px.checked_mul(4))
                .ok_or_else(|| TestCaseError::fail("rgba len overflow"))?;

            match prepared.payload() {
                StillPayload::Rgba {
                    data,
                    width: pw,
                    height: ph,
                    compress,
                } => {
                    prop_assert!(accepts_zlib || accepts_rgba);
                    prop_assert_eq!(compress, accepts_zlib);
                    prop_assert_eq!(pw, prepared.width());
                    prop_assert_eq!(ph, prepared.height());
                    prop_assert_eq!(data.len(), expected_rgba_len);
                }
                StillPayload::Png(reencoded) => {
                    prop_assert!(accepts_png && !accepts_rgba && !accepts_zlib);
                    prop_assert!(reencoded.starts_with(b"\x89PNG\r\n\x1a\n"));
                }
            }
        }
    }

    #[test]
    fn ppm_p3_never_passes_through_and_fits_budget(
        width in 1u32..14,
        height in 1u32..14,
        columns in 1u16..6,
        rows in 1u16..6,
        rgb in any::<[u8; 3]>(),
    ) {
        let ppm = encode_test_ppm_p3(width, height, rgb);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((8, 8)),
        };
        let gate = gate_with(true, false, false);

        let prepared = prepare_still(&ppm, budget, &gate)
            .map_err(|err| TestCaseError::fail(format!("prepare_still ppm failed: {err}")))?
            .ok_or_else(|| TestCaseError::fail("expected Some(PreparedStill) for ppm"))?;

        let (box_w, box_h) = budget.pixel_box();
        prop_assert!(!prepared.is_passthrough());
        prop_assert!(prepared.width() <= width.min(box_w));
        prop_assert!(prepared.height() <= height.min(box_h));
        prop_assert!(matches!(prepared.payload(), StillPayload::Png(_)));
    }

    #[test]
    fn lookup_still_enforces_missing_hash_integrity_and_size_cap(
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<prop::sample::Index>(),
    ) {
        let hash = blake3::hash(&payload);
        let missing_hash = blake3::hash(b"definitely-different-missing-content-id");

        let valid_source = SingleEntrySource {
            key: hash,
            bytes: payload.clone(),
        };
        let looked_up = lookup_still(&valid_source, &hash);
        prop_assert_eq!(
            looked_up.as_deref(),
            Ok(payload.as_slice())
        );
        if missing_hash != hash {
            prop_assert_eq!(
                lookup_still(&valid_source, &missing_hash),
                Err(StillLookupError::Missing(missing_hash))
            );
        }

        let mut tampered = payload;
        let idx = flip_idx.index(tampered.len());
        tampered[idx] ^= 0xFF;
        let actual_hash = blake3::hash(&tampered);
        let bad_source = SingleEntrySource {
            key: hash,
            bytes: tampered,
        };
        prop_assert_eq!(
            lookup_still(&bad_source, &hash),
            Err(StillLookupError::HashMismatch {
                expected: hash,
                actual: actual_hash,
            })
        );
    }
}

#[test]
fn lookup_still_refuses_asset_over_max_asset_bytes() {
    let oversized = vec![0u8; MAX_ASSET_BYTES + 1];
    let key = blake3::hash(b"oversized-entry");
    let source = SingleEntrySource {
        key,
        bytes: oversized,
    };
    assert_eq!(
        lookup_still(&source, &key),
        Err(StillLookupError::TooLarge {
            content: key,
            len: MAX_ASSET_BYTES + 1,
        })
    );
}
