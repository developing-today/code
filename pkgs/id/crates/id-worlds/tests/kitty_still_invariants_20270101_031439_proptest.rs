//! Property-based invariant tests for `kitty_still` (#20785).
//!
//! Exercises `CellBudget` fallback and pixel-box sizing, `lookup_still`
//! BLAKE3 content-integrity verification and error refusals, and
//! `prepare_still` gate short-circuiting, budget/header refusals, and
//! fitted PPM bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::borrow::Cow;
use std::collections::HashMap;

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillLookupError, StillPrepError,
    StillSource, lookup_still, prepare_still,
};
use proptest::prelude::*;

// Keyed by the hash's raw bytes: `blake3::Hash` is not `Ord`, so it
// cannot key a `BTreeMap`.
struct MapStillSource {
    blobs: HashMap<[u8; 32], Vec<u8>>,
}

impl StillSource for MapStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.blobs
            .get(content.as_bytes())
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

fn encode_ppm_p6(width: u16, height: u16, rgb: [u8; 3]) -> Vec<u8> {
    let header = format!("P6\n{width} {height}\n255\n");
    let pixels = usize::from(width) * usize::from(height);
    let mut out = Vec::with_capacity(header.len() + pixels * 3);
    out.extend_from_slice(header.as_bytes());
    for _ in 0..pixels {
        out.extend_from_slice(&rgb);
    }
    out
}

proptest! {
    #[test]
    fn cell_budget_size_fallback_and_pixel_box_saturation(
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
    fn lookup_still_integrity_missing_and_mismatch_refusal(
        payload in prop::collection::vec(any::<u8>(), 1..256),
        flip_idx in 0_usize..256_usize,
        flip_mask in 1_u8..=u8::MAX,
        missing_seed in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let expected_hash = blake3::hash(&payload);
        let mut blobs = HashMap::new();
        blobs.insert(*expected_hash.as_bytes(), payload.clone());
        let source = MapStillSource { blobs };

        let fetched = lookup_still(&source, &expected_hash);
        match fetched {
            Ok(bytes) => prop_assert_eq!(bytes.as_ref(), payload.as_slice()),
            Err(err) => prop_assert!(false, "valid content lookup must succeed, got {err:?}"),
        }

        let missing_hash = blake3::hash(&missing_seed);
        if missing_hash != expected_hash {
            prop_assert_eq!(
                lookup_still(&source, &missing_hash),
                Err(StillLookupError::Missing(missing_hash))
            );
        }

        let mut corrupted = payload;
        let idx = flip_idx % corrupted.len();
        corrupted[idx] ^= flip_mask;
        let actual_hash = blake3::hash(&corrupted);
        let mut bad_blobs = HashMap::new();
        bad_blobs.insert(*expected_hash.as_bytes(), corrupted);
        let bad_source = MapStillSource { blobs: bad_blobs };
        prop_assert_eq!(
            lookup_still(&bad_source, &expected_hash),
            Err(StillLookupError::HashMismatch {
                expected: expected_hash,
                actual: actual_hash,
            })
        );
    }

    #[test]
    fn prepare_still_gate_closed_budget_and_ppm_fit_bounds(
        width in 1_u16..=32_u16,
        height in 1_u16..=32_u16,
        rgb in any::<[u8; 3]>(),
        columns in 1_u16..=16_u16,
        rows in 1_u16..=16_u16,
        cell_w in 4_u16..=20_u16,
        cell_h in 4_u16..=24_u16,
        garbage in prop::collection::vec(0x20_u8..=0x7e_u8, 1..32)
            .prop_filter("not P3/P6/BM/PNG/GIF/RIFF", |b| {
                !b.starts_with(b"P3")
                    && !b.starts_with(b"P6")
                    && !b.starts_with(b"BM")
                    && !b.starts_with(&[0x89, b'P', b'N', b'G'])
                    && !b.starts_with(b"GIF")
                    && !b.starts_with(b"RIFF")
            }),
    ) {
        let ppm = encode_ppm_p6(width, height, rgb);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };

        // Closed gate short-circuits to Ok(None) before reading asset or budget.
        let closed_gate = GraphicsGate::new(false);
        prop_assert_eq!(
            prepare_still(
                &garbage,
                CellBudget {
                    columns: 0,
                    rows: 0,
                    cell_px: None,
                },
                &closed_gate,
            ),
            Ok(None)
        );

        let mut rgba_gate = GraphicsGate::new(true);
        rgba_gate.record_answer(PayloadClass::Rgba, true);

        // Zero budget refuses with EmptyBudget.
        prop_assert_eq!(
            prepare_still(
                &ppm,
                CellBudget {
                    columns: 0,
                    rows,
                    cell_px: Some((cell_w, cell_h)),
                },
                &rgba_gate,
            ),
            Err(StillPrepError::EmptyBudget)
        );

        // Empty asset refuses with EmptyAsset; non-image refuses with NotPng.
        prop_assert_eq!(prepare_still(&[], budget, &rgba_gate), Err(StillPrepError::EmptyAsset));
        prop_assert_eq!(prepare_still(&garbage, budget, &rgba_gate), Err(StillPrepError::NotPng));

        // Valid PPM fits within pixel_box and cell budget.
        let (box_w, box_h) = budget.pixel_box();
        match prepare_still(&ppm, budget, &rgba_gate) {
            Ok(Some(still)) => {
                prop_assert!(still.width() >= 1 && still.width() <= box_w);
                prop_assert!(still.height() >= 1 && still.height() <= box_h);
                prop_assert!(still.columns() >= 1 && still.columns() <= columns);
                prop_assert!(still.rows() >= 1 && still.rows() <= rows);
                prop_assert!(!still.is_passthrough());
                let placement = still.placement();
                prop_assert_eq!(placement.columns, Some(still.columns()));
                prop_assert_eq!(placement.rows, Some(still.rows()));
            }
            other => prop_assert!(false, "expected Ok(Some(PreparedStill)), got {other:?}"),
        }
    }
}
