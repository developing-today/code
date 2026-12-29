//! Cross-module property-based tests for `chat_anchor_render`, `kitty_still`,
//! and `kitty_fastpath` (`id-worlds` audit batch `20261223-213616`).

use std::num::NonZeroU32;

use id_store::chat_anchor::LinkState;
use id_worlds::chat_anchor_render::render_anchor_header;
use id_worlds::kitty_fastpath::{
    FastpathError, PixelFormat, PlaceholderSupport, ShmTransfer, encode_compose,
    encode_placeholder_query, encode_virtual_placement, parse_placeholder_reply,
};
use id_worlds::kitty_still::{CellBudget, FALLBACK_CELL_HEIGHT_PX, FALLBACK_CELL_WIDTH_PX};
use proptest::prelude::*;

fn link_state_strategy() -> impl Strategy<Value = LinkState> {
    prop::sample::select(vec![
        LinkState::Current,
        LinkState::Relocated,
        LinkState::Disputed,
        LinkState::Tombstoned,
        LinkState::Unbound,
    ])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `render_anchor_header` returns `None` iff `state == LinkState::Unbound`,
    /// redacts surface labels to `deleted` when `Tombstoned`, and never emits
    /// embedded newline control characters in the rendered header.
    #[test]
    fn chat_anchor_render_unbound_none_and_tombstone_redaction(
        target_id in "[a-z0-9_-]{1,16}",
        relation in "[a-z]{1,10}",
        state in link_state_strategy(),
        surface in prop::option::of("[A-Za-z0-9 \n\r_-]{1,16}"),
        part_label in prop::option::of("[A-Za-z0-9 \n_-]{1,12}"),
        fragment in prop::option::of("[a-z0-9-]{1,12}"),
    ) {
        let rendered = render_anchor_header(
            &target_id,
            &relation,
            state,
            surface.as_deref(),
            part_label.as_deref(),
            fragment.as_deref(),
        );
        if state == LinkState::Unbound {
            prop_assert_eq!(rendered, None);
            return Ok(());
        }
        let Some(line) = rendered else {
            return Err(TestCaseError::fail("expected Some header for non-Unbound state"));
        };
        prop_assert!(!line.contains('\n'));
        prop_assert!(!line.contains('\r'));
        prop_assert!(line.contains(&format!("id://{target_id}")), "expected match");
        if state == LinkState::Tombstoned {
            prop_assert!(line.contains("[deleted]"));
            prop_assert!(line.ends_with(" [tombstoned]"));
        } else if state == LinkState::Disputed {
            prop_assert!(line.ends_with(" [disputed]"));
        }
    }

    /// `CellBudget::cell_size` falls back to `(FALLBACK_CELL_WIDTH_PX, FALLBACK_CELL_HEIGHT_PX)`
    /// whenever `cell_px` is `None` or contains a zero dimension, and
    /// `pixel_box()` equals `(columns * cw, rows * ch)`.
    #[test]
    fn kitty_still_cell_budget_fallback_and_pixel_box(
        columns in 0_u16..=400,
        rows in 0_u16..=200,
        cell_px in prop::option::of((0_u16..=64, 0_u16..=64)),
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
                u32::from(columns) * expected_cell.0,
                u32::from(rows) * expected_cell.1,
            )
        );
    }

    /// `ShmTransfer::encode` accepts valid POSIX shared-memory names with at
    /// most one leading `/` and rejects empty names, `"/"`, interior slashes,
    /// and names longer than 255 bytes.
    #[test]
    fn kitty_fastpath_shm_transfer_validation_and_encoding(
        id_raw in 1_u32..=100_000,
        width in 1_u32..=4096,
        height in 1_u32..=4096,
        stem in "[A-Za-z0-9._-]{1,32}",
        leading_slash in any::<bool>(),
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("expected non-zero id"));
        };
        let good_name = if leading_slash {
            format!("/{stem}")
        } else {
            stem.clone()
        };
        let Ok(transfer) = ShmTransfer::encode(image_id, PixelFormat::Rgba, width, height, &good_name) else {
            return Err(TestCaseError::fail("ShmTransfer::encode failed on valid name"));
        };
        prop_assert_eq!(transfer.name, good_name);
        prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
        prop_assert!(transfer.sequence.contains("t=s"));
        prop_assert!(transfer.sequence.ends_with("\x1b\\"));

        prop_assert!(matches!(
            ShmTransfer::encode(image_id, PixelFormat::Rgba, width, height, ""),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, PixelFormat::Rgba, width, height, "/"),
            Err(FastpathError::InvalidShmName(_))
        ));
        let interior_slash = format!("/{stem}/extra");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, PixelFormat::Rgba, width, height, &interior_slash),
            Err(FastpathError::InvalidShmName(_))
        ));
        let too_long = "a".repeat(256);
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, PixelFormat::Rgba, width, height, &too_long),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    /// `parse_placeholder_reply` decodes exact `U`/`C` flags for matching
    /// `query_id` and returns `None` for mismatched IDs or non-`OK` statuses.
    #[test]
    fn kitty_fastpath_placeholder_reply_roundtrip_and_id_mismatch(
        id_raw in 1_u32..=50_000,
        u_flag in any::<bool>(),
        c_flag in any::<bool>(),
    ) {
        let Some(query_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("expected non-zero query_id"));
        };
        let Some(other_id) = NonZeroU32::new(id_raw + 1) else {
            return Err(TestCaseError::fail("expected non-zero other_id"));
        };
        let u_bit = if u_flag { 1 } else { 0 };
        let c_bit = if c_flag { 1 } else { 0 };
        let frame = format!("\x1b_Gi={query_id},e=T,U={u_bit},C={c_bit};OK\x1b\\");
        prop_assert_eq!(
            parse_placeholder_reply(frame.as_bytes(), query_id),
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag,
                unchanged_cursor: c_flag,
            })
        );
        prop_assert_eq!(parse_placeholder_reply(frame.as_bytes(), other_id), None);

        let err_frame = format!("\x1b_Gi={query_id},e=T,U={u_bit},C={c_bit};EINVAL\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(err_frame.as_bytes(), query_id), None);
    }

    /// `encode_compose`, `encode_placeholder_query`, and
    /// `encode_virtual_placement` emit properly framed Kitty APC sequences.
    #[test]
    fn kitty_fastpath_compose_and_virtual_placement_framing(
        id_raw in 1_u32..=50_000,
        frame_num in 1_u32..=120,
        x in 0_u32..=2000,
        y in 0_u32..=2000,
        cols_raw in 1_u32..=300,
        rows_raw in 1_u32..=120,
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            return Err(TestCaseError::fail("expected non-zero image_id"));
        };
        let Some(cols) = NonZeroU32::new(cols_raw) else {
            return Err(TestCaseError::fail("expected non-zero cols"));
        };
        let Some(rows) = NonZeroU32::new(rows_raw) else {
            return Err(TestCaseError::fail("expected non-zero rows"));
        };

        let compose = encode_compose(image_id, frame_num, x, y);
        prop_assert!(compose.starts_with("\x1b_Ga=c,"));
        prop_assert!(compose.ends_with("\x1b\\"));

        let query = encode_placeholder_query(image_id);
        prop_assert!(query.starts_with("\x1b_Ga=q,"));
        prop_assert!(query.ends_with("\x1b\\"));

        let vplace = encode_virtual_placement(image_id, cols, rows);
        prop_assert!(vplace.starts_with("\x1b_Ga=p,U=1,"));
        prop_assert!(vplace.ends_with("\x1b\\"));
    }
}
