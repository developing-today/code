//! Property-based tests for `id_worlds::kitty_graphics` covering `PayloadClass`
//! query IDs, `PngInfo::parse` validation and geometry caps, APC chunking and
//! framing in `encode_still`/`encode_placement`/`encode_delete`, and
//! `GraphicsGate` probe/query/reply state-machine isolation.

use std::num::NonZeroU32;

use id_worlds::kitty_graphics::{
    Action, CHUNK_CHARS, GraphicsGate, KittyGraphicsError, MAX_STILL_PIXELS, PNG_QUERY,
    PayloadClass, Placement, PngInfo, RGBA_QUERY, RGBA_ZLIB_QUERY, StillPayload, encode_delete,
    encode_placement, encode_query, encode_still,
};
use proptest::prelude::*;

fn synthetic_png_header(width: u32, height: u32, tail_len: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(24 + tail_len);
    bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    bytes.extend_from_slice(&13u32.to_be_bytes());
    bytes.extend_from_slice(b"IHDR");
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.resize(24 + tail_len, 0u8);
    bytes
}

fn arb_class() -> impl Strategy<Value = PayloadClass> {
    prop_oneof![
        Just(PayloadClass::Png),
        Just(PayloadClass::Rgba),
        Just(PayloadClass::RgbaZlib),
    ]
}

