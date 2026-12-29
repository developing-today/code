//! Property-based integration tests for `id_worlds::kitty_fastpath`
//! covering POSIX shared-memory name validation in `ShmTransfer::encode`,
//! `FrameRect` bounds checking in `encode_frame`, `parse_placeholder_reply`
//! correlation and flag decoding, and APC parameter framing.

use std::num::NonZeroU32;

use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmTransfer, encode_compose,
    encode_frame, encode_placeholder_query, encode_virtual_placement, parse_placeholder_reply,
};
use proptest::prelude::*;

fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
    prop::sample::select(vec![PixelFormat::Png, PixelFormat::Rgba, PixelFormat::Rgb])
}

fn valid_shm_body_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,40}"
}

fn nonzero_u32_strategy() -> impl Strategy<Value = NonZeroU32> {
    (1u32..=100_000u32).prop_filter_map("non-zero u32", NonZeroU32::new)
}

proptest! {
    #[test]
    fn prop_shm_transfer_encode_validates_posix_names(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        width in 1u32..=4096u32,
        height in 1u32..=4096u32,
        leading_slash in any::<bool>(),
        body in valid_shm_body_strategy(),
    ) {
        let name = if leading_slash {
            format!("/{body}")
        } else {
            body.clone()
        };
        let encoded = ShmTransfer::encode(image_id, format, width, height, &name);
        prop_assert!(encoded.is_ok());
        if let Ok(transfer) = encoded {
            prop_assert_eq!(&transfer.name, &name);
            prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
            prop_assert!(transfer.sequence.ends_with("\x1b\\"));
            prop_assert!(transfer.sequence.contains("t=s"));
            let expected_id = format!("i={image_id}");
            prop_assert!(transfer.sequence.contains(&expected_id));
        }

        // Reject empty, bare slash, interior slash, control char, and >255 bytes.
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, ""),
            Err(FastpathError::InvalidShmName(_))
        ));
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, "/"),
            Err(FastpathError::InvalidShmName(_))
        ));
        let interior = format!("/{body}/sub");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, &interior),
            Err(FastpathError::InvalidShmName(_))
        ));
        let ctrl = format!("/{body}\n");
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, &ctrl),
            Err(FastpathError::InvalidShmName(_))
        ));
        let too_long = "a".repeat(256);
        prop_assert!(matches!(
            ShmTransfer::encode(image_id, format, width, height, &too_long),
            Err(FastpathError::InvalidShmName(_))
        ));
    }

    #[test]
    fn prop_encode_frame_checks_rect_bounds_and_non_zero_dimensions(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        root_w in 1u32..=2048u32,
        root_h in 1u32..=2048u32,
        x_frac in 0u32..=2048u32,
        y_frac in 0u32..=2048u32,
        w in 0u32..=2048u32,
        h in 0u32..=2048u32,
    ) {
        let rect = FrameRect {
            x: x_frac,
            y: y_frac,
            width: w,
            height: h,
        };
        let in_bounds = w > 0
            && h > 0
            && x_frac.checked_add(w).is_some_and(|end| end <= root_w)
            && y_frac.checked_add(h).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, format, root_w, root_h, rect, "AAAA");
        if in_bounds {
            prop_assert!(res.is_ok());
            if let Ok(seq) = res {
                prop_assert!(seq.starts_with("\x1b_Ga=f,"));
                prop_assert!(seq.ends_with(";AAAA\x1b\\"));
                let expected_id = format!("i={image_id}");
                prop_assert!(seq.contains(&expected_id));
            }
        } else {
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }
    }

    #[test]
    fn prop_placeholder_reply_parses_flags_and_rejects_mismatch_or_oversize(
        query_id in nonzero_u32_strategy(),
        other_id in nonzero_u32_strategy(),
        unicode_flag in any::<bool>(),
        cursor_flag in any::<bool>(),
    ) {
        prop_assume!(query_id != other_id);
        let u_val = if unicode_flag { "1" } else { "0" };
        let c_val = if cursor_flag { "1" } else { "0" };
        let frame = format!("\x1b_Gi={query_id},e=T,U={u_val},C={c_val};OK\x1b\\");

        let parsed = parse_placeholder_reply(frame.as_bytes(), query_id);
        prop_assert_eq!(
            parsed,
            Some(PlaceholderSupport {
                unicode_placeholders: unicode_flag,
                unchanged_cursor: cursor_flag,
            })
        );

        // Wrong query_id is rejected.
        prop_assert_eq!(parse_placeholder_reply(frame.as_bytes(), other_id), None);

        // Non-OK status is rejected.
        let err_frame = format!("\x1b_Gi={query_id},e=T,U={u_val},C={c_val};EINVAL\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(err_frame.as_bytes(), query_id), None);

        // Oversized (>128 byte) frame is rejected.
        let oversized = vec![b'A'; 129];
        prop_assert_eq!(parse_placeholder_reply(&oversized, query_id), None);
    }

    #[test]
    fn prop_compose_query_and_virtual_placement_framing(
        image_id in nonzero_u32_strategy(),
        frame_number in 1u32..=1000u32,
        x in 0u32..=4096u32,
        y in 0u32..=4096u32,
        cols in nonzero_u32_strategy(),
        rows in nonzero_u32_strategy(),
    ) {
        let compose = encode_compose(image_id, frame_number, x, y);
        prop_assert_eq!(
            compose,
            format!("\x1b_Ga=c,i={image_id},r={frame_number},x={x},y={y}\x1b\\")
        );

        let query = encode_placeholder_query(image_id);
        prop_assert_eq!(query, format!("\x1b_Ga=q,i={image_id},e=T,U=1,C=1\x1b\\"));

        let placement = encode_virtual_placement(image_id, cols, rows);
        prop_assert_eq!(
            placement,
            format!("\x1b_Ga=p,U=1,i={image_id},c={cols},r={rows},q=2\x1b\\")
        );
    }
}
