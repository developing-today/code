//! Property-based tests for `id_worlds::kitty_fastpath` POSIX shared-memory
//! transfer encoding, animation frame rectangle validation, composition and
//! virtual placement framing, and strict placeholder reply parsing.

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

fn format_key(format: PixelFormat) -> u8 {
    match format {
        PixelFormat::Png => 100,
        PixelFormat::Rgba => 32,
        PixelFormat::Rgb => 24,
    }
}

fn nonzero_u32_strategy() -> impl Strategy<Value = NonZeroU32> {
    (1u32..=u32::MAX).prop_filter_map("non-zero u32", NonZeroU32::new)
}

fn valid_shm_name_strategy() -> impl Strategy<Value = String> {
    (any::<bool>(), "[a-zA-Z0-9._-]{1,64}").prop_map(|(leading_slash, body)| {
        if leading_slash {
            format!("/{body}")
        } else {
            body
        }
    })
}

proptest! {
    #[test]
    fn shm_transfer_encodes_valid_posix_names_with_exact_base64_and_lifecycle(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        width in any::<u32>(),
        height in any::<u32>(),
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
            .map_err(|err| TestCaseError::fail(format!("valid shm name refused: {err}")))?;

        prop_assert_eq!(&transfer.name, &name);

        let expected_prefix = format!(
            "\x1b_Ga=t,f={},t=s,s={width},v={height},i={image_id};",
            format_key(format)
        );
        let rest = transfer
            .sequence
            .strip_prefix(&expected_prefix)
            .ok_or_else(|| TestCaseError::fail("missing expected APC prefix"))?;
        let payload_b64 = rest
            .strip_suffix("\x1b\\")
            .ok_or_else(|| TestCaseError::fail("missing APC terminator"))?;
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(payload_b64)
            .map_err(|err| TestCaseError::fail(format!("base64 decode failed: {err}")))?;
        prop_assert_eq!(decoded, name.as_bytes());
    }

    #[test]
    fn shm_transfer_rejects_empty_oversized_nested_slash_or_control_names(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        left in "[a-z]{1,8}",
        right in "[a-z]{1,8}",
        ctrl_byte in prop_oneof![0u8..=0x1Fu8, Just(0x7Fu8)],
        extra_len in 256usize..300usize,
    ) {
        let nested = format!("/{left}/{right}");
        let with_ctrl = format!("/{left}{}{right}", char::from(ctrl_byte));
        let too_long = format!("/{}", "a".repeat(extra_len - 1));

        for bad in ["", "/", nested.as_str(), with_ctrl.as_str(), too_long.as_str()] {
            let res = ShmTransfer::encode(image_id, format, 16, 16, bad);
            prop_assert!(matches!(res, Err(FastpathError::InvalidShmName(_))));
        }
    }

    #[test]
    fn encode_frame_accepts_contained_rects_and_rejects_empty_oob_or_overflow(
        image_id in nonzero_u32_strategy(),
        format in pixel_format_strategy(),
        root_w in 1u32..4_096,
        root_h in 1u32..4_096,
        x_frac in 0u32..4_096,
        y_frac in 0u32..4_096,
        w_raw in 1u32..4_096,
        h_raw in 1u32..4_096,
        payload in "[A-Za-z0-9+/=]{0,24}",
    ) {
        let x = x_frac % root_w;
        let y = y_frac % root_h;
        let width = (w_raw % (root_w - x)).max(1);
        let height = (h_raw % (root_h - y)).max(1);

        let valid_rect = FrameRect {
            x,
            y,
            width,
            height,
        };
        let encoded = encode_frame(image_id, format, root_w, root_h, valid_rect, &payload)
            .map_err(|err| TestCaseError::fail(format!("valid rect refused: {err}")))?;
        let expected = format!(
            "\x1b_Ga=f,f={},i={image_id},x={x},y={y},s={width},v={height};{payload}\x1b\\",
            format_key(format)
        );
        prop_assert_eq!(encoded, expected);

        let zero_w = FrameRect { width: 0, ..valid_rect };
        let zero_h = FrameRect { height: 0, ..valid_rect };
        let oob_x = FrameRect {
            x: root_w,
            width: 1,
            ..valid_rect
        };
        let oob_y = FrameRect {
            y: root_h,
            height: 1,
            ..valid_rect
        };
        let overflow_x = FrameRect {
            x: u32::MAX,
            width: 1,
            ..valid_rect
        };
        let overflow_y = FrameRect {
            y: u32::MAX,
            height: 1,
            ..valid_rect
        };

        for bad in [zero_w, zero_h, oob_x, oob_y, overflow_x, overflow_y] {
            let res = encode_frame(image_id, format, root_w, root_h, bad, &payload);
            prop_assert!(matches!(res, Err(FastpathError::InvalidRect(_))));
        }
    }

    #[test]
    fn compose_placeholder_query_and_virtual_placement_match_protocol_framing(
        image_id in nonzero_u32_strategy(),
        frame_number in any::<u32>(),
        x in any::<u32>(),
        y in any::<u32>(),
        columns in nonzero_u32_strategy(),
        rows in nonzero_u32_strategy(),
    ) {
        prop_assert_eq!(
            encode_compose(image_id, frame_number, x, y),
            format!("\x1b_Ga=c,i={image_id},r={frame_number},x={x},y={y}\x1b\\")
        );
        prop_assert_eq!(
            encode_placeholder_query(image_id),
            format!("\x1b_Ga=q,i={image_id},e=T,U=1,C=1\x1b\\")
        );
        prop_assert_eq!(
            encode_virtual_placement(image_id, columns, rows),
            format!("\x1b_Ga=p,U=1,i={image_id},c={columns},r={rows},q=2\x1b\\")
        );
    }

    #[test]
    fn parse_placeholder_reply_decodes_arbitrary_param_order_and_rejects_invalid_frames(
        query_id in nonzero_u32_strategy(),
        other_id in nonzero_u32_strategy(),
        u_flag in prop::option::of(any::<bool>()),
        c_flag in prop::option::of(any::<bool>()),
        reverse_params in any::<bool>(),
    ) {
        let mut params = vec![format!("i={query_id}"), "e=T".to_owned()];
        if let Some(u) = u_flag {
            params.push(format!("U={}", if u { "1" } else { "0" }));
        }
        if let Some(c) = c_flag {
            params.push(format!("C={}", if c { "1" } else { "0" }));
        }
        if reverse_params {
            params.reverse();
        }
        let frame = format!("\x1b_G{};OK\x1b\\", params.join(","));
        prop_assert_eq!(
            parse_placeholder_reply(frame.as_bytes(), query_id),
            Some(PlaceholderSupport {
                unicode_placeholders: u_flag.unwrap_or(false),
                unchanged_cursor: c_flag.unwrap_or(false),
            })
        );

        if other_id != query_id {
            prop_assert_eq!(parse_placeholder_reply(frame.as_bytes(), other_id), None);
        }

        // Missing e=T must be rejected.
        let missing_action = format!("\x1b_Gi={query_id},U=1,C=1;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(missing_action.as_bytes(), query_id), None);

        // Non-OK status must be rejected.
        let non_ok = format!("\x1b_Gi={query_id},e=T,U=1,C=1;ENOENT\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(non_ok.as_bytes(), query_id), None);

        // Duplicate key or unknown flag value must be rejected.
        let dup_key = format!("\x1b_Gi={query_id},e=T,U=1,U=0;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(dup_key.as_bytes(), query_id), None);

        let bad_flag = format!("\x1b_Gi={query_id},e=T,U=2;OK\x1b\\");
        prop_assert_eq!(parse_placeholder_reply(bad_flag.as_bytes(), query_id), None);

        // Over 128 bytes must be rejected.
        let oversized = format!("\x1b_Gi={query_id},e=T,{};OK\x1b\\", "x=1,".repeat(40));
        prop_assert_eq!(parse_placeholder_reply(oversized.as_bytes(), query_id), None);
    }
}
