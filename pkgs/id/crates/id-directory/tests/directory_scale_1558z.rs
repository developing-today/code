//! High-volume session lifecycle, active-count accounting, and signed-request
//! replay-guard boot/window hardening tests for `id-directory`
//! (Refs #4409, Refs #3447).

use std::error::Error;
use std::time::Duration;

use id_directory::directory_auth::{
    DirectoryAuth, Principal, ReplayGuard, SESSION_TTL_MS, SIGNED_WINDOW_MS, Signed, verify_signed,
};

#[test]
fn session_counts_track_bulk_open_expiry_and_close_accurately() -> Result<(), Box<dyn Error>> {
    let mut auth = DirectoryAuth::default();
    let t0 = 10_000_000_u64;

    let mut tokens = Vec::new();
    for idx in 0..24_u32 {
        let principal = Principal::Account(format!("acct-{idx}"));
        let tok = auth.open_session(principal, t0 + u64::from(idx) * 1_000)?;
        tokens.push(tok);
    }

    assert_eq!(auth.session_count(), 24);
    assert_eq!(auth.active_session_count(t0 + 24_000), 24);

    // Close half the sessions explicitly and verify active count drops immediately.
    for tok in tokens.iter().take(12) {
        auth.close_session(tok);
    }
    assert_eq!(auth.active_session_count(t0 + 24_000), 12);

    // Advance past the TTL of all remaining sessions; lookups must return None.
    let expired_at = t0 + 24_000 + SESSION_TTL_MS;
    assert_eq!(auth.active_session_count(expired_at), 0);
    for tok in tokens.iter().skip(12) {
        assert_eq!(auth.principal(tok, expired_at), None);
    }
    Ok(())
}

#[test]
fn replay_guard_blocks_duplicate_nonces_and_enforces_boot_and_skew_windows()
-> Result<(), Box<dyn Error>> {
    let boot = 5_000_000_u64;
    let mut guard = ReplayGuard::after_boot(boot, Duration::from_millis(SIGNED_WINDOW_MS));

    assert!(guard.in_boot_window(boot));
    assert!(guard.in_boot_window(boot + SIGNED_WINDOW_MS - 1));
    assert!(!guard.in_boot_window(boot + SIGNED_WINDOW_MS));

    let now = boot + SIGNED_WINDOW_MS + 10_000;
    guard.accept("key-a", "nonce-1", now, now)?;
    assert_eq!(guard.tracked_key_count(), 1);
    assert_eq!(guard.key_nonce_count("key-a"), 1);
    assert_eq!(guard.tracked_nonce_count(), 1);

    // Replaying the same (key, nonce) inside the window must fail.
    assert!(guard.accept("key-a", "nonce-1", now, now + 500).is_err());

    // Distinct keys may use the same nonce string independently.
    guard.accept("key-b", "nonce-1", now, now + 500)?;
    assert_eq!(guard.tracked_key_count(), 2);
    assert_eq!(guard.tracked_nonce_count(), 2);

    // Stale timestamp outside SIGNED_WINDOW_MS must be rejected. On current
    // main the skew window is enforced by verify_signed (its window_ok check
    // runs before the guard or the signature are touched); accept() itself
    // covers the boot window, duplicates and limits.
    let stale_at = now.saturating_sub(SIGNED_WINDOW_MS + 1);
    let stale = Signed {
        key: "00".repeat(32),
        at: stale_at,
        nonce: "nonce-stale".to_owned(),
        signature: "00".repeat(64),
    };
    let err = match verify_signed(&mut guard, &stale, "GET", "/directory", b"", now) {
        Err(err) => err,
        Ok(_) => {
            return Err(
                std::io::Error::other("stale signed request must be refused").into(),
            );
        }
    };
    assert!(
        err.to_string().contains("outside its time window"),
        "unexpected refusal: {err}"
    );
    Ok(())
}
