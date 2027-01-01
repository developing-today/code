//! Property-based and fail-closed encoder/gate tests for `id_worlds::kitty_graphics`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/kitty_graphics.rs` (Refs #20785).

use std::io::Read as _;
use std::num::NonZeroU32;

use base64::Engine as _;
use id_worlds::kitty_graphics::{
    Action, CHUNK_CHARS, GraphicsGate, KittyGraphicsError, MAX_PNG_BYTES, MAX_STILL_PIXELS,
    PNG_QUERY, PayloadClass, Placement, PngInfo, RGBA_QUERY, RGBA_ZLIB_QUERY, StillPayload,
    encode_delete, encode_placement, encode_query, encode_still,
};
use proptest::prelude::*;

fn make_png_ihdr_prefix(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    out.extend_from_slice(&[0, 0, 0, 13]);
    out.extend_from_slice(b"IHDR");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out
}

fn split_apc_frames(encoded: &str) -> Result<Vec<(&str, &str)>, String> {
    let mut frames = Vec::new();
    let mut rest = encoded;
    while !rest.is_empty() {
        let Some(after_start) = rest.strip_prefix("\x1b_G") else {
            return Err("frame missing ESC _G prefix".to_owned());
        };
        let Some(end_idx) = after_start.find("\x1b\\") else {
            return Err("frame missing ESC \\ terminator".to_owned());
        };
        let body = &after_start[..end_idx];
        let Some((keys, payload)) = body.split_once(';') else {
            return Err("frame missing ';' separator".to_owned());
        };
        frames.push((keys, payload));
        rest = &after_start[end_idx.saturating_add(2)..];
    }
    Ok(frames)
}

