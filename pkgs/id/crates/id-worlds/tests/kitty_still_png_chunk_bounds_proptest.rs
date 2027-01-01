//! Property-based integration tests for `id_worlds::kitty_still`
//! covering `CellBudget` fallback and saturating pixel-box math,
//! `lookup_still` content-hash verification (`Missing`, `TooLarge`,
//! `HashMismatch`, and valid round-trips), and `prepare_still` gate
//! short-circuiting when no graphics class is accepted.

use std::borrow::Cow;
use std::collections::BTreeMap;

use id_worlds::kitty_graphics::GraphicsGate;
use id_worlds::kitty_still::{
    CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX, MAX_ASSET_BYTES, StillLookupError,
    StillSource, lookup_still, prepare_still,
};
use proptest::prelude::*;

struct MapStillSource {
    items: BTreeMap<[u8; 32], Vec<u8>>,
}

impl StillSource for MapStillSource {
    fn still_asset(&self, content: &blake3::Hash) -> Option<Cow<'_, [u8]>> {
        self.items
            .get(content.as_bytes())
            .map(|bytes| Cow::Borrowed(bytes.as_slice()))
    }
}

proptest! {
    #[test]
    fn prop_cell_budget_fallback_and_pixel_box_math(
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
        prop_assert_eq!(pw, u32::from(columns).saturating_mul(cw));
        prop_assert_eq!(ph, u32::from(rows).saturating_mul(ch));
    }

    #[test]
    fn prop_lookup_still_verifies_hash_and_rejects_missing_or_tampered(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        other in prop::collection::vec(any::<u8>(), 1..512),
    ) {
        let hash = blake3::hash(&payload);
        let empty = MapStillSource {
            items: BTreeMap::new(),
        };
        prop_assert_eq!(lookup_still(&empty, &hash), Err(StillLookupError::Missing(hash)));

        let mut valid_map = BTreeMap::new();
        valid_map.insert(*hash.as_bytes(), payload.clone());
        let valid_src = MapStillSource { items: valid_map };
        let ok_res = lookup_still(&valid_src, &hash);
        prop_assert!(ok_res.is_ok());
        if let Ok(bytes) = ok_res {
            prop_assert_eq!(bytes.as_ref(), payload.as_slice());
        }

        let other_hash = blake3::hash(&other);
        prop_assume!(other_hash != hash);
        let mut tampered_map = BTreeMap::new();
        tampered_map.insert(*hash.as_bytes(), other);
        let tampered_src = MapStillSource {
            items: tampered_map,
        };
        prop_assert_eq!(
            lookup_still(&tampered_src, &hash),
            Err(StillLookupError::HashMismatch {
                expected: hash,
                actual: other_hash,
            })
        );
    }

    #[test]
    fn prop_lookup_still_rejects_oversized_asset_before_hashing(
        extra in 1usize..=64usize,
        seed_byte in any::<u8>(),
    ) {
        let len = MAX_ASSET_BYTES.saturating_add(extra);
        let content = blake3::hash(&[seed_byte]);
        let mut items = BTreeMap::new();
        items.insert(*content.as_bytes(), vec![seed_byte; len]);
        let src = MapStillSource { items };
        prop_assert_eq!(
            lookup_still(&src, &content),
            Err(StillLookupError::TooLarge { content, len })
        );
    }

    #[test]
    fn prop_prepare_still_returns_none_when_gate_accepts_nothing(
        asset in prop::collection::vec(any::<u8>(), 0..128),
        columns in any::<u16>(),
        rows in any::<u16>(),
    ) {
        let gate = GraphicsGate::new(false);
        let budget = CellBudget {
            columns,
            rows,
            cell_px: None,
        };
        let res = prepare_still(&asset, budget, &gate);
        prop_assert_eq!(res, Ok(None));
    }
}
