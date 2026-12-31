//! Additive property-based and boundary tests for `id_worlds::kitty_still`.
//!
//! Static audit batch `id-worlds-kitty-still-audit-082846-v1` (Refs #20785).

use std::borrow::Cow;

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass, StillPayload};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES, MAX_DECODE_ALLOC,
    MAX_SOURCE_PIXELS, StillLookupError, StillPrepError, StillSource, lookup_still, prepare_still,
};
use proptest::prelude::*;

struct SliceSource<'a>(Option<&'a [u8]>);

impl StillSource for SliceSource<'_> {
    fn still_asset(&self, _content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.0.map(Cow::Borrowed)
    }
}

fn build_gate(png: bool, rgba: bool, zlib: bool) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    gate.record_answer(PayloadClass::Png, png);
    gate.record_answer(PayloadClass::Rgba, rgba);
    gate.record_answer(PayloadClass::RgbaZlib, zlib);
    gate
}

fn build_ppm_p6(width: u32, height: u32, rgb: (u8, u8, u8)) -> Vec<u8> {
    let header = format!("P6\n{width} {height}\n255\n");
    let pixels = usize::try_from(width)
        .unwrap_or(1)
        .saturating_mul(usize::try_from(height).unwrap_or(1));
    let mut bytes = Vec::with_capacity(header.len().saturating_add(pixels.saturating_mul(3)));
    bytes.extend_from_slice(header.as_bytes());
    for _ in 0..pixels {
        bytes.push(rgb.0);
        bytes.push(rgb.1);
        bytes.push(rgb.2);
    }
    bytes
}

