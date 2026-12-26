//! Conservative first-slice display policy for a wearable checklist shortcut.
//!
//! The adapter owns per-seat pin storage, lock/pairing signals, and invoking the
//! phone's real reader authorization check. Nothing here resolves an ID URI.

/// A device-local lookup key plus a hard expiry, not a grant or an object ID.
/// The pin store must discard the mapping on removal, re-pairing or sign-out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WearablePin {
    /// The device-local lookup key identifying the pinned target.
    pub lookup_key: [u8; 16],
    /// Unix time in seconds at which the pin stops being honored.
    pub expires_at_unix_s: u64,
}

/// The phone and watch state a checklist decision is made from.
///
/// Supplied by the adapter: lock state, pairing and reader state,
/// phone reachability, and the current time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WearableContext {
    /// Whether the watch face is in ambient mode or the device is locked.
    pub ambient_or_locked: bool,
    /// Whether the current pairing holds and the phone-side reader is available.
    pub current_pairing_and_reader: bool,
    /// Whether the watch can currently reach the paired phone.
    pub can_contact_phone: bool,
    /// Current time as Unix seconds, compared against pin expiry.
    pub now_unix_s: u64,
}

/// Rendered faces never contain checklist text, status, or target identifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WearableFace {
    /// The indistinguishable face used when locked, ambient, or not eligible.
    Generic,
    /// The face offering the checklist shortcut while the pin is live.
    AvailableShortcut,
    /// The face shown when no live pin makes the shortcut available.
    Unavailable,
}

/// The only interactive action. This key starts a fresh phone-side check and
/// must not be accepted in place of the phone's current session and authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WearableTap {
    /// No action; the tap carries no key and starts no check.
    None,
    /// Ask the phone to run a fresh check for the target named by this lookup key.
    CheckOnPhone([u8; 16]),
}

/// Size of one version-1 companion tap message: version byte, then opaque key.
pub const WEARABLE_TAP_V1_BYTES: usize = 17;

/// Encode an eligible tap for the paired phone. No-action has no payload.
/// This message conveys neither the checklist target nor phone authority.
#[must_use]
pub fn encode_wearable_tap_v1(tap: WearableTap) -> Option<[u8; WEARABLE_TAP_V1_BYTES]> {
    let WearableTap::CheckOnPhone(key) = tap else {
        return None;
    };
    let mut out = [1; WEARABLE_TAP_V1_BYTES];
    out[1..].copy_from_slice(&key);
    Some(out)
}

/// Decode one complete local companion message without allocation.
/// The receiver still has to check pairing, the current pin and authorization.
#[must_use]
pub fn decode_wearable_tap_v1(payload: &[u8]) -> Option<WearableTap> {
    let (&1, key) = payload.split_first()? else {
        return None;
    };
    Some(WearableTap::CheckOnPhone(key.try_into().ok()?))
}

/// Decide the face and tap for the current pin and context.
///
/// The generic face is returned while ambient or locked. The
/// available shortcut, with a tap carrying the pin's lookup key, is
/// returned only while the pin is unexpired, the pairing and reader
/// are current, and the phone can be contacted; otherwise the
/// unavailable face is returned with no tap.
#[must_use]
pub const fn wearable_checklist(
    pin: Option<WearablePin>,
    context: WearableContext,
) -> (WearableFace, WearableTap) {
    if context.ambient_or_locked {
        return (WearableFace::Generic, WearableTap::None);
    }
    if let Some(pin) = pin
        && context.current_pairing_and_reader
        && context.can_contact_phone
        && context.now_unix_s < pin.expires_at_unix_s
    {
        return (
            WearableFace::AvailableShortcut,
            WearableTap::CheckOnPhone(pin.lookup_key),
        );
    }
    (WearableFace::Unavailable, WearableTap::None)
}

/// Match a watch tap against the phone's current local pin, then query current
/// reader authority for the selected target.
///
/// The returned target is suitable
/// only for the immediate open; the lookup key is never its authorization.
///
/// The adapter supplies the current pairing and reader state, current time,
/// and the authorization check. This does not persist a pin or open anything.
#[must_use]
pub fn check_wearable_tap_on_phone<T: ?Sized>(
    tap: WearableTap,
    current: Option<(WearablePin, &T)>,
    context: WearableContext,
    authorize_now: impl FnOnce(&T) -> bool,
) -> Option<&T> {
    let (pin, target) = current?;
    if tap == WearableTap::None || wearable_checklist(Some(pin), context).1 != tap {
        return None;
    }
    authorize_now(target).then_some(target)
}

