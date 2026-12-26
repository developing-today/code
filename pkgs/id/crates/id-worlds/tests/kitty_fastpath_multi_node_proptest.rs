//! Property-based invariants for `kitty_fastpath` and `multi_node_session::trust`.

use std::num::NonZeroU32;

use ed25519_dalek::SigningKey;
use id_worlds::kitty_fastpath::{
    FastpathError, FrameRect, PixelFormat, PlaceholderSupport, ShmTransfer, encode_compose,
    encode_frame, encode_placeholder_query, encode_virtual_placement, parse_placeholder_reply,
};
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossWorldFrame, HostAttestation,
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
    (any::<bool>(), "[a-zA-Z0-9._-]{1,40}").prop_map(|(lead, body)| {
        if lead {
            format!("/{body}")
        } else {
            body
        }
    })
}

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,20}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn kitty_shm_transfer_and_frame_rect_bounds_are_checked(
        raw_id in 1u32..10_000u32,
        format in pixel_format_strategy(),
        root_w in 1u32..4096u32,
        root_h in 1u32..4096u32,
        rect_x_frac in 0u32..4096u32,
        rect_y_frac in 0u32..4096u32,
        shm_name in valid_shm_name_strategy(),
        frame_num in 1u32..100u32,
        cols in 1u32..256u32,
        rows in 1u32..256u32,
    ) {
        let image_id = NonZeroU32::new(raw_id);
        prop_assert!(image_id.is_some());
        if let Some(image_id) = image_id {
            let transfer = ShmTransfer::encode(image_id, format, root_w, root_h, &shm_name);
            prop_assert!(transfer.is_ok());
            if let Ok(transfer) = transfer {
                prop_assert_eq!(&transfer.name, &shm_name);
                prop_assert!(transfer.sequence.starts_with("\x1b_Ga=t,"));
                prop_assert!(transfer.sequence.contains(",t=s,"));
                prop_assert!(transfer.sequence.ends_with("\x1b\\"));
            }

            prop_assert!(matches!(
                ShmTransfer::encode(image_id, format, root_w, root_h, ""),
                Err(FastpathError::InvalidShmName(_))
            ));
            prop_assert!(matches!(
                ShmTransfer::encode(image_id, format, root_w, root_h, "/"),
                Err(FastpathError::InvalidShmName(_))
            ));
            prop_assert!(matches!(
                ShmTransfer::encode(image_id, format, root_w, root_h, "/a/b"),
                Err(FastpathError::InvalidShmName(_))
            ));
            let too_long = format!("/{}", "a".repeat(255));
            prop_assert!(matches!(
                ShmTransfer::encode(image_id, format, root_w, root_h, &too_long),
                Err(FastpathError::InvalidShmName(_))
            ));

            let rx = rect_x_frac % root_w;
            let ry = rect_y_frac % root_h;
            let rw = (root_w - rx).max(1);
            let rh = (root_h - ry).max(1);
            let valid_rect = FrameRect {
                x: rx,
                y: ry,
                width: rw,
                height: rh,
            };
            let frame = encode_frame(image_id, format, root_w, root_h, valid_rect, "AAAA");
            prop_assert!(frame.is_ok());
            if let Ok(seq) = frame {
                prop_assert!(seq.starts_with("\x1b_Ga=f,"));
                prop_assert!(seq.ends_with(";AAAA\x1b\\"));
            }

            let zero_rect = FrameRect {
                x: 0,
                y: 0,
                width: 0,
                height: 1,
            };
            prop_assert!(matches!(
                encode_frame(image_id, format, root_w, root_h, zero_rect, "AAAA"),
                Err(FastpathError::InvalidRect(_))
            ));

            let overflow_rect = FrameRect {
                x: u32::MAX,
                y: 0,
                width: 1,
                height: 1,
            };
            prop_assert!(matches!(
                encode_frame(image_id, format, root_w, root_h, overflow_rect, "AAAA"),
                Err(FastpathError::InvalidRect(_))
            ));

            let compose = encode_compose(image_id, frame_num, rx, ry);
            prop_assert!(compose.starts_with("\x1b_Ga=c,"));
            prop_assert!(compose.ends_with("\x1b\\"));

            if let (Some(c), Some(r)) = (NonZeroU32::new(cols), NonZeroU32::new(rows)) {
                let virt = encode_virtual_placement(image_id, c, r);
                prop_assert!(virt.starts_with("\x1b_Ga=p,U=1,"));
                prop_assert!(virt.ends_with(",q=2\x1b\\"));
            }
        }
    }

    #[test]
    fn kitty_placeholder_reply_correlates_query_id_and_flags(
        raw_id in 1u32..50_000u32,
        other_raw_id in 1u32..50_000u32,
        unicode_flag in any::<bool>(),
        cursor_flag in any::<bool>(),
    ) {
        prop_assume!(raw_id != other_raw_id);
        if let (Some(qid), Some(other_id)) = (NonZeroU32::new(raw_id), NonZeroU32::new(other_raw_id)) {
            let query = encode_placeholder_query(qid);
            prop_assert!(query.starts_with("\x1b_Ga=q,"));
            prop_assert!(query.ends_with(",e=T,U=1,C=1\x1b\\"));

            let u_val = u8::from(unicode_flag);
            let c_val = u8::from(cursor_flag);
            let reply = format!("\x1b_Gi={qid},e=T,U={u_val},C={c_val};OK\x1b\\");
            prop_assert_eq!(
                parse_placeholder_reply(reply.as_bytes(), qid),
                Some(PlaceholderSupport {
                    unicode_placeholders: unicode_flag,
                    unchanged_cursor: cursor_flag,
                })
            );
            prop_assert_eq!(parse_placeholder_reply(reply.as_bytes(), other_id), None);

            let err_reply = format!("\x1b_Gi={qid},e=T,U=1,C=1;EINVAL\x1b\\");
            prop_assert_eq!(parse_placeholder_reply(err_reply.as_bytes(), qid), None);

            let oversized = vec![b'a'; 129];
            prop_assert_eq!(parse_placeholder_reply(&oversized, qid), None);
        }
    }

    #[test]
    fn host_attestation_and_cross_world_frame_sign_verify_and_tamper_evidence(
        key_seed in proptest::array::uniform32(any::<u8>()),
        world_id in world_id_strategy(),
        target_world in world_id_strategy(),
        participant in world_id_strategy(),
        epoch in 0u64..100_000u64,
        policy_digest in proptest::array::uniform32(any::<u8>()),
        allow_write in any::<bool>(),
        issued_at_ms in 0u64..10_000_000_000u64,
        ttl_ms in 1u64..3_600_000u64,
        nonce in 1u64..100_000u64,
        payload in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(world_id != target_world);
        let signing_key = SigningKey::from_bytes(&key_seed);

        prop_assert_eq!(
            HostAttestation::sign(
                &signing_key,
                "   ",
                epoch,
                policy_digest,
                allow_write,
                issued_at_ms,
                ttl_ms,
            ),
            Err(CrossHostTrustError::EmptyField { field: "world_id" })
        );
        prop_assert!(matches!(
            HostAttestation::sign(
                &signing_key,
                &world_id,
                epoch,
                policy_digest,
                allow_write,
                issued_at_ms,
                0,
            ),
            Err(CrossHostTrustError::InvalidTtl { ttl_ms: 0, .. })
        ), "assertion failed");

        let att = HostAttestation::sign(
            &signing_key,
            &world_id,
            epoch,
            policy_digest,
            allow_write,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert!(att.is_ok());
        if let Ok(att) = att {
            prop_assert_eq!(att.verify_signature(), Ok(()));
            prop_assert_eq!(att.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));

            let mut tampered = att.clone();
            tampered.epoch = tampered.epoch.wrapping_add(1);
            prop_assert_eq!(
                tampered.verify_signature(),
                Err(CrossHostTrustError::InvalidSignature)
            );

            let att_json = serde_json::to_string(&att);
            prop_assert!(att_json.is_ok());
            if let Ok(encoded) = att_json {
                let decoded: Result<HostAttestation, _> = serde_json::from_str(&encoded);
                prop_assert_eq!(decoded.ok(), Some(att.clone()));
            }

            prop_assert_eq!(
                CrossWorldFrame::sign(&signing_key, att.clone(), "", &participant, nonce, payload.clone()),
                Err(CrossHostTrustError::EmptyField {
                    field: "target_world_id",
                })
            );
            prop_assert_eq!(
                CrossWorldFrame::sign(&signing_key, att.clone(), &target_world, "  ", nonce, payload.clone()),
                Err(CrossHostTrustError::EmptyField {
                    field: "source_participant_id",
                })
            );

            let frame = CrossWorldFrame::sign(
                &signing_key,
                att,
                &target_world,
                &participant,
                nonce,
                payload,
            );
            prop_assert!(frame.is_ok());
            if let Ok(frame) = frame {
                let frame_json = serde_json::to_string(&frame);
                prop_assert!(frame_json.is_ok());
                if let Ok(encoded) = frame_json {
                    let decoded: Result<CrossWorldFrame, _> = serde_json::from_str(&encoded);
                    prop_assert_eq!(decoded.ok(), Some(frame));
                }
            }
        }
    }
}
