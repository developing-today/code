//! Property-based tests for [`id_worlds::kitty_graphics`] (Refs #20785).

use std::num::NonZeroU32;

use id_worlds::kitty_graphics::{
    Action, CHUNK_CHARS, GraphicsGate, KittyGraphicsError, MAX_STILL_PIXELS, PayloadClass,
    Placement, PngInfo, StillPayload, encode_delete, encode_placement, encode_query, encode_still,
};
use proptest::prelude::*;

fn make_png_header(width: u32, height: u32, extra_tail: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(24 + extra_tail);
    bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.resize(24 + extra_tail, 0u8);
    bytes
}

fn arb_payload_class() -> impl Strategy<Value = PayloadClass> {
    prop_oneof![
        Just(PayloadClass::Png),
        Just(PayloadClass::Rgba),
        Just(PayloadClass::RgbaZlib),
    ]
}

fn arb_placement() -> impl Strategy<Value = Placement> {
    (
        prop::option::of(1u32..10_000),
        prop::option::of(any::<u16>()),
        prop::option::of(any::<u16>()),
        prop::option::of(any::<i32>()),
    )
        .prop_map(|(pid, columns, rows, z_index)| Placement {
            placement_id: pid.and_then(NonZeroU32::new),
            columns,
            rows,
            z_index,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn payload_class_query_ids_biject_and_unknown_ids_are_none(
        unknown_id in any::<u32>().prop_filter("not a query id", |id| !matches!(id, 41..=43)),
    ) {
        for class in PayloadClass::ALL {
            let qid = class.query_id();
            prop_assert_eq!(PayloadClass::from_query_id(qid), Some(class));
            let query = encode_query(class);
            prop_assert!(query.starts_with("\x1b_Ga=q,"));
            prop_assert!(query.ends_with("\x1b\\"));
            prop_assert!(query.contains(&format!("i={};", qid)), "assertion failed");
        }
        prop_assert_eq!(PayloadClass::from_query_id(unknown_id), None);
    }

    #[test]
    fn png_info_parse_enforces_signature_ihdr_and_pixel_caps(
        width in 1u32..=2048,
        height in 1u32..=2048,
        max_w in 0u32..=4096,
        max_h in 0u32..=4096,
        tail in 0usize..32,
    ) {
        let png = make_png_header(width, height, tail);
        let parsed = PngInfo::parse(&png);
        let pixels = u64::from(width) * u64::from(height);
        if pixels <= MAX_STILL_PIXELS {
            let Ok(info) = parsed else {
                prop_assert!(false, "valid PNG within pixel cap should parse");
                return Ok(());
            };
            prop_assert_eq!(info.width, width);
            prop_assert_eq!(info.height, height);
            prop_assert_eq!(
                info.fits_within(max_w, max_h),
                width <= max_w && height <= max_h
            );
        } else {
            prop_assert_eq!(parsed, Err(KittyGraphicsError::TooManyPixels(pixels)));
        }

        prop_assert_eq!(PngInfo::parse(&[]), Err(KittyGraphicsError::EmptyPayload));
        prop_assert_eq!(
            PngInfo::parse(&make_png_header(0, height, 0)),
            Err(KittyGraphicsError::ZeroDimension)
        );
        prop_assert_eq!(
            PngInfo::parse(&make_png_header(width, 0, 0)),
            Err(KittyGraphicsError::ZeroDimension)
        );

        let mut bad_sig = make_png_header(width, height, 0);
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(PngInfo::parse(&bad_sig), Err(KittyGraphicsError::NotPng));
    }

    #[test]
    fn encode_still_rgba_enforces_chunking_quiet_mode_and_size_checks(
        image_id_raw in 1u32..100_000,
        width in 1u32..=48,
        height in 1u32..=48,
        compress in any::<bool>(),
        place in prop::option::of(arb_placement()),
        fill_byte in any::<u8>(),
    ) {
        let Some(image_id) = NonZeroU32::new(image_id_raw) else {
            return Ok(());
        };
        let expected_len = (width as usize) * (height as usize) * 4;
        let data = vec![fill_byte; expected_len];
        let action = match place {
            Some(p) => Action::Place(p),
            None => Action::Store,
        };
        let payload = StillPayload::Rgba {
            data: &data,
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

        let Ok(encoded) = encode_still(image_id, payload, action) else {
            prop_assert!(false, "valid RGBA still should encode");
            return Ok(());
        };

        let frames: Vec<&str> = encoded
            .split("\x1b\\")
            .filter(|part| !part.is_empty())
            .collect();
        prop_assert!(!frames.is_empty());

        for (idx, frame) in frames.iter().enumerate() {
            prop_assert!(frame.starts_with("\x1b_G"));
            let Some((header, body)) = frame.split_once(';') else {
                prop_assert!(false, "each APC frame must contain ';'");
                return Ok(());
            };
            prop_assert!(body.len() <= CHUNK_CHARS);
            prop_assert!(header.contains("q=2"));
            let is_last = idx + 1 == frames.len();
            if is_last {
                prop_assert!(header.contains("m=0"));
            } else {
                prop_assert!(header.contains("m=1"));
            }
            if idx == 0 {
                prop_assert!(header.contains(&format!("i={}", image_id)), "assertion failed");
                prop_assert!(header.contains("f=32,t=d"));
                if compress {
                    prop_assert!(header.contains(",o=z"));
                }
            }
        }

        // Size mismatch must be rejected
        let mut wrong = data;
        wrong.push(0);
        let bad = encode_still(
            image_id,
            StillPayload::Rgba {
                data: &wrong,
                width,
                height,
                compress,
            },
            action,
        );
        prop_assert_eq!(
            bad,
            Err(KittyGraphicsError::SizeMismatch {
                expected: expected_len as u64,
                actual: (expected_len + 1) as u64,
            })
        );
    }

    #[test]
    fn encode_placement_and_delete_emit_quiet_well_formed_apc_frames(
        image_id_raw in 1u32..100_000,
        placement in arb_placement(),
    ) {
        let Some(image_id) = NonZeroU32::new(image_id_raw) else {
            return Ok(());
        };
        let placed = encode_placement(image_id, placement);
        prop_assert!(placed.starts_with(&format!("\x1b_Ga=p,i={}", image_id)), "assertion failed");
        prop_assert!(placed.ends_with(",q=2\x1b\\"));
        if let Some(pid) = placement.placement_id {
            prop_assert!(placed.contains(&format!(",p={}", pid)), "assertion failed");
        }
        if let Some(c) = placement.columns {
            prop_assert!(placed.contains(&format!(",c={}", c)), "assertion failed");
        }
        if let Some(r) = placement.rows {
            prop_assert!(placed.contains(&format!(",r={}", r)), "assertion failed");
        }
        if let Some(z) = placement.z_index {
            prop_assert!(placed.contains(&format!(",z={}", z)), "assertion failed");
        }

        let deleted = encode_delete(image_id);
        prop_assert_eq!(deleted, format!("\x1b_Ga=d,d=I,i={image_id},q=2\x1b\\"));
    }

    #[test]
    fn graphics_gate_enforces_kitty_bit_outstanding_queries_and_replies(
        class in arb_payload_class(),
        accept_reply in any::<bool>(),
    ) {
        let Some(img_id) = NonZeroU32::new(7) else {
            return Ok(());
        };
        let rgba_pixel = [0u8; 4];
        let still = StillPayload::Rgba {
            data: &rgba_pixel,
            width: 1,
            height: 1,
            compress: false,
        };

        // Gate without kitty_graphics never opens even if record_answer(_, true) is called
        let mut closed_gate = GraphicsGate::new(false);
        prop_assert_eq!(closed_gate.query(class), None);
        closed_gate.record_answer(class, true);
        prop_assert!(!closed_gate.accepts(class));
        prop_assert_eq!(closed_gate.encode_still(img_id, still, Action::Store), Ok(None));

        // Gate with kitty_graphics ignores unsolicited replies
        let mut gate = GraphicsGate::new(true);
        let ok_reply = format!("Gi={};OK", class.query_id());
        prop_assert!(!gate.observe_reply(ok_reply.as_bytes()));
        prop_assert!(!gate.accepts(class));

        // Querying marks reply as due
        let q = gate.query(class);
        prop_assert_eq!(q.as_deref(), Some(encode_query(class)));
        prop_assert!(!gate.accepts(class));

        let reply = if accept_reply {
            format!("Gi={};OK", class.query_id())
        } else {
            format!("Gi={};EINVAL:unsupported", class.query_id())
        };
        prop_assert!(gate.observe_reply(reply.as_bytes()));
        prop_assert_eq!(gate.accepts(class), accept_reply);

        // Duplicate reply after consumption is ignored
        prop_assert!(!gate.observe_reply(ok_reply.as_bytes()));

        // Re-querying closes the class again until answered
        prop_assert!(gate.query(class).is_some());
        prop_assert!(!gate.accepts(class));
    }
}
