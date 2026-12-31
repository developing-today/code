//! Property-based tests for [`id_worlds::kitty_fastpath`] shared-memory name
//! validation, frame rectangle bounds, APC encoders, and placeholder reply parsing.
//!
//! Refs #20785.

use std::num::NonZeroU32;

use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmStep, ShmTransfer,
    encode_compose, encode_frame, encode_placeholder_query, encode_virtual_placement,
    parse_placeholder_reply,
};
use proptest::prelude::*;

fn arb_pixel_format() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

fn format_key(format: PixelFormat) -> u8 {
    match format {
        PixelFormat::Png => 100,
        PixelFormat::Rgba => 32,
        PixelFormat::Rgb => 24,
    }
}

proptest! {
    #[test]
    fn shm_transfer_validates_posix_names_and_encodes_apc_plan(
        id_raw in 1u32..=u32::MAX,
        format in arb_pixel_format(),
        width in any::<u32>(),
        height in any::<u32>(),
        leading_slash in any::<bool>(),
        body in "[A-Za-z0-9._-]{1,64}",
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            prop_assert!(false, "id_raw must be non-zero");
            return Ok(());
        };
        let name = if leading_slash {
            format!("/{body}")
        } else {
            body.clone()
        };
        prop_assert_eq!(
            ShmTransfer::STEPS,
            [
                ShmStep::WriteObject,
                ShmStep::SendSequence,
                ShmStep::TerminalReadsAndUnlinks,
                ShmStep::RetireName,
            ]
        );
        match ShmTransfer::encode(image_id, format, width, height, &name) {
            Ok(plan) => {
                prop_assert_eq!(plan.name, name);
                let expected_prefix = format!(
                    "\x1b_Ga=t,f={},t=s,s={width},v={height},i={image_id};",
                    format_key(format)
                );
                prop_assert!(plan.sequence.starts_with(&expected_prefix));
                prop_assert!(plan.sequence.ends_with("\x1b\\"));
            }
            Err(err) => prop_assert!(false, "valid POSIX shm name rejected: {err}"),
        }

        // Invalid names: empty, bare "/", interior slash, control char, and >255 bytes.
        let interior_slash = format!("/{body}/nested");
        let with_ctrl = format!("/{body}\n");
        let too_long = "a".repeat(256);
        for bad in ["", "/", interior_slash.as_str(), with_ctrl.as_str(), too_long.as_str()] {
            prop_assert_eq!(
                ShmTransfer::encode(image_id, format, width, height, bad),
                Err(FastpathError::InvalidShmName(bad.to_owned()))
            );
        }
    }

    #[test]
    fn encode_frame_enforces_positive_non_overflowing_rect_bounds(
        id_raw in 1u32..=u32::MAX,
        format in arb_pixel_format(),
        root_w in any::<u32>(),
        root_h in any::<u32>(),
        x in any::<u32>(),
        y in any::<u32>(),
        width in any::<u32>(),
        height in any::<u32>(),
        payload in "[A-Za-z0-9+/=]{0,32}",
    ) {
        let Some(image_id) = NonZeroU32::new(id_raw) else {
            prop_assert!(false, "id_raw must be non-zero");
            return Ok(());
        };
        let rect = FrameRect {
            x,
            y,
            width,
            height,
        };
        let expected_ok = width > 0
            && height > 0
            && x.checked_add(width).is_some_and(|end| end <= root_w)
            && y.checked_add(height).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, format, root_w, root_h, rect, &payload);
        if expected_ok {
            let expected = format!(
                "\x1b_Ga=f,f={},i={image_id},x={x},y={y},s={width},v={height};{payload}\x1b\\",
                format_key(format)
            );
            prop_assert_eq!(res, Ok(expected));
        } else {
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }
    }

    #[test]
    fn compose_virtual_and_placeholder_query_reply_round_trip(
        id_raw in 1u32..=u32::MAX,
        other_raw in 1u32..=u32::MAX,
        frame_num in any::<u32>(),
        x in any::<u32>(),
        y in any::<u32>(),
        cols_raw in 1u32..=u32::MAX,
        rows_raw in 1u32..=u32::MAX,
        unicode_opt in prop::option::of(any::<bool>()),
        cursor_opt in prop::option::of(any::<bool>()),
    ) {
        let (Some(image_id), Some(other_id), Some(cols), Some(rows)) = (
            NonZeroU32::new(id_raw),
            NonZeroU32::new(other_raw),
            NonZeroU32::new(cols_raw),
            NonZeroU32::new(rows_raw),
        ) else {
            prop_assert!(false, "non-zero generators must not be zero");
            return Ok(());
        };

        let compose = encode_compose(image_id, frame_num, x, y);
        prop_assert_eq!(
            compose,
            format!("\x1b_Ga=c,i={image_id},r={frame_num},x={x},y={y}\x1b\\")
        );

        let query = encode_placeholder_query(image_id);
        prop_assert_eq!(query, format!("\x1b_Ga=q,i={image_id},e=T,U=1,C=1\x1b\\"));

        let vplace = encode_virtual_placement(image_id, cols, rows);
        prop_assert_eq!(
            vplace,
            format!("\x1b_Ga=p,U=1,i={image_id},c={cols},r={rows},q=2\x1b\\")
        );

        let mut parts = vec![format!("i={image_id}"), "e=T".to_owned()];
        if let Some(u) = unicode_opt {
            parts.push(format!("U={}", u8::from(u)));
        }
        if let Some(c) = cursor_opt {
            parts.push(format!("C={}", u8::from(c)));
        }
        let reply = format!("\x1b_G{};OK\x1b\\", parts.join(","));
        prop_assert_eq!(
            parse_placeholder_reply(reply.as_bytes(), image_id),
            Some(PlaceholderSupport {
                unicode_placeholders: unicode_opt.unwrap_or(false),
                unchanged_cursor: cursor_opt.unwrap_or(false),
            })
        );

        if other_id != image_id {
            prop_assert_eq!(parse_placeholder_reply(reply.as_bytes(), other_id), None);
        }

        let err_reply = format!("\x1b_G{};EINVAL\x1b\\", parts.join(","));
        prop_assert_eq!(parse_placeholder_reply(err_reply.as_bytes(), image_id), None);
    }
}