fn payload_class_strategy() -> impl Strategy<Value = PayloadClass> {
    prop_oneof![
        Just(PayloadClass::Png),
        Just(PayloadClass::Rgba),
        Just(PayloadClass::RgbaZlib),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_png_info_parse_and_fits_within(
        width in 1u32..=2048,
        height in 1u32..=2048,
        max_width in 0u32..=4096,
        max_height in 0u32..=4096,
    ) {
        let bytes = make_png_ihdr_prefix(width, height);
        let parsed = PngInfo::parse(&bytes)
            .map_err(|err| TestCaseError::fail(format!("PngInfo::parse failed: {err}")))?;
        prop_assert_eq!(parsed.width, width);
        prop_assert_eq!(parsed.height, height);
        prop_assert_eq!(
            parsed.fits_within(max_width, max_height),
            width <= max_width && height <= max_height
        );

        prop_assert_eq!(PngInfo::parse(&[]), Err(KittyGraphicsError::EmptyPayload));
        prop_assert_eq!(
            PngInfo::parse(&make_png_ihdr_prefix(0, height)),
            Err(KittyGraphicsError::ZeroDimension)
        );
        prop_assert_eq!(
            PngInfo::parse(&make_png_ihdr_prefix(width, 0)),
            Err(KittyGraphicsError::ZeroDimension)
        );
        prop_assert_eq!(
            PngInfo::parse(&make_png_ihdr_prefix(2049, 2049)),
            Err(KittyGraphicsError::TooManyPixels(2049u64 * 2049u64))
        );
        prop_assert_eq!(
            PngInfo::parse(b"not-a-png-header-at-all!!"),
            Err(KittyGraphicsError::NotPng)
        );
    }

    #[test]
    fn prop_encode_still_rgba_chunking_and_round_trip(
        image_id_raw in 1u32..=u32::MAX,
        width in 1u32..=64,
        height in 1u32..=64,
        compress in any::<bool>(),
        place in any::<bool>(),
        seed_byte in any::<u8>(),
    ) {
        let Some(image_id) = NonZeroU32::new(image_id_raw) else {
            return Err(TestCaseError::fail("image_id_raw was zero".to_owned()));
        };
        let byte_len = usize::try_from(u64::from(width) * u64::from(height) * 4)
            .map_err(|err| TestCaseError::fail(format!("size conversion failed: {err}")))?;
        let mut rgba = Vec::with_capacity(byte_len);
        for i in 0..byte_len {
            let low = u8::try_from(i % 251).unwrap_or(0);
            rgba.push(seed_byte.wrapping_add(low));
        }

        let payload = StillPayload::Rgba {
            data: &rgba,
            width,
            height,
            compress,
        };
        prop_assert_eq!(
            payload.class(),
            if compress {
                PayloadClass::RgbaZlib
            } else {
                PayloadClass::Rgba
            }
        );

        let action = if place {
            Action::Place(Placement::default())
        } else {
            Action::Store
        };
        let encoded = encode_still(image_id, payload, action)
            .map_err(|err| TestCaseError::fail(format!("encode_still failed: {err}")))?;
        let frames = split_apc_frames(&encoded)
            .map_err(TestCaseError::fail)?;
        prop_assert!(!frames.is_empty());

        let mut b64_all = String::new();
        let last_idx = frames.len().saturating_sub(1);
        for (idx, (keys, chunk)) in frames.iter().enumerate() {
            prop_assert!(chunk.len() <= CHUNK_CHARS);
            prop_assert!(keys.contains("q=2"));
            if idx == 0 {
                let expected_verb = if place { "a=T" } else { "a=t" };
                prop_assert!(keys.starts_with(expected_verb));
                prop_assert!(keys.contains(&format!("f=32,t=d,s={width},v={height}")), "expected the asserted condition to hold");
                prop_assert!(keys.contains(&format!("i={image_id}")), "expected the asserted condition to hold");
                prop_assert_eq!(keys.contains("o=z"), compress);
            }
            if idx < last_idx {
                prop_assert!(keys.contains("m=1"));
            } else {
                prop_assert!(keys.contains("m=0"));
            }
            b64_all.push_str(chunk);
        }

        let decoded = base64::engine::general_purpose::STANDARD
            .decode(b64_all.as_bytes())
            .map_err(|err| TestCaseError::fail(format!("base64 decode failed: {err}")))?;

        let recovered = if compress {
            let mut decoder = flate2::read::ZlibDecoder::new(decoded.as_slice());
            let mut out = Vec::new();
            decoder
                .read_to_end(&mut out)
                .map_err(|err| TestCaseError::fail(format!("zlib decode failed: {err}")))?;
            out
        } else {
            decoded
        };
        prop_assert_eq!(&recovered, &rgba);

        // Size mismatch must fail closed.
        let short_slice = &recovered[..recovered.len().saturating_sub(1)];
        let mismatch = encode_still(
            image_id,
            StillPayload::Rgba {
                data: short_slice,
                width,
                height,
                compress,
            },
            Action::Store,
        );
        prop_assert!(matches!(mismatch, Err(KittyGraphicsError::SizeMismatch { .. })), "expected Err");
    }

    #[test]
    fn prop_graphics_gate_requires_probe_and_matching_ok_reply(
        class in payload_class_strategy(),
        error_status in "[A-Z]{2,8}:[a-z0-9_]{1,12}",
        image_id_raw in 1u32..=10_000,
    ) {
        prop_assume!(error_status != "OK");
        let Some(image_id) = NonZeroU32::new(image_id_raw) else {
            return Err(TestCaseError::fail("image_id_raw was zero".to_owned()));
        };

        // Without kitty graphics probe bit, gate stays closed even if record_answer(true) is called.
        let mut closed_gate = GraphicsGate::new(false);
        prop_assert_eq!(closed_gate.query(class), None);
        prop_assert!(!closed_gate.accepts(class));
        closed_gate.record_answer(class, true);
        prop_assert!(!closed_gate.accepts(class));
        let rgba_pixel = [0u8; 4];
        let payload = StillPayload::Rgba {
            data: &rgba_pixel,
            width: 1,
            height: 1,
            compress: false,
        };
        prop_assert_eq!(
            closed_gate
                .encode_still(image_id, payload, Action::Store)
                .map_err(|err| TestCaseError::fail(format!("unexpected err: {err}")))?,
            None
        );

        // With kitty graphics probe bit, unsolicited OK is ignored; queried OK opens only that class.
        let mut gate = GraphicsGate::new(true);
        let ok_reply = format!("Gi={};OK", class.query_id());
        let err_reply = format!("Gi={};{error_status}", class.query_id());
        prop_assert!(!gate.observe_reply(ok_reply.as_bytes()));
        prop_assert!(!gate.accepts(class));

        let q = gate.query(class);
        prop_assert_eq!(q.as_deref(), Some(encode_query(class)));
        prop_assert!(!gate.accepts(class));

        prop_assert!(gate.observe_reply(ok_reply.as_bytes()));
        prop_assert!(gate.accepts(class));
        for other in PayloadClass::ALL {
            if other != class {
                prop_assert!(!gate.accepts(other));
            }
        }

        // Duplicate reply after consumption is not consumed again.
        prop_assert!(!gate.observe_reply(ok_reply.as_bytes()));

        // Re-querying closes the class until answered; non-OK answer keeps it closed.
        prop_assert!(gate.query(class).is_some());
        prop_assert!(!gate.accepts(class));
        prop_assert!(gate.observe_reply(err_reply.as_bytes()));
        prop_assert!(!gate.accepts(class));
    }

    #[test]
    fn prop_placement_and_delete_wire_format(
        image_id_raw in 1u32..=u32::MAX,
        placement_id_raw in proptest::option::of(1u32..=u32::MAX),
        columns in proptest::option::of(any::<u16>()),
        rows in proptest::option::of(any::<u16>()),
        z_index in proptest::option::of(any::<i32>()),
    ) {
        let Some(image_id) = NonZeroU32::new(image_id_raw) else {
            return Err(TestCaseError::fail("image_id_raw was zero".to_owned()));
        };
        let placement = Placement {
            placement_id: placement_id_raw.and_then(NonZeroU32::new),
            columns,
            rows,
            z_index,
        };

        let placed = encode_placement(image_id, placement);
        prop_assert!(placed.starts_with(&format!("\x1b_Ga=p,i={image_id}")), "expected the asserted condition to hold");
        prop_assert!(placed.ends_with(",q=2\x1b\\"));
        prop_assert_eq!(placed.contains(",p="), placement.placement_id.is_some());
        prop_assert_eq!(placed.contains(",c="), placement.columns.is_some());
        prop_assert_eq!(placed.contains(",r="), placement.rows.is_some());
        prop_assert_eq!(placed.contains(",z="), placement.z_index.is_some());

        let deleted = encode_delete(image_id);
        prop_assert_eq!(deleted, format!("\x1b_Ga=d,d=I,i={image_id},q=2\x1b\\"));
    }
}

#[test]
fn payload_class_query_ids_and_constants_round_trip() -> Result<(), String> {
    if CHUNK_CHARS != 4096 || MAX_STILL_PIXELS != 4_194_304 || MAX_PNG_BYTES != 8 * 1024 * 1024 {
        return Err("unexpected kitty_graphics module constants".to_owned());
    }
    for class in PayloadClass::ALL {
        let qid = class.query_id();
        if PayloadClass::from_query_id(qid) != Some(class) {
            return Err(format!("from_query_id failed for {class:?} ({qid})"));
        }
    }
    if PayloadClass::from_query_id(31).is_some() {
        return Err("startup probe ID 31 must not map to a PayloadClass".to_owned());
    }
    if encode_query(PayloadClass::Png) != PNG_QUERY
        || encode_query(PayloadClass::Rgba) != RGBA_QUERY
        || encode_query(PayloadClass::RgbaZlib) != RGBA_ZLIB_QUERY
    {
        return Err("encode_query constants mismatch".to_owned());
    }
    Ok(())
}
