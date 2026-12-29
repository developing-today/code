//! Property-based tests for [`id_worlds::kitty_still`] cell-budget geometry,
//! gate short-circuiting, error precedence, and content-addressed lookup.
//!
//! Refs #20785.

use std::borrow::Cow;

use id_worlds::kitty_graphics::{GraphicsGate, PayloadClass};
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES,
    StillLookupError, StillPrepError, StillSource, lookup_still, prepare_still,
};
use proptest::prelude::*;

struct StaticStillSource<'a> {
    response: Option<&'a [u8]>,
}

impl StillSource for StaticStillSource<'_> {
    fn still_asset(&self, _content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.response.map(Cow::Borrowed)
    }
}

fn gate_with_classes(png: bool, rgba: bool, zlib: bool) -> GraphicsGate {
    let mut gate = GraphicsGate::new(true);
    if png {
        gate.record_answer(PayloadClass::Png, true);
    }
    if rgba {
        gate.record_answer(PayloadClass::Rgba, true);
    }
    if zlib {
        gate.record_answer(PayloadClass::RgbaZlib, true);
    }
    gate
}

proptest! {
    #[test]
    fn cell_budget_size_and_pixel_box_follow_fallback_and_saturating_mul(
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
        let (bw, bh) = budget.pixel_box();
        prop_assert_eq!(bw, u32::from(columns).saturating_mul(cw));
        prop_assert_eq!(bh, u32::from(rows).saturating_mul(ch));
        prop_assert_eq!(bw == 0, columns == 0);
        prop_assert_eq!(bh == 0, rows == 0);
    }

    #[test]
    fn prepare_still_short_circuits_when_gate_accepts_no_payload_class(
        kitty_enabled in any::<bool>(),
        columns in any::<u16>(),
        rows in any::<u16>(),
        cell_px in prop::option::of((any::<u16>(), any::<u16>())),
        asset in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let gate = GraphicsGate::new(kitty_enabled);
        let budget = CellBudget {
            columns,
            rows,
            cell_px,
        };
        let result = prepare_still(&asset, budget, &gate);
        prop_assert_eq!(result, Ok(None));
    }

    #[test]
    fn prepare_still_enforces_empty_budget_before_asset_validation(
        png in any::<bool>(),
        rgba in any::<bool>(),
        zlib in any::<bool>(),
        zero_cols in any::<bool>(),
        other_dim in any::<u16>(),
        asset in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        prop_assume!(png || rgba || zlib);
        let gate = gate_with_classes(png, rgba, zlib);
        let (columns, rows) = if zero_cols {
            (0, other_dim)
        } else {
            (other_dim, 0)
        };
        let budget = CellBudget {
            columns,
            rows,
            cell_px: None,
        };
        let result = prepare_still(&asset, budget, &gate);
        prop_assert_eq!(result, Err(StillPrepError::EmptyBudget));
    }

    #[test]
    fn prepare_still_rejects_empty_and_unsupported_magic_assets(
        columns in 1u16..=200u16,
        rows in 1u16..=200u16,
        png in any::<bool>(),
        rgba in any::<bool>(),
        zlib in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(png || rgba || zlib);
        let gate = gate_with_classes(png, rgba, zlib);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: Some((8, 16)),
        };
        prop_assert_eq!(
            prepare_still(&[], budget, &gate),
            Err(StillPrepError::EmptyAsset)
        );

        let unsupported = !payload.starts_with(b"\x89PNG\r\n\x1a\n")
            && !payload.starts_with(b"BM")
            && !payload.starts_with(b"P3")
            && !payload.starts_with(b"P6");
        prop_assume!(unsupported);
        prop_assert_eq!(
            prepare_still(&payload, budget, &gate),
            Err(StillPrepError::NotPng)
        );
    }

    #[test]
    fn lookup_still_verifies_missing_exact_match_and_hash_mismatch(
        bytes in prop::collection::vec(any::<u8>(), 0..256),
        flip_idx in any::<usize>(),
    ) {
        prop_assert!(bytes.len() <= MAX_ASSET_BYTES);
        let content = blake3::hash(&bytes);

        let missing_source = StaticStillSource { response: None };
        prop_assert_eq!(
            lookup_still(&missing_source, &content),
            Err(StillLookupError::Missing(content))
        );

        let matching_source = StaticStillSource {
            response: Some(bytes.as_slice()),
        };
        match lookup_still(&matching_source, &content) {
            Ok(found) => prop_assert_eq!(found.as_ref(), bytes.as_slice()),
            Err(err) => prop_assert!(false, "expected Ok for matching hash, got {err:?}"),
        }

        let mut tampered = bytes.clone();
        if tampered.is_empty() {
            tampered.push(0x5Au8);
        } else {
            let idx = flip_idx % tampered.len();
            tampered[idx] ^= 0xFFu8;
        }
        let actual = blake3::hash(&tampered);
        prop_assume!(actual != content);

        let tampered_source = StaticStillSource {
            response: Some(tampered.as_slice()),
        };
        prop_assert_eq!(
            lookup_still(&tampered_source, &content),
            Err(StillLookupError::HashMismatch {
                expected: content,
                actual,
            })
        );
    }
}
