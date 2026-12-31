//! Integration regression tests for `id_core::wearable_checklist` (`Refs #20785`).
//!
//! Covers fail-closed ambient/locked face masking, expiry boundaries, fixed-size
//! v1 companion tap codec bounds, and fresh phone-side authority verification.

use std::cell::Cell;

use id_core::wearable_checklist::{
    WEARABLE_TAP_V1_BYTES, WearableContext, WearableFace, WearablePin, WearableTap,
    check_wearable_payload_on_phone, check_wearable_tap_on_phone, decode_wearable_tap_v1,
    encode_wearable_tap_v1, wearable_checklist,
};

const SAMPLE_PIN: WearablePin = WearablePin {
    lookup_key: [0x5A; 16],
    expires_at_unix_s: 1_700_000_100,
};

const LIVE_CTX: WearableContext = WearableContext {
    ambient_or_locked: false,
    current_pairing_and_reader: true,
    can_contact_phone: true,
    now_unix_s: 1_700_000_099,
};

#[test]
fn ambient_or_locked_always_returns_generic_face_without_tap() {
    let locked = WearableContext {
        ambient_or_locked: true,
        ..LIVE_CTX
    };
    let expired_pin = WearablePin {
        expires_at_unix_s: 10,
        ..SAMPLE_PIN
    };
    for candidate in [None, Some(SAMPLE_PIN), Some(expired_pin)] {
        assert_eq!(
            wearable_checklist(candidate, locked),
            (WearableFace::Generic, WearableTap::None)
        );
    }
}

#[test]
fn checklist_availability_enforces_expiry_pairing_and_reachability() {
    assert_eq!(
        wearable_checklist(Some(SAMPLE_PIN), LIVE_CTX),
        (
            WearableFace::AvailableShortcut,
            WearableTap::CheckOnPhone(SAMPLE_PIN.lookup_key)
        )
    );
    assert_eq!(
        wearable_checklist(None, LIVE_CTX),
        (WearableFace::Unavailable, WearableTap::None)
    );

    let ineligible_contexts = [
        WearableContext {
            now_unix_s: SAMPLE_PIN.expires_at_unix_s,
            ..LIVE_CTX
        },
        WearableContext {
            now_unix_s: SAMPLE_PIN.expires_at_unix_s + 1,
            ..LIVE_CTX
        },
        WearableContext {
            current_pairing_and_reader: false,
            ..LIVE_CTX
        },
        WearableContext {
            can_contact_phone: false,
            ..LIVE_CTX
        },
    ];
    for ctx in ineligible_contexts {
        assert_eq!(
            wearable_checklist(Some(SAMPLE_PIN), ctx),
            (WearableFace::Unavailable, WearableTap::None)
        );
    }
}

#[test]
fn companion_tap_v1_codec_is_strict_17_bytes_with_version_prefix() {
    assert_eq!(WEARABLE_TAP_V1_BYTES, 17);
    assert_eq!(encode_wearable_tap_v1(WearableTap::None), None);

    let tap = WearableTap::CheckOnPhone(SAMPLE_PIN.lookup_key);
    let encoded = encode_wearable_tap_v1(tap);
    assert!(encoded.is_some());
    if let Some(bytes) = encoded {
        assert_eq!(bytes[0], 1);
        assert_eq!(&bytes[1..], &SAMPLE_PIN.lookup_key);
        assert_eq!(decode_wearable_tap_v1(&bytes), Some(tap));

        assert_eq!(decode_wearable_tap_v1(&[]), None);
        assert_eq!(decode_wearable_tap_v1(&bytes[..16]), None);

        let mut wrong_ver = bytes;
        wrong_ver[0] = 2;
        assert_eq!(decode_wearable_tap_v1(&wrong_ver), None);

        let mut trailing = bytes.to_vec();
        trailing.push(0x00);
        assert_eq!(decode_wearable_tap_v1(&trailing), None);
    }
}

#[test]
fn phone_side_check_requires_matching_pin_live_context_and_fresh_auth() {
    let tap = WearableTap::CheckOnPhone(SAMPLE_PIN.lookup_key);
    let Some(payload) = encode_wearable_tap_v1(tap) else {
        assert!(false, "CheckOnPhone must encode to v1 payload");
        return;
    };

    let current = Some((SAMPLE_PIN, "groceries-list"));
    let other_pin = Some((
        WearablePin {
            lookup_key: [0x99; 16],
            ..SAMPLE_PIN
        },
        "other-list",
    ));

    let auth_calls = Cell::new(0_usize);
    let allow = Cell::new(true);
    let authorizer = |_: &str| {
        auth_calls.set(auth_calls.get() + 1);
        allow.get()
    };

    // Ineligible calls must fail closed before invoking authorizer.
    assert_eq!(
        check_wearable_tap_on_phone(WearableTap::None, current, LIVE_CTX, authorizer),
        None
    );
    assert_eq!(
        check_wearable_payload_on_phone(&payload, None, LIVE_CTX, authorizer),
        None
    );
    assert_eq!(
        check_wearable_payload_on_phone(&payload, other_pin, LIVE_CTX, authorizer),
        None
    );
    assert_eq!(
        check_wearable_payload_on_phone(
            &payload,
            current,
            WearableContext {
                now_unix_s: SAMPLE_PIN.expires_at_unix_s,
                ..LIVE_CTX
            },
            authorizer,
        ),
        None
    );
    assert_eq!(auth_calls.get(), 0);

    // Live authorized call succeeds and invokes authorizer once.
    assert_eq!(
        check_wearable_payload_on_phone(&payload, current, LIVE_CTX, authorizer),
        Some("groceries-list")
    );
    assert_eq!(auth_calls.get(), 1);

    // Revoking grant denies immediately on the next check without caching.
    allow.set(false);
    assert_eq!(
        check_wearable_payload_on_phone(&payload, current, LIVE_CTX, authorizer),
        None
    );
    assert_eq!(auth_calls.get(), 2);
}