proptest! {
    #[test]
    fn prop_cell_budget_size_fallback_and_pixel_box_saturation(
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
    fn prop_lookup_still_verifies_blake3_and_rejects_mismatch_or_missing(
        payload in proptest::collection::vec(any::<u8>(), 0..256),
        flip_pos in any::<usize>(),
    ) {
        let hash = blake3::hash(&payload);
        let present = SliceSource(Some(&payload));
        let found = lookup_still(&present, &hash);
        prop_assert!(found.is_ok());
        if let Ok(bytes) = found {
            prop_assert_eq!(bytes.as_ref(), payload.as_slice());
        }

        let absent = SliceSource(None);
        prop_assert_eq!(
            lookup_still(&absent, &hash),
            Err(StillLookupError::Missing(hash))
        );

        if !payload.is_empty() {
            let mut altered = payload.clone();
            let idx = flip_pos % altered.len();
            if let Some(slot) = altered.get_mut(idx) {
                *slot ^= 0xff;
            }
            let wrong_expected = blake3::hash(&altered);
            prop_assert_ne!(wrong_expected, hash);
            prop_assert_eq!(
                lookup_still(&present, &wrong_expected),
                Err(StillLookupError::HashMismatch {
                    expected: wrong_expected,
                    actual: hash,
                })
            );
        }
    }

    #[test]
    fn prop_prepare_still_ppm_never_enlarges_fits_budget_and_honors_gate_preference(
        src_w in 1u32..=32,
        src_h in 1u32..=32,
        cols in 1u16..=8,
        rows in 1u16..=8,
        cell_w in 1u16..=12,
        cell_h in 1u16..=12,
        accept_png in any::<bool>(),
        accept_rgba in any::<bool>(),
        accept_zlib in any::<bool>(),
        rgb in (any::<u8>(), any::<u8>(), any::<u8>()),
    ) {
        let ppm = build_ppm_p6(src_w, src_h, rgb);
        let budget = CellBudget {
            columns: cols,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };
        let gate = build_gate(accept_png, accept_rgba, accept_zlib);
        let res = prepare_still(&ppm, budget, &gate);
        prop_assert!(res.is_ok(), "prepare_still failed on valid PPM: {res:?}");

        if !(accept_png || accept_rgba || accept_zlib) {
            prop_assert!(matches!(res, Ok(None)));
        } else if let Ok(Some(still)) = res {
            let (box_w, box_h) = budget.pixel_box();
            prop_assert!(still.width() >= 1 && still.width() <= src_w && still.width() <= box_w);
            prop_assert!(still.height() >= 1 && still.height() <= src_h && still.height() <= box_h);
            prop_assert!(still.columns() >= 1 && still.columns() <= cols);
            prop_assert!(still.rows() >= 1 && still.rows() <= rows);
            prop_assert!(!still.is_passthrough());

            let placement = still.placement();
            prop_assert_eq!(placement.columns, Some(still.columns()));
            prop_assert_eq!(placement.rows, Some(still.rows()));

            match still.payload() {
                StillPayload::Rgba { compress, width, height, data } => {
                    prop_assert!(accept_zlib || accept_rgba);
                    prop_assert_eq!(compress, accept_zlib);
                    prop_assert_eq!(width, still.width());
                    prop_assert_eq!(height, still.height());
                    let expected_len = usize::try_from(width)
                        .unwrap_or(0)
                        .saturating_mul(usize::try_from(height).unwrap_or(0))
                        .saturating_mul(4);
                    prop_assert_eq!(data.len(), expected_len);
                }
                StillPayload::Png(bytes) => {
                    prop_assert!(accept_png && !accept_rgba && !accept_zlib);
                    prop_assert!(!bytes.is_empty());
                }
            }
        }
    }

    #[test]
    fn prop_prepare_still_png_passthrough_when_unchanged_and_png_accepted(
        w in 1u32..=16,
        h in 1u32..=16,
        rgb in (any::<u8>(), any::<u8>(), any::<u8>()),
    ) {
        let ppm = build_ppm_p6(w, h, rgb);
        let generous = CellBudget {
            columns: 100,
            rows: 100,
            cell_px: Some((10, 10)),
        };
        let png_only = build_gate(true, false, false);
        let encoded = prepare_still(&ppm, generous, &png_only);
        prop_assert!(encoded.is_ok());

        if let Ok(Some(still_png)) = encoded
            && let StillPayload::Png(png_bytes) = still_png.payload()
        {
            let owned_png = png_bytes.to_vec();
            let all_gate = build_gate(true, true, true);
            let passthrough = prepare_still(&owned_png, generous, &all_gate);
            prop_assert!(passthrough.is_ok());
            if let Ok(Some(still)) = passthrough {
                prop_assert!(still.is_passthrough());
                prop_assert_eq!(still.width(), w);
                prop_assert_eq!(still.height(), h);
                prop_assert!(matches!(
                    still.payload(),
                    StillPayload::Png(out) if out == owned_png.as_slice()
                ));
            }
        }
    }
}

#[test]
fn boundary_prepare_still_rejects_empty_oversized_unknown_format_and_empty_budget() {
    let closed_gate = build_gate(false, false, false);
    let zero_budget = CellBudget {
        columns: 0,
        rows: 0,
        cell_px: None,
    };
    // Closed gate returns Ok(None) before inspecting budget or asset.
    assert_eq!(prepare_still(&[], zero_budget, &closed_gate), Ok(None));

    let open_gate = build_gate(true, true, true);
    let valid_budget = CellBudget {
        columns: 10,
        rows: 10,
        cell_px: Some((10, 20)),
    };

    assert_eq!(
        prepare_still(&[], zero_budget, &open_gate),
        Err(StillPrepError::EmptyBudget)
    );
    assert_eq!(
        prepare_still(
            &[],
            CellBudget {
                columns: 10,
                rows: 0,
                cell_px: None,
            },
            &open_gate,
        ),
        Err(StillPrepError::EmptyBudget)
    );
    assert_eq!(
        prepare_still(&[], valid_budget, &open_gate),
        Err(StillPrepError::EmptyAsset)
    );

    let oversized = vec![0u8; MAX_ASSET_BYTES.saturating_add(1)];
    assert_eq!(
        prepare_still(&oversized, valid_budget, &open_gate),
        Err(StillPrepError::AssetTooLarge(oversized.len()))
    );

    assert_eq!(
        prepare_still(b"not an image at all", valid_budget, &open_gate),
        Err(StillPrepError::NotPng)
    );
    // P5 (PGM grayscale) is not P3 or P6, so must be rejected as NotPng.
    assert_eq!(
        prepare_still(b"P5\n1 1\n255\n\x00", valid_budget, &open_gate),
        Err(StillPrepError::NotPng)
    );
}

#[test]
fn boundary_lookup_still_rejects_oversized_before_hashing() {
    let oversized = vec![0x55u8; MAX_ASSET_BYTES.saturating_add(1)];
    let source = SliceSource(Some(&oversized));
    let requested = blake3::hash(b"irrelevant-content-id");

    assert_eq!(
        lookup_still(&source, &requested),
        Err(StillLookupError::TooLarge {
            content: requested,
            len: oversized.len(),
        })
    );

    assert_eq!(MAX_SOURCE_PIXELS, 16_777_216);
    assert_eq!(MAX_DECODE_ALLOC, 96 * 1024 * 1024);
    assert_eq!(FALLBACK_CELL_WIDTH_PX, 10);
    assert_eq!(FALLBACK_CELL_HEIGHT_PX, 20);
}
