//! Property-based tests for `world_session::{types, gesture, tilt, graph_zoom, hex}`
//! (Wave 5 #7 audit, Refs #20785).

#![allow(missing_docs)]

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use id_worlds::world_session::{
    AngularRateSample, AngularRateSampleError, MAX_ADMIN_TOKEN_BYTES, decode_hex, encode_hex,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_session_hex_roundtrip_and_invalid_rejection(
        bytes in prop::collection::vec(any::<u8>(), 0..128),
        bad_char in "[g-zG-Z!@#$%^&*]",
    ) {
        prop_assert!(MAX_ADMIN_TOKEN_BYTES > 0);
        let encoded = encode_hex(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert!(encoded.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(decode_hex(&encoded), Some(bytes));

        // Uppercase hex must also decode cleanly.
        let upper = encoded.to_ascii_uppercase();
        prop_assert_eq!(decode_hex(&upper), decode_hex(&encoded));

        // Odd-length or non-hex inputs must return None.
        prop_assert_eq!(decode_hex(&format!("{encoded}a")), None);
        prop_assert_eq!(decode_hex(&format!("{bad_char}0")), None);
    }

    #[test]
    fn prop_angular_rate_sample_accepts_finite_and_rejects_non_finite(
        x in -1000.0f64..1000.0f64,
        y in -1000.0f64..1000.0f64,
        z in -1000.0f64..1000.0f64,
        elapsed_us in any::<u64>(),
    ) {
        let sample = AngularRateSample::new(x, y, z, elapsed_us);
        prop_assert!(sample.is_ok());
        if let Ok(s) = sample {
            prop_assert_eq!(s.x_rad_s(), x);
            prop_assert_eq!(s.y_rad_s(), y);
            prop_assert_eq!(s.z_rad_s(), z);
            prop_assert_eq!(s.elapsed_since_activation_us(), elapsed_us);
        }

        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            prop_assert_eq!(
                AngularRateSample::new(bad, y, z, elapsed_us),
                Err(AngularRateSampleError::NonFiniteRate)
            );
            prop_assert_eq!(
                AngularRateSample::new(x, bad, z, elapsed_us),
                Err(AngularRateSampleError::NonFiniteRate)
            );
            prop_assert_eq!(
                AngularRateSample::new(x, y, bad, elapsed_us),
                Err(AngularRateSampleError::NonFiniteRate)
            );
        }
    }

    #[test]
    fn prop_graph_zoom_model_keeps_scale_clamped_and_finite(
        ops in prop::collection::vec((0u8..4u8, 1u64..4u64, -500.0f64..500.0f64, -500.0f64..500.0f64), 1..24),
    ) {
        let mut model = GraphZoomModel::default();
        for (kind, pid, x, y) in ops {
            let input = match kind {
                0 => ZoomInput::Down { pointer_id: pid, x, y },
                1 => ZoomInput::Move { pointer_id: pid, x, y },
                2 => ZoomInput::Up { pointer_id: pid },
                _ => ZoomInput::Cancel,
            };
            let snap = model.handle(input);
            prop_assert!(snap.transform.scale.is_finite());
            prop_assert!(snap.transform.offset_x.is_finite());
            prop_assert!(snap.transform.offset_y.is_finite());
            prop_assert!(snap.transform.scale >= MIN_GRAPH_SCALE);
            prop_assert!(snap.transform.scale <= MAX_GRAPH_SCALE);
        }

        // Cancelling and releasing all pointers must leave the scale clamped and finite.
        let cancelled = model.handle(ZoomInput::Cancel);
        prop_assert!(matches!(
            cancelled.gesture,
            ZoomGesture::Cancelled | ZoomGesture::Idle
        ));
        prop_assert!(cancelled.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(cancelled.transform.scale <= MAX_GRAPH_SCALE);
    }
}
