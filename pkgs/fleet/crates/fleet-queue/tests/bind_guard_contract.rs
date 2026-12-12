#![cfg(any(feature = "queue-broker", feature = "secrets-broker"))]

use std::cell::Cell;
use std::io::{Error, ErrorKind};
use std::time::Duration;

use fleet_queue::bind_guard::{
    BASE_DELAY, BUDGET, CAP_DELAY, delay_for_attempt, is_retryable_bind, retry_with_budget,
};

#[test]
fn bind_guard_constants_and_backoff_cap() {
    assert_eq!(BUDGET, Duration::from_secs(600));
    assert_eq!(BASE_DELAY, Duration::from_secs(1));
    assert_eq!(CAP_DELAY, Duration::from_secs(15));
    assert_eq!(delay_for_attempt(0), BASE_DELAY);
    assert!(delay_for_attempt(1) >= delay_for_attempt(0));
    assert_eq!(delay_for_attempt(20), CAP_DELAY);
}

/// Oracle: the retryable class is ONLY the Tailscale-not-ready
/// signature (EADDRNOTAVAIL). AddrInUse, permission, and refused
/// fail fast — the #15570 policy recorded in `bind_guard`'s module
/// doc and in the in-module `retryable_class_is_only_eaddrnotavail`
/// oracle. The earlier form of this test (9add659d1a) asserted
/// AddrInUse retryable, contradicting both; that assertion failed
/// the fleet-static build (run 48903522229) and was the defect.
#[test]
fn retryable_bind_classifies_addr_in_use_vs_permission_denied() {
    // Policy (#15533/#15570): ONLY the Tailscale-not-ready signature
    // (EADDRNOTAVAIL / AddrNotAvailable) is retryable; every other bind
    // error (EADDRINUSE, permission, bad address) fails fast, so a real
    // misconfiguration never spins. Mirrors the in-module oracle
    // `retryable_class_is_only_eaddrnotavail` in src/bind_guard.rs.
    assert!(is_retryable_bind(&Error::from(
        ErrorKind::AddrNotAvailable
    )));
    // EADDRNOTAVAIL as a raw OS error (errno 99), however it surfaces.
    assert!(is_retryable_bind(&Error::from_raw_os_error(99)));
    assert!(!is_retryable_bind(&Error::from(ErrorKind::AddrInUse)));
    // EADDRINUSE as a raw OS error (errno 98) is likewise fatal.
    assert!(!is_retryable_bind(&Error::from_raw_os_error(98)));
    assert!(!is_retryable_bind(&Error::from(
        ErrorKind::PermissionDenied
    )));
}

#[test]
fn retry_with_budget_succeeds_after_transient_failures_and_stops_on_fatal() {
    let clock = Cell::new(Duration::ZERO);
    let mut attempts = 0;
    let res = retry_with_budget(
        Duration::from_secs(30),
        || {
            attempts += 1;
            if attempts < 3 {
                Err("transient")
            } else {
                Ok(42)
            }
        },
        |e| *e == "transient",
        |d| clock.set(clock.get() + d),
        || clock.get(),
    );
    assert_eq!(res, Ok(42));
    assert_eq!(attempts, 3);

    let mut fatal_attempts = 0;
    let fatal: Result<(), &str> = retry_with_budget(
        Duration::from_secs(30),
        || {
            fatal_attempts += 1;
            Err("fatal")
        },
        |_| false,
        |_| {},
        || Duration::ZERO,
    );
    assert_eq!(fatal, Err("fatal"));
    assert_eq!(fatal_attempts, 1);
}
