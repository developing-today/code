//! Issue #25176 — TOTP/HOTP dynamic truncation, replay
//! monotonicity, and per-account rate-limit tests.
//!
//! Oracles, named per test:
//! - RFC 4226 Appendix D — the ten HOTP values for counters 0–9.
//! - RFC 6238 Appendix B — the TOTP values for the six reference
//!   times under SHA-1 / SHA-256 / SHA-512.
//! - RFC 4226 §5.3 — the dynamic-truncation definition itself
//!   (offset = low nibble of the last byte; mask `0x7fff_ffff`).
//! - RFC 6238 §5.2 / RFC 4226 §7.2 — the verifier rules under
//!   test: a code is single-use (acceptance requires a step
//!   strictly greater than the last accepted step) and attempts
//!   are throttled per account.

use idp_provider::totp::{
    AccountOtpState, HotpPolicy, OtpAlgorithm, TotpPolicy, VerifyRejection, dynamic_truncate, hotp,
    totp, verify_hotp, verify_totp,
};

/// RFC 4226 Appendix D secret (ASCII seed for SHA-1).
const SEED_SHA1: &[u8] = b"12345678901234567890";
/// RFC 6238 Appendix B seed for SHA-256 (32 bytes).
const SEED_SHA256: &[u8] = b"12345678901234567890123456789012";
/// RFC 6238 Appendix B seed for SHA-512 (64 bytes).
const SEED_SHA512: &[u8] = b"1234567890123456789012345678901234567890123456789012345678901234";

#[test]
fn rfc4226_appendix_d_hotp_values() {
    // Oracle: RFC 4226 Appendix D table (HOTP, 6 digits, SHA-1).
    let expected = [
        "755224", "287082", "359152", "969429", "338314", "254676", "287922", "162583", "399871",
        "520489",
    ];
    for (counter, want) in expected.iter().enumerate() {
        let got = hotp(SEED_SHA1, counter as u64, 6, OtpAlgorithm::Sha1).unwrap();
        assert_eq!(&got, want, "counter {counter}");
    }
}

#[test]
fn rfc6238_appendix_b_totp_values() {
    // Oracle: RFC 6238 Appendix B table (T = time / 30, 8 digits).
    let cases: [(u64, &str, &str, &str); 6] = [
        (59, "94287082", "46119246", "90693936"),
        (1111111109, "07081804", "68084774", "25091201"),
        (1111111111, "14050471", "67062674", "99943326"),
        (1234567890, "89005924", "91819424", "93441116"),
        (2000000000, "69279037", "90698825", "38618901"),
        (20000000000, "65353130", "77737706", "47863826"),
    ];
    for (time, sha1, sha256, sha512) in cases {
        assert_eq!(
            totp(SEED_SHA1, time, 30, 0, 8, OtpAlgorithm::Sha1).unwrap(),
            sha1,
            "SHA-1 at {time}"
        );
        assert_eq!(
            totp(SEED_SHA256, time, 30, 0, 8, OtpAlgorithm::Sha256).unwrap(),
            sha256,
            "SHA-256 at {time}"
        );
        assert_eq!(
            totp(SEED_SHA512, time, 30, 0, 8, OtpAlgorithm::Sha512).unwrap(),
            sha512,
            "SHA-512 at {time}"
        );
    }
}

#[test]
fn dynamic_truncation_masks_the_sign_bit() {
    // Oracle: RFC 4226 §5.3. Craft a digest whose byte at the
    // truncation offset has the top bit set: offset = low nibble
    // of the last byte. With last byte 0x03, offset = 3 and the
    // four bytes are DE AD BE EF -> masked to 0x5EADBEEF.
    let mut digest = [0u8; 20];
    digest[3] = 0xDE;
    digest[4] = 0xAD;
    digest[5] = 0xBE;
    digest[6] = 0xEF;
    digest[19] = 0x03;
    assert_eq!(dynamic_truncate(&digest), 0x5EAD_BEEF);
    // The mask holds for every offset: the result is always a
    // 31-bit value.
    for last in 0..=0x0fu8 {
        let mut d = [0xFFu8; 32];
        d[31] = last;
        assert!(dynamic_truncate(&d) <= 0x7FFF_FFFF);
    }
}

