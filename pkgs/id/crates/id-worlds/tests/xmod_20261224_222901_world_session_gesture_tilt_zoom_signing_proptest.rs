//! Additive property-based tests for `id_worlds::world_session::{signing, tilt,
//! hex, graph_zoom}` and static audit of `gesture` (Run `20261224-222901`).

use id_worlds::world_session::graph_zoom::{
    GraphZoomModel, MAX_GRAPH_SCALE, MIN_GRAPH_SCALE, ZoomGesture, ZoomInput,
};
use id_worlds::world_session::{
    AngularRateSample, AngularRateSampleError, decode_hex, encode_hex, module_hash,
    module_signing_message, secret_eq,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn hex_encode_decode_is_bijective_and_rejects_malformed_inputs(
        bytes in proptest::collection::vec(any::<u8>(), 0..96),
    ) {
        let lower = encode_hex(&bytes);
        prop_assert_eq!(lower.len(), bytes.len() * 2);
        prop_assert_eq!(decode_hex(&lower), Some(bytes.clone()));
        prop_assert_eq!(decode_hex(&lower.to_ascii_uppercase()), Some(bytes));

        let odd = format!("{lower}a");
        prop_assert_eq!(decode_hex(&odd), None);
        prop_assert_eq!(decode_hex("zz"), None);
    }

    #[test]
    fn module_hash_signing_message_and_secret_eq_invariants(
        a in proptest::collection::vec(any::<u8>(), 0..128),
        b in proptest::collection::vec(any::<u8>(), 0..128),
    ) {
        let h1 = module_hash(&a);
        let h2 = module_hash(&a);
        prop_assert_eq!(&h1, &h2);
        prop_assert_eq!(h1.len(), 64);

        let msg_a = module_signing_message(&a);
        let msg_b = module_signing_message(&b);
        prop_assert!(!msg_a.is_empty());
        if a == b {
            prop_assert_eq!(msg_a, msg_b);
        }

        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));
    }

    #[test]
    fn angular_rate_sample_accepts_finite_axes_and_rejects_non_finite(
        x in -1000.0f64..1000.0f64,
        y in -1000.0f64..1000.0f64,
        z in -1000.0f64..1000.0f64,
        elapsed_us in any::<u64>(),
    ) {
        let Ok(sample) = AngularRateSample::new(x, y, z, elapsed_us) else {
            return Err(TestCaseError::fail("finite AngularRateSample rejected"));
        };
        prop_assert_eq!(sample.x_rad_s(), x);
        prop_assert_eq!(sample.y_rad_s(), y);
        prop_assert_eq!(sample.z_rad_s(), z);
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);

        prop_assert_eq!(
            AngularRateSample::new(f64::NAN, y, z, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );
        prop_assert_eq!(
            AngularRateSample::new(x, f64::INFINITY, z, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );
        prop_assert_eq!(
            AngularRateSample::new(x, y, f64::NEG_INFINITY, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );
    }

    #[test]
    fn graph_zoom_model_clamps_scale_and_resets_to_idle_on_cancel(
        x1 in 0.0f64..400.0f64,
        y1 in 0.0f64..400.0f64,
        dx in 10.0f64..300.0f64,
        dy in 10.0f64..300.0f64,
        scale_move in -200.0f64..600.0f64,
    ) {
        let mut model = GraphZoomModel::default();
        let s1 = model.handle(ZoomInput::Down {
            pointer_id: 1,
            x: x1,
            y: y1,
        });
        prop_assert_eq!(s1.gesture, ZoomGesture::Single { pointer_id: 1 });

        let s2 = model.handle(ZoomInput::Down {
            pointer_id: 2,
            x: x1 + dx,
            y: y1 + dy,
        });
        prop_assert_eq!(
            s2.gesture,
            ZoomGesture::Pinch {
                first_pointer_id: 1,
                second_pointer_id: 2,
            }
        );

        let moved = model.handle(ZoomInput::Move {
            pointer_id: 2,
            x: (x1 + dx + scale_move).max(x1 + 1.0),
            y: (y1 + dy + scale_move).max(y1 + 1.0),
        });
        prop_assert!(moved.transform.scale.is_finite());
        prop_assert!(moved.transform.scale >= MIN_GRAPH_SCALE);
        prop_assert!(moved.transform.scale <= MAX_GRAPH_SCALE);
        prop_assert!(moved.transform.offset_x.is_finite());
        prop_assert!(moved.transform.offset_y.is_finite());

        let cancelled = model.handle(ZoomInput::Cancel);
        prop_assert_eq!(cancelled.gesture, ZoomGesture::Idle);
    }
}