/// Handle one complete companion payload using the current phone state.
/// This does not cache an authorization result or open the target.
#[must_use]
pub fn check_wearable_payload_on_phone<'a, T: ?Sized>(
    payload: &[u8],
    current: Option<(WearablePin, &'a T)>,
    context: WearableContext,
    authorize_now: impl FnOnce(&T) -> bool,
) -> Option<&'a T> {
    let tap = decode_wearable_tap_v1(payload)?;
    check_wearable_tap_on_phone(tap, current, context, authorize_now)
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    use super::{
        WEARABLE_TAP_V1_BYTES, WearableContext, WearableFace, WearablePin, WearableTap,
        check_wearable_payload_on_phone, check_wearable_tap_on_phone, decode_wearable_tap_v1,
        encode_wearable_tap_v1, wearable_checklist,
    };

    const PIN: WearablePin = WearablePin {
        lookup_key: [3; 16],
        expires_at_unix_s: 60,
    };
    const LIVE: WearableContext = WearableContext {
        ambient_or_locked: false,
        current_pairing_and_reader: true,
        can_contact_phone: true,
        now_unix_s: 59,
    };

    #[test]
    fn ambient_or_locked_face_cannot_distinguish_missing_live_or_expired_pin() {
        for pin in [
            None,
            Some(PIN),
            Some(WearablePin {
                expires_at_unix_s: 1,
                ..PIN
            }),
        ] {
            assert_eq!(
                wearable_checklist(
                    pin,
                    WearableContext {
                        ambient_or_locked: true,
                        ..LIVE
                    },
                ),
                (WearableFace::Generic, WearableTap::None),
            );
        }
    }

    #[test]
    fn phone_tap_requires_current_pin_and_fresh_reader_authority() {
        const TAP: WearableTap = WearableTap::CheckOnPhone([3; 16]);
        let current = Some((PIN, "synthetic checklist target"));
        let replacement = Some((
            WearablePin {
                lookup_key: [4; 16],
                ..PIN
            },
            "new target",
        ));

        for (tap, pin, context) in [
            (WearableTap::None, current, LIVE),
            (TAP, None, LIVE),
            (TAP, replacement, LIVE),
            (
                TAP,
                current,
                WearableContext {
                    now_unix_s: 60,
                    ..LIVE
                },
            ),
            (
                TAP,
                current,
                WearableContext {
                    current_pairing_and_reader: false,
                    ..LIVE
                },
            ),
        ] {
            assert_eq!(
                check_wearable_tap_on_phone(tap, pin, context, |_| {
                    panic!("ineligible taps must not reach the reader check")
                }),
                None,
            );
        }
        assert_eq!(
            check_wearable_tap_on_phone(TAP, current, LIVE, |_| false),
            None
        );
        assert_eq!(
            check_wearable_tap_on_phone(TAP, current, LIVE, |target| {
                target == "synthetic checklist target"
            }),
            Some("synthetic checklist target"),
        );
    }

    #[test]
    fn only_current_unlocked_pin_can_start_a_fresh_check() {
        assert_eq!(
            wearable_checklist(Some(PIN), LIVE),
            (
                WearableFace::AvailableShortcut,
                WearableTap::CheckOnPhone([3; 16])
            ),
        );
        assert_eq!(
            wearable_checklist(None, LIVE),
            (WearableFace::Unavailable, WearableTap::None),
        );
        for context in [
            WearableContext {
                current_pairing_and_reader: false,
                ..LIVE
            },
            WearableContext {
                can_contact_phone: false,
                ..LIVE
            },
            WearableContext {
                now_unix_s: 60,
                ..LIVE
            },
        ] {
            assert_eq!(
                wearable_checklist(Some(PIN), context),
                (WearableFace::Unavailable, WearableTap::None),
            );
        }
    }

    #[test]
    fn test_phone_payload_rechecks_after_a_grant_changes() {
        let bytes = encode_wearable_tap_v1(wearable_checklist(Some(PIN), LIVE).1).unwrap();
        let current = Some((PIN, "synthetic checklist target"));

        for malformed in [&bytes[..bytes.len() - 1], &[2; WEARABLE_TAP_V1_BYTES][..]] {
            assert_eq!(
                check_wearable_payload_on_phone(malformed, current, LIVE, |_| {
                    panic!("malformed messages must not reach the reader check")
                }),
                None,
            );
        }
        let grant = std::cell::Cell::new(true);
        let checks = std::cell::Cell::new(0);
        let authorize = |_: &str| {
            checks.set(checks.get() + 1);
            grant.get()
        };
        assert_eq!(
            check_wearable_payload_on_phone(&bytes, current, LIVE, authorize),
            Some("synthetic checklist target"),
        );
        grant.set(false);
        assert_eq!(
            check_wearable_payload_on_phone(&bytes, current, LIVE, authorize),
            None,
        );
        assert_eq!(checks.get(), 2);
        let replacement = Some((
            WearablePin {
                lookup_key: [4; 16],
                ..PIN
            },
            "different pin",
        ));
        assert_eq!(
            check_wearable_payload_on_phone(&bytes, replacement, LIVE, authorize),
            None,
        );
        assert_eq!(checks.get(), 2);
    }

    #[test]
    fn test_watch_request_checks_fresh_authority_after_reconnect() {
        let payload = encode_wearable_tap_v1(wearable_checklist(Some(PIN), LIVE).1).unwrap();
        let target = "synthetic checklist entry";
        let current = Some((PIN, target));
        let held_contexts = [
            WearableContext {
                can_contact_phone: false,
                ..LIVE
            },
            WearableContext {
                ambient_or_locked: true,
                ..LIVE
            },
            WearableContext {
                current_pairing_and_reader: false,
                ..LIVE
            },
        ];
        for context in held_contexts {
            assert_eq!(
                check_wearable_payload_on_phone(&payload, current, context, |_| {
                    panic!("an unavailable or expired request must not reach the reader")
                }),
                None
            );
        }

        let mut checks = 0;
        assert_eq!(
            check_wearable_payload_on_phone(&payload, current, LIVE, |selected| {
                checks += 1;
                assert_eq!(selected, target);
                false
            }),
            None
        );
        assert_eq!(
            check_wearable_payload_on_phone(&payload, current, LIVE, |selected| {
                checks += 1;
                selected == target
            }),
            Some(target)
        );
        assert_eq!(checks, 2);
        let expired = WearableContext {
            now_unix_s: PIN.expires_at_unix_s,
            ..LIVE
        };
        assert_eq!(
            check_wearable_payload_on_phone(&payload, current, expired, |_| {
                panic!("the request expires even after a successful check")
            }),
            None
        );
    }

    #[test]
    fn companion_payload_is_fixed_size_and_never_authorizes_a_tap() {
        let tap = wearable_checklist(Some(PIN), LIVE).1;
        let bytes = encode_wearable_tap_v1(tap).unwrap();
        assert_eq!(WEARABLE_TAP_V1_BYTES, 17);
        assert_eq!(bytes[0], 1);
        assert_eq!(bytes[1..], PIN.lookup_key);
        assert_eq!(encode_wearable_tap_v1(WearableTap::None), None);
        for shorter in 0..bytes.len() {
            assert_eq!(decode_wearable_tap_v1(&bytes[..shorter]), None);
        }
        let mut bad = bytes.to_vec();
        bad.push(0);
        assert_eq!(decode_wearable_tap_v1(&bad), None);
        bad.pop();
        bad[0] = 2;
        assert_eq!(decode_wearable_tap_v1(&bad), None);

        let received = decode_wearable_tap_v1(&bytes).unwrap();
        assert_eq!(received, tap);
        let current = Some((PIN, "synthetic private checklist target"));
        assert_eq!(
            check_wearable_tap_on_phone(received, current, LIVE, |_| false),
            None
        );
        assert_eq!(
            check_wearable_tap_on_phone(received, current, LIVE, |_| true),
            Some("synthetic private checklist target"),
        );
    }
}