#[test]
fn totp_replay_same_window_is_rejected() {
    // Oracle: RFC 6238 §5.2 — the verifier must not accept the
    // same code twice. The correct code for step T is accepted
    // once; the identical submission seconds later (same window)
    // is a replay, and so is the code for step T-1 afterwards.
    let policy = TotpPolicy {
        digits: 8,
        max_attempts: 100,
        ..TotpPolicy::default()
    };
    let mut state = AccountOtpState::default();
    let now = 59; // step 1
    let code = totp(SEED_SHA1, now, 30, 0, 8, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_totp(&policy, &mut state, SEED_SHA1, &code, now),
        Ok(1)
    );
    assert_eq!(
        verify_totp(&policy, &mut state, SEED_SHA1, &code, now + 5),
        Err(VerifyRejection::Replay)
    );
    let older = totp(SEED_SHA1, 29, 30, 0, 8, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_totp(&policy, &mut state, SEED_SHA1, &older, now),
        Err(VerifyRejection::Replay)
    );
    // The next step's code still works: monotonicity is a
    // watermark, not a lockout.
    let next = totp(SEED_SHA1, 60, 30, 0, 8, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_totp(&policy, &mut state, SEED_SHA1, &next, 60),
        Ok(2)
    );
}

#[test]
fn totp_wrong_code_is_invalid_not_replay() {
    let policy = TotpPolicy {
        digits: 8,
        max_attempts: 100,
        ..TotpPolicy::default()
    };
    let mut state = AccountOtpState::default();
    assert_eq!(
        verify_totp(&policy, &mut state, SEED_SHA1, "00000000", 59),
        Err(VerifyRejection::InvalidCode)
    );
    assert_eq!(state.last_accepted_step, None);
}

#[test]
fn per_account_rate_limit_refuses_before_checking() {
    // Oracle: issue #25176's rate-limiting ask, on the RFC 4226
    // §7.3 throttling pattern. Budget: 3 attempts per 300 s.
    // After three failed attempts the *correct* code is refused
    // as RateLimited — unchecked and unconsumed: once the window
    // slides past, the same code's step still verifies if it is
    // still current, and the watermark never moved meanwhile.
    let policy = TotpPolicy {
        digits: 8,
        max_attempts: 3,
        attempt_window_secs: 300,
        ..TotpPolicy::default()
    };
    let mut state = AccountOtpState::default();
    for _ in 0..3 {
        assert_eq!(
            verify_totp(&policy, &mut state, SEED_SHA1, "00000000", 59),
            Err(VerifyRejection::InvalidCode)
        );
    }
    let correct = totp(SEED_SHA1, 59, 30, 0, 8, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_totp(&policy, &mut state, SEED_SHA1, &correct, 59),
        Err(VerifyRejection::RateLimited)
    );
    assert_eq!(state.last_accepted_step, None);
    // Rate limiting is per account: a different account state is
    // unaffected by this account's exhaustion.
    let mut other = AccountOtpState::default();
    assert_eq!(
        verify_totp(&policy, &mut other, SEED_SHA1, &correct, 59),
        Ok(1)
    );
}

#[test]
fn hotp_counter_monotonicity_and_resync_window() {
    // Oracle: RFC 4226 §7.2 — the verifier scans ahead a bounded
    // window for resynchronisation; acceptance advances the
    // watermark past every skipped counter, and no counter at or
    // below the watermark can ever be accepted again.
    let policy = HotpPolicy {
        look_ahead: 10,
        max_attempts: 100,
        ..HotpPolicy::default()
    };
    let mut state = AccountOtpState::default();
    // Counter 3 submitted first (0–2 generated but never used):
    // inside the look-ahead window, accepted, watermark = 3.
    let code3 = hotp(SEED_SHA1, 3, 6, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, &code3, 1000),
        Ok(3)
    );
    // Replay of counter 3, and the skipped counter 2: both dead.
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, &code3, 1001),
        Err(VerifyRejection::InvalidCode)
    );
    let code2 = hotp(SEED_SHA1, 2, 6, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, &code2, 1002),
        Err(VerifyRejection::InvalidCode)
    );
    // Counter 20 is beyond watermark + look-ahead (3 + 10): not
    // reachable, while counter 4 (the next expected) verifies.
    let code20 = hotp(SEED_SHA1, 20, 6, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, &code20, 1003),
        Err(VerifyRejection::InvalidCode)
    );
    let code4 = hotp(SEED_SHA1, 4, 6, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, &code4, 1004),
        Ok(4)
    );
}

#[test]
fn hotp_rate_limit_applies_too() {
    let policy = HotpPolicy {
        max_attempts: 2,
        attempt_window_secs: 60,
        ..HotpPolicy::default()
    };
    let mut state = AccountOtpState::default();
    let correct = hotp(SEED_SHA1, 0, 6, OtpAlgorithm::Sha1).unwrap();
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, "000000", 500),
        Err(VerifyRejection::InvalidCode)
    );
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, "000000", 501),
        Err(VerifyRejection::InvalidCode)
    );
    assert_eq!(
        verify_hotp(&policy, &mut state, SEED_SHA1, &correct, 502),
        Err(VerifyRejection::RateLimited)
    );
    assert_eq!(state.last_accepted_step, None);
}
