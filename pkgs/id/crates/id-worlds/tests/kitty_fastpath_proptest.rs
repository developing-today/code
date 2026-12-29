//! Property-based tests for `id_worlds::kitty_fastpath`.

use std::num::NonZeroU32;

use base64::Engine as _;
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmStep, ShmTransfer,
    encode_compose, encode_frame, encode_placeholder_query, encode_virtual_placement,
    parse_placeholder_reply,
};
use proptest::prelude::*;

fn pixel_format_strategy() -> impl Strategy<Value = PixelFormat> {
    prop_oneof![
        Just(PixelFormat::Png),
        Just(PixelFormat::Rgba),
        Just(PixelFormat::Rgb),
    ]
}

fn valid_shm_name_strategy() -> impl Strategy<Value = String> {
    (any::<bool>(), "[A-Za-z0-9._-]{1,64}").prop_map(|(leading_slash, body)| {
        if leading_slash {
            format!("/{body}")
        } else {
            body
        }
    })
}

fn nonzero_u32_strategy() -> impl Strategy<Value = NonZeroU32> {
    (1_u32..=u32::MAX).prop_filter_map("nonzero u32", NonZeroU32::new)
}

proptest! {
    #[test]
    fn shm_transfer_encodes_valid_posix_names_with_exact_base64_payload_and_lifecycle(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        width in 1_u32..=8192_u32,
        height in 1_u32..=8192_u32,
        name in valid_shm_name_strategy(),
    ) {
        prop_assert_eq!(
            ShmTransfer::STEPS,
            [
                ShmStep::WriteObject,
                ShmStep::SendSequence,
                ShmStep::TerminalReadsAndUnlinks,
                ShmStep::RetireName,
            ]
        );

        let transfer = ShmTransfer::encode(image_id, format, width, height, &name)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&transfer.name, &name);

        let expected_b64 = base64::engine::general_purpose::STANDARD.encode(name.as_bytes());
        let expected_fmt = match format {
            PixelFormat::Png => 100_u8,
            PixelFormat::Rgba => 32_u8,
            PixelFormat::Rgb => 24_u8,
        };
        let expected_seq = format!(
            "\x1b_Ga=t,f={expected_fmt},t=s,s={width},v={height},i={image_id};{expected_b64}\x1b\\"
        );
        prop_assert_eq!(transfer.sequence, expected_seq);
    }

    #[test]
    fn shm_transfer_rejects_empty_oversized_nested_slash_or_control_names(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        prefix in "[A-Za-z0-9_-]{1,16}",
        suffix in "[A-Za-z0-9_-]{1,16}",
        extra_len in 1_usize..32_usize,
        ctrl_byte in 0_u8..32_u8,
    ) {
        let empty = ShmTransfer::encode(image_id, format, 16, 16, "");
        prop_assert!(matches!(empty, Err(FastpathError::InvalidShmName(_))));

        let slash_only = ShmTransfer::encode(image_id, format, 16, 16, "/");
        prop_assert!(matches!(slash_only, Err(FastpathError::InvalidShmName(_))));

        let nested = format!("/{prefix}/{suffix}");
        let nested_res = ShmTransfer::encode(image_id, format, 16, 16, &nested);
        prop_assert!(matches!(nested_res, Err(FastpathError::InvalidShmName(_))));

        let too_long = "a".repeat(255_usize.saturating_add(extra_len));
        let long_res = ShmTransfer::encode(image_id, format, 16, 16, &too_long);
        prop_assert!(matches!(long_res, Err(FastpathError::InvalidShmName(_))));

        let ctrl_char = char::from(ctrl_byte);
        let with_ctrl = format!("{prefix}{ctrl_char}{suffix}");
        let ctrl_res = ShmTransfer::encode(image_id, format, 16, 16, &with_ctrl);
        prop_assert!(matches!(ctrl_res, Err(FastpathError::InvalidShmName(_))));
    }

    #[test]
    fn encode_frame_accepts_only_positive_in_bounds_rects_without_overflow(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        root_w in 1_u32..=4096_u32,
        root_h in 1_u32..=4096_u32,
        x in 0_u32..=4096_u32,
        y in 0_u32..=4096_u32,
        w in 0_u32..=4096_u32,
        h in 0_u32..=4096_u32,
        payload in "[A-Za-z0-9+/=]{0,32}",
    ) {
        let rect = FrameRect { x, y, width: w, height: h };
        let in_bounds = w > 0
            && h > 0
            && x.checked_add(w).is_some_and(|end| end <= root_w)
            && y.checked_add(h).is_some_and(|end| end <= root_h);

        let res = encode_frame(image_id, format, root_w, root_h, rect, &payload);
        if in_bounds {
            let seq = res.map_err(|e| TestCaseError::fail(e.to_string()))?;
            prop_assert!(seq.starts_with("\x1b_Ga=f,"));
            prop_assert!(seq.ends_with("\x1b\\"));
            let frame_header = format!("i={image_id},x={x},y={y},s={w},v={h};{payload}");
            prop_assert!(seq.contains(&frame_header), "sequence missing frame header");
        } else {
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }

        // Extreme u32::MAX overflow rect must always be rejected cleanly.
        let overflow_rect = FrameRect { x: u32::MAX, y: 0, width: 1, height: 1 };
        let overflow_res = encode_frame(image_id, format, u32::MAX, u32::MAX, overflow_rect, &payload);
        prop_assert!(matches!(overflow_res, Err(FastpathError::InvalidRect(_))));
    }

    #[test]
    fn placeholder_reply_parses_all_flag_combinations_and_rejects_mismatched_ids(
        query_id in nonzero_u32_strategy(),
        other_id in nonzero_u32_strategy(),
        u_flag in any::<Option<bool>>(),
        c_flag in any::<Option<bool>>(),
    ) {
        let query = encode_placeholder_query(query_id);
        prop_assert_eq!(query, format!("\x1b_Ga=q,i={query_id},e=T,U=1,C=1\x1b\\"));

        let mut parts = vec![format!("i={query_id}"), "e=T".to_owned()];
        if let Some(u) = u_flag {
            parts.push(format!("U={}", u8::from(u)));
        }
        if let Some(c) = c_flag {
            parts.push(format!("C={}", u8::from(c)));
        }
        let frame = format!("\x1b_G{};OK\x1b\\", parts.join(","));

        let parsed = parse_placeholder_reply(frame.as_bytes(), query_id);
        prop_assert_eq!(
            parsed,
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag.unwrap_or(false),
                unchanged_cursor: c_flag.unwrap_or(false),
            })
        );

        if other_id != query_id {
            prop_assert_eq!(parse_placeholder_reply(frame.as_bytes(), other_id), None);
        }

        // Non-OK status is always rejected.
        let err_frame = format!("\x1b_G{};ENOENT\x1b\\", parts.join(","));
        prop_assert_eq!(parse_placeholder_reply(err_frame.as_bytes(), query_id), None);
    }

    #[test]
    fn placeholder_reply_parser_is_total_on_arbitrary_bytes_and_caps_over_128_bytes(
        query_id in nonzero_u32_strategy(),
        raw in proptest::collection::vec(any::<u8>(), 0..200),
    ) {
        let parsed = parse_placeholder_reply(&raw, query_id);
        if raw.len() > 128 {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn compose_and_virtual_placement_encode_exact_apc_envelopes(
        image_id in nonzero_u32_strategy(),
        frame_number in any::<u32>(),
        x in any::<u32>(),
        y in any::<u32>(),
        columns in nonzero_u32_strategy(),
        rows in nonzero_u32_strategy(),
    ) {
        let compose = encode_compose(image_id, frame_number, x, y);
        prop_assert_eq!(
            compose,
            format!("\x1b_Ga=c,i={image_id},r={frame_number},x={x},y={y}\x1b\\")
        );

        let placement = encode_virtual_placement(image_id, columns, rows);
        prop_assert_eq!(
            placement,
            format!("\x1b_Ga=p,U=1,i={image_id},c={columns},r={rows},q=2\x1b\\")
        );
    }
}