proptest! {
    #[test]
    fn payload_class_query_id_bijection_and_constants(id in any::<u32>()) {
        for class in PayloadClass::ALL {
            let qid = class.query_id();
            prop_assert_eq!(PayloadClass::from_query_id(qid), Some(class));
            let query = encode_query(class);
            prop_assert!(query.starts_with("\x1b_Ga=q,"));
            prop_assert!(query.ends_with("\x1b\\"));
            prop_assert!(query.contains(&format!("i={};", qid)), "assertion failed");
        }
        prop_assert_eq!(encode_query(PayloadClass::Png), PNG_QUERY);
        prop_assert_eq!(encode_query(PayloadClass::Rgba), RGBA_QUERY);
        prop_assert_eq!(encode_query(PayloadClass::RgbaZlib), RGBA_ZLIB_QUERY);

        if id != 41 && id != 42 && id != 43 {
            prop_assert_eq!(PayloadClass::from_query_id(id), None);
        }
    }

    #[test]
    fn png_info_parse_geometry_caps_and_fits_within(
        width in prop_oneof![Just(0u32), 1u32..2500u32],
        height in prop_oneof![Just(0u32), 1u32..2500u32],
        max_w in 0u32..2500u32,
        max_h in 0u32..2500u32,
        tail_len in 0usize..32usize,
    ) {
        prop_assert_eq!(PngInfo::parse(&[]), Err(KittyGraphicsError::EmptyPayload));
        prop_assert_eq!(PngInfo::parse(b"not-a-png"), Err(KittyGraphicsError::NotPng));

        let bytes = synthetic_png_header(width, height, tail_len);
        let parsed = PngInfo::parse(&bytes);
        let pixels = u64::from(width) * u64::from(height);
        if width == 0 || height == 0 {
            prop_assert_eq!(parsed, Err(KittyGraphicsError::ZeroDimension));
        } else if pixels > MAX_STILL_PIXELS {
            prop_assert_eq!(parsed, Err(KittyGraphicsError::TooManyPixels(pixels)));
        } else {
            prop_assert_eq!(parsed, Ok(PngInfo { width, height }));
            if let Ok(info) = PngInfo::parse(&bytes) {
                prop_assert_eq!(info.fits_within(max_w, max_h), width <= max_w && height <= max_h);
            }
        }
    }

    #[test]
    fn encode_still_rgba_chunking_framing_and_size_mismatch(
        raw_id in 1u32..10_000u32,
        width in 1u32..48u32,
        height in 1u32..48u32,
        compress in any::<bool>(),
        place in any::<bool>(),
    ) {
        let image_id = NonZeroU32::new(raw_id);
        prop_assert!(image_id.is_some());
        if let Some(id) = image_id {
            let byte_len = usize::try_from(u64::from(width) * u64::from(height) * 4)
                .unwrap_or(0);
            let data = vec![0x5Au8; byte_len];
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

            let action = if place {
                Action::Place(Placement {
                    placement_id: NonZeroU32::new(1),
                    columns: Some(10),
                    rows: Some(5),
                    z_index: Some(-1),
                })
            } else {
                Action::Store
            };

            let encoded = encode_still(id, payload, action);
            prop_assert!(encoded.is_ok());
            if let Ok(seq) = encoded {
                let chunks: Vec<&str> = seq.split("\x1b\\").filter(|s| !s.is_empty()).collect();
                prop_assert!(!chunks.is_empty());
                for (idx, chunk) in chunks.iter().enumerate() {
                    prop_assert!(chunk.starts_with("\x1b_G"));
                    let sep = chunk.find(';');
                    prop_assert!(sep.is_some());
                    if let Some(pos) = sep {
                        let header = &chunk[3..pos];
                        let body = &chunk[pos + 1..];
                        prop_assert!(body.len() <= CHUNK_CHARS);
                        let is_last = idx + 1 == chunks.len();
                        let expected_m = if is_last { "m=0" } else { "m=1" };
                        prop_assert!(header.contains(expected_m));
                        prop_assert!(header.contains("q=2"));
                        if idx == 0 {
                            prop_assert!(header.contains("f=32,t=d"));
                            prop_assert!(header.contains(&format!("s={},v={}", width, height)), "assertion failed");
                            prop_assert!(header.contains(&format!("i={}", id)), "assertion failed");
                            prop_assert_eq!(header.contains("o=z"), compress);
                        }
                    }
                }
            }

            // Truncated RGBA buffer must fail with SizeMismatch.
            let bad_payload = StillPayload::Rgba {
                data: &data[..byte_len.saturating_sub(1)],
                width,
                height,
                compress,
            };
            let bad = encode_still(id, bad_payload, Action::Store);
            prop_assert_eq!(
                bad,
                Err(KittyGraphicsError::SizeMismatch {
                    expected: u64::from(width) * u64::from(height) * 4,
                    actual: u64::try_from(byte_len.saturating_sub(1)).unwrap_or(u64::MAX),
                })
            );
        }
    }

    #[test]
    fn encode_placement_and_delete_format_keys(
        raw_id in 1u32..50_000u32,
        pid in prop_oneof![Just(None), (1u32..1000u32).prop_map(NonZeroU32::new)],
        cols in prop_oneof![Just(None), (1u16..300u16).prop_map(Some)],
        rows in prop_oneof![Just(None), (1u16..100u16).prop_map(Some)],
        z in prop_oneof![Just(None), (-100i32..100i32).prop_map(Some)],
    ) {
        if let Some(id) = NonZeroU32::new(raw_id) {
            let placement = Placement {
                placement_id: pid,
                columns: cols,
                rows,
                z_index: z,
            };
            let placed = encode_placement(id, placement);
            prop_assert!(placed.starts_with(&format!("\x1b_Ga=p,i={}", id)), "assertion failed");
            prop_assert!(placed.ends_with(",q=2\x1b\\"));
            if let Some(p) = pid {
                prop_assert!(placed.contains(&format!(",p={}", p)), "assertion failed");
            }
            if let Some(c) = cols {
                prop_assert!(placed.contains(&format!(",c={}", c)), "assertion failed");
            }
            if let Some(r) = rows {
                prop_assert!(placed.contains(&format!(",r={}", r)), "assertion failed");
            }
            if let Some(zv) = z {
                prop_assert!(placed.contains(&format!(",z={}", zv)), "assertion failed");
            }

            let deleted = encode_delete(id);
            prop_assert_eq!(deleted, format!("\x1b_Ga=d,d=I,i={id},q=2\x1b\\"));
        }
    }

    #[test]
    fn graphics_gate_probe_query_and_reply_state_machine(
        kitty_probe in any::<bool>(),
        target in arb_class(),
        ok_reply in any::<bool>(),
    ) {
        let mut gate = GraphicsGate::new(kitty_probe);
        let id = NonZeroU32::new(1);
        prop_assert!(id.is_some());

        // Initially shut for all classes; unsolicited OK reply is ignored.
        let unsolicited = format!("Gi={};OK", target.query_id());
        prop_assert!(!gate.observe_reply(unsolicited.as_bytes()));
        prop_assert!(!gate.accepts(target));

        // When gate is shut, encode_still returns Ok(None) even on invalid empty payload.
        if let Some(nz) = id {
            prop_assert_eq!(
                gate.encode_still(nz, StillPayload::Png(&[]), Action::Store),
                Ok(None)
            );
        }

        let q = gate.query(target);
        if !kitty_probe {
            prop_assert_eq!(q, None);
            prop_assert!(!gate.observe_reply(unsolicited.as_bytes()));
            prop_assert!(!gate.accepts(target));
        } else {
            prop_assert_eq!(q.as_deref(), Some(encode_query(target)));
            let reply = if ok_reply {
                format!("Gi={};OK", target.query_id())
            } else {
                format!("Gi={};EINVAL:unsupported", target.query_id())
            };
            prop_assert!(gate.observe_reply(reply.as_bytes()));
            // Duplicate reply after consumption is ignored.
            prop_assert!(!gate.observe_reply(reply.as_bytes()));
            prop_assert_eq!(gate.accepts(target), ok_reply);

            // Other classes stay unaffected.
            for other in PayloadClass::ALL {
                if other != target {
                    prop_assert!(!gate.accepts(other));
                }
            }

            // Re-querying closes the class again until answered.
            prop_assert!(gate.query(target).is_some());
            prop_assert!(!gate.accepts(target));
        }
    }
}
