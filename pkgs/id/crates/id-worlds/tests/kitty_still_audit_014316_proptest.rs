//! Property-based audit tests for `id_worlds::kitty_still`.
//!
//! Producer run: `20261228-014316` (`Gemini`, generic runtime name only).
//! Verifies `CellBudget` geometry, `prepare_still` gating/format/sizing
//! invariants over generated PPM assets, and `lookup_still` integrity checks.

use std::borrow::Cow;

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass, StillPayload};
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

fn make_p6_ppm(width: u16, height: u16, r: u8, g: u8, b: u8) -> Vec<u8> {
    let header = format!("P6\n{width} {height}\n255\n");
    let pixels = usize::from(width) * usize::from(height);
    let mut out = Vec::with_capacity(header.len() + pixels * 3);
    out.extend_from_slice(header.as_bytes());
    for _ in 0..pixels {
        out.extend_from_slice(&[r, g, b]);
    }
    out
}

struct SingleStill {
    expected: blake3::Hash,
    bytes: Vec<u8>,
}

impl StillSource for SingleStill {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        if *content == self.expected {
            Some(Cow::Borrowed(&self.bytes))
        } else {
            None
        }
    }
}

proptest! {
    /// `CellBudget::cell_size` falls back to `(FALLBACK_CELL_WIDTH_PX, FALLBACK_CELL_HEIGHT_PX)`
    /// whenever `cell_px` is `None` or contains a zero dimension, and `pixel_box`
    /// multiplies columns and rows by the resolved cell size without overflow.
    #[test]
    fn prop_cell_budget_geometry(
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop::option::of((any::<u16>(), any::<u16>())),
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
        let (pw, ph) = budget.pixel_box();
        prop_assert_eq!(pw, u32::from(columns) * cw);
        prop_assert_eq!(ph, u32::from(rows) * ch);
    }

    /// Empty assets always fail with `StillPrepError::EmptyAsset`, and zero-cell
    /// budgets always fail with `StillPrepError::EmptyBudget` on non-empty valid input.
    #[test]
    fn prop_prepare_still_empty_asset_and_empty_budget(
        columns in 1u16..=64u16,
        rows in 1u16..=32u16,
        zero_cols in any::<bool>(),
    ) {
        let gate = gate_with(&PayloadClass::ALL);
        let non_empty_budget = CellBudget {
            columns,
            rows,
            cell_px: Some((8, 16)),
        };
        prop_assert_eq!(
            prepare_still(&[], non_empty_budget, &gate),
            Err(StillPrepError::EmptyAsset)
        );

        let asset = make_p6_ppm(2, 2, 10, 20, 30);
        let empty_budget = CellBudget {
            columns: if zero_cols { 0 } else { columns },
            rows: if zero_cols { rows } else { 0 },
            cell_px: Some((8, 16)),
        };
        prop_assert_eq!(
            prepare_still(&asset, empty_budget, &gate),
            Err(StillPrepError::EmptyBudget)
        );
    }

    /// A closed `GraphicsGate` (either `kitty_graphics == false` or no accepted
    /// payload classes) returns `Ok(None)` without decoding or failing on valid inputs.
    #[test]
    fn prop_prepare_still_closed_gate_returns_none(
        w in 1u16..=8u16,
        h in 1u16..=8u16,
        columns in 1u16..=16u16,
        rows in 1u16..=16u16,
    ) {
        let asset = make_p6_ppm(w, h, 255, 128, 0);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((8, 16)),
        };

        let disabled_gate = GraphicsGate::new(false);
        prop_assert_eq!(prepare_still(&asset, budget, &disabled_gate), Ok(None));

        let empty_gate = gate_with(&[]);
        prop_assert_eq!(prepare_still(&asset, budget, &empty_gate), Ok(None));
    }

    /// Valid binary P6 PPM images prepare cleanly under PNG, RGBA, and RgbaZlib
    /// gates, never exceed the pixel box or cell budget, never claim passthrough,
    /// and produce the exact expected payload variant and RGBA byte count.
    #[test]
    fn prop_prepare_still_p6_ppm_respects_budget_and_negotiated_class(
        w in 1u16..=16u16,
        h in 1u16..=16u16,
        columns in 1u16..=12u16,
        rows in 1u16..=12u16,
        cell_w in 4u16..=12u16,
        cell_h in 4u16..=12u16,
        class_idx in 0usize..3usize,
        rgb in (any::<u8>(), any::<u8>(), any::<u8>()),
    ) {
        let class = PayloadClass::ALL[class_idx];
        let gate = gate_with(&[class]);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((cell_w, cell_h)),
        };
        let asset = make_p6_ppm(w, h, rgb.0, rgb.1, rgb.2);

        let Ok(Some(prepared)) = prepare_still(&asset, budget, &gate) else {
            return Err(TestCaseError::fail("valid P6 PPM failed to prepare"));
        };

        let (box_w, box_h) = budget.pixel_box();
        prop_assert!(!prepared.is_passthrough());
        prop_assert!(prepared.width() >= 1 && prepared.width() <= box_w);
        prop_assert!(prepared.height() >= 1 && prepared.height() <= box_h);
        prop_assert!(prepared.columns() >= 1 && prepared.columns() <= columns);
        prop_assert!(prepared.rows() >= 1 && prepared.rows() <= rows);

        match (class, prepared.payload()) {
            (PayloadClass::Png, StillPayload::Png(bytes)) => {
                prop_assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            }
            (PayloadClass::Rgba, StillPayload::Rgba { data, width, height, compress }) => {
                prop_assert!(!compress);
                prop_assert_eq!(width, prepared.width());
                prop_assert_eq!(height, prepared.height());
                prop_assert_eq!(data.len(), usize::try_from(width * height * 4).unwrap_or(usize::MAX));
            }
            (PayloadClass::RgbaZlib, StillPayload::Rgba { data, width, height, compress }) => {
                prop_assert!(compress);
                prop_assert_eq!(width, prepared.width());
                prop_assert_eq!(height, prepared.height());
                prop_assert_eq!(data.len(), usize::try_from(width * height * 4).unwrap_or(usize::MAX));
            }
            _ => {
                return Err(TestCaseError::fail("payload variant did not match negotiated class"));
            }
        }
    }

    /// `lookup_still` verifies the BLAKE3 hash of retrieved bytes, returning
    /// `Missing` for unknown hashes and `HashMismatch` when stored bytes diverge.
    #[test]
    fn prop_lookup_still_verifies_blake3_integrity(
        bytes in proptest::collection::vec(any::<u8>(), 1..256),
        flip_idx in any::<usize>(),
    ) {
        let hash = blake3::hash(&bytes);
        let good_source = SingleStill {
            expected: hash,
            bytes: bytes.clone(),
        };
        let Ok(found) = lookup_still(&good_source, &hash) else {
            return Err(TestCaseError::fail("valid still lookup failed"));
        };
        prop_assert_eq!(found.as_ref(), bytes.as_slice());

        let missing_hash = blake3::hash(b"different-still-key-not-stored");
        if missing_hash != hash {
            prop_assert_eq!(
                lookup_still(&good_source, &missing_hash),
                Err(StillLookupError::Missing(missing_hash))
            );
        }

        let mut corrupted = bytes;
        let idx = flip_idx % corrupted.len();
        corrupted[idx] ^= 0xff;
        let actual_hash = blake3::hash(&corrupted);
        let bad_source = SingleStill {
            expected: hash,
            bytes: corrupted,
        };
        prop_assert_eq!(
            lookup_still(&bad_source, &hash),
            Err(StillLookupError::HashMismatch {
                expected: hash,
                actual: actual_hash,
            })
        );
    }

    /// Non-PNG/PPM/BMP arbitrary byte prefixes are rejected with `NotPng`
    /// (or `Decode`) without panicking.
    #[test]
    fn prop_prepare_still_rejects_unrecognized_header(
        tail in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let mut raw = vec![0x00, 0x01, 0x02, 0x03];
        raw.extend_from_slice(&tail);
        let budget = CellBudget {
            columns: 8,
            rows: 4,
            cell_px: Some((8, 16)),
        };
        let gate = gate_with(&PayloadClass::ALL);
        prop_assert_eq!(prepare_still(&raw, budget, &gate), Err(StillPrepError::NotPng));
        prop_assert!(MAX_ASSET_BYTES > raw.len());
    }
}
