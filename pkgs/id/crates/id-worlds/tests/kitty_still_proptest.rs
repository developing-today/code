//! Property-based tests for `kitty_still` cell budgets, gate short-circuiting,
//! asset validation, and fitted P6 PPM preparation (Refs #20785).

#![allow(missing_docs)]

use id_worlds::kitty_graphics::{GraphicsGate, MAX_STILL_PIXELS, PayloadClass};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, StillPrepError, prepare_still,
};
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
