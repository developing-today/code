#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_core::rejection::Reason;
use id_groups::encryption::SchemeError;
use id_groups::encryption::history::HistoryError;

#[test]
fn scheme_error_reason_maps_every_variant_accurately() {
    assert_eq!(SchemeError::Poisoned.reason(), Some(Reason::Frozen));
    assert_eq!(
        SchemeError::RosterMismatch("drift".to_owned()).reason(),
        Some(Reason::Frozen)
    );

    assert_eq!(SchemeError::NotWelcomed.reason(), Some(Reason::Waiting));
    assert_eq!(
        SchemeError::History(HistoryError::Refused).reason(),
        Some(Reason::Waiting)
    );
    assert_eq!(
        SchemeError::History(HistoryError::Timeout(Duration::from_secs(1))).reason(),
        Some(Reason::Waiting)
    );

    assert_eq!(
        SchemeError::NotInModel("abcd".to_owned()).reason(),
        Some(Reason::Voided)
    );
    assert_eq!(
        SchemeError::StillInModel("abcd".to_owned()).reason(),
        Some(Reason::Voided)
    );
    assert_eq!(SchemeError::UnaskedSecret.reason(), Some(Reason::Voided));
    assert_eq!(
        SchemeError::SchemeMismatch {
            expected: 1,
            found: 0,
        }
        .reason(),
        Some(Reason::Voided)
    );

    assert_eq!(SchemeError::NoScheme.reason(), None);
    assert_eq!(
        SchemeError::UnsupportedScheme {
            name: "other".to_owned(),
            version: 2,
        }
        .reason(),
        None
    );
    assert_eq!(SchemeError::Crate("err".to_owned()).reason(), None);
    assert_eq!(SchemeError::InvalidKey("bad".to_owned()).reason(), None);
    assert_eq!(
        SchemeError::TooManyParents { count: 33, cap: 32 }.reason(),
        None
    );
    assert_eq!(
        SchemeError::HeldFull {
            count: 1024,
            bytes: 1000,
            cap_count: 1024,
            cap_bytes: 16 * 1024 * 1024,
        }
        .reason(),
        None
    );
}
