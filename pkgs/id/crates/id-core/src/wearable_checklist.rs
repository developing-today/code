//! Conservative first-slice display policy for a wearable checklist shortcut.
//! The adapter owns per-seat pin storage, lock/pairing signals, and invoking the
//! phone's real reader authorization check. Nothing here resolves an ID URI.

/// A device-local lookup key plus a hard expiry, not a grant or an object ID.
/// The pin store must discard the mapping on removal, re-pairing or sign-out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WearablePin {
    pub lookup_key: [u8; 16],
    pub expires_at_unix_s: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WearableContext {
    pub ambient_or_locked: bool,
    pub current_pairing_and_reader: bool,
    pub can_contact_phone: bool,
    pub now_unix_s: u64,
}

/// Rendered faces never contain checklist text, status, or target identifiers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WearableFace {
    Generic,
    AvailableShortcut,
    Unavailable,
}

/// The only interactive action. This key starts a fresh phone-side check and
/// must not be accepted in place of the phone's current session and authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WearableTap {
    None,
    CheckOnPhone([u8; 16]),
}

#[must_use]
pub fn wearable_checklist(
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

#[cfg(test)]
mod tests {
    use super::{WearableContext, WearableFace, WearablePin, WearableTap, wearable_checklist};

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
}
