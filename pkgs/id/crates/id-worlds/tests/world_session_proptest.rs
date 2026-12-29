//! Property-based integration tests for `id_worlds::world_session` (Refs #20785).

#![allow(missing_docs)]

use id_worlds::world_session::{
    AngularRateSample, AngularRateSampleError, MAX_ADMIN_TOKEN_BYTES, MAX_FRAME_BYTES,
    MAX_RECORDS_PAGE_BYTES, decode_hex, encode_hex, module_hash, module_signing_message, secret_eq,
};
use proptest::prelude::*;

fn finite_f64() -> impl Strategy<Value = f64> {
    any::<f64>().prop_filter("finite f64", |v| v.is_finite())
}

fn non_finite_f64() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY)]
}

proptest! {
    #[test]
    fn hex_encode_decode_roundtrip_and_case_insensitivity(
        bytes in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let lower = encode_hex(&bytes);
        prop_assert_eq!(lower.len(), bytes.len() * 2);
        prop_assert!(
            lower
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        prop_assert_eq!(decode_hex(&lower), Some(bytes.clone()));

        let upper = lower.to_ascii_uppercase();
        prop_assert_eq!(decode_hex(&upper), Some(bytes));
    }

    #[test]
    fn hex_decode_rejects_odd_length_and_non_hex(
        bytes in prop::collection::vec(any::<u8>(), 0..64),
        nibble in prop::sample::select(vec!['0', '9', 'a', 'f', 'A', 'F']),
        bad_char in "[g-zG-Z!@#$%^&*()_+=\\-]",
    ) {
        let mut odd = encode_hex(&bytes);
        odd.push(nibble);
        prop_assert_eq!(decode_hex(&odd), None);

        let with_bad = format!("{}{bad_char}0", encode_hex(&bytes));
        prop_assert_eq!(decode_hex(&with_bad), None);
    }

    #[test]
    fn module_signing_message_domain_separation_and_hash_determinism(
        a in prop::collection::vec(any::<u8>(), 0..256),
        b in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        const PREFIX: &[u8] = b"developing-today/id-world-module/v1\0";
        let msg_a = module_signing_message(&a);
        prop_assert_eq!(msg_a.len(), PREFIX.len() + 32);
        prop_assert!(msg_a.starts_with(PREFIX));
        prop_assert_eq!(msg_a, module_signing_message(&a));

        let hash_a1 = module_hash(&a);
        let hash_a2 = module_hash(&a);
        prop_assert_eq!(hash_a1.len(), 64);
        prop_assert_eq!(&hash_a1, &hash_a2);

        if a != b {
            prop_assert_ne!(hash_a1, module_hash(&b));
        }
    }

    #[test]
    fn secret_eq_matches_equality_and_is_symmetric(
        a in prop::collection::vec(any::<u8>(), 0..128),
        b in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        prop_assert!(secret_eq(&a, &a));
        prop_assert_eq!(secret_eq(&a, &b), a == b);
        prop_assert_eq!(secret_eq(&a, &b), secret_eq(&b, &a));
    }

    #[test]
    fn angular_rate_sample_preserves_finite_and_rejects_non_finite(
        x in finite_f64(),
        y in finite_f64(),
        z in finite_f64(),
        bad in non_finite_f64(),
        bad_axis in 0usize..3,
        elapsed_us in any::<u64>(),
    ) {
        let sample = match AngularRateSample::new(x, y, z, elapsed_us) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("finite sample rejected: {err}"))),
        };
        prop_assert_eq!(sample.x_rad_s(), x);
        prop_assert_eq!(sample.y_rad_s(), y);
        prop_assert_eq!(sample.z_rad_s(), z);
        prop_assert_eq!(sample.elapsed_since_activation_us(), elapsed_us);

        let (bx, by, bz) = match bad_axis {
            0 => (bad, y, z),
            1 => (x, bad, z),
            _ => (x, y, bad),
        };
        prop_assert_eq!(
            AngularRateSample::new(bx, by, bz, elapsed_us),
            Err(AngularRateSampleError::NonFiniteRate)
        );
    }

    #[test]
    fn session_constants_are_positive(_unit in Just(())) {
        prop_assert!(MAX_FRAME_BYTES > 0);
        prop_assert!(MAX_ADMIN_TOKEN_BYTES > 0);
        prop_assert!(MAX_RECORDS_PAGE_BYTES > 0);
    }
}
