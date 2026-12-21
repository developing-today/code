//! RFC 4226 HOTP / RFC 6238 TOTP verification guardrails
//! (issue #25176).
//!
//! The three properties this module exists to pin down, each with
//! its oracle named in the tests (`tests/totp_rfc6238_rfc4226.rs`):
//!
//! - **Dynamic truncation (RFC 4226 §5.3).** The HMAC result is
//!   truncated through the low nibble of its last byte, and the
//!   extracted 31-bit value is masked with `0x7fff_ffff` so the
//!   sign bit never leaks into the code arithmetic.
//! - **Single-use time-step monotonicity (RFC 6238 §5.2, RFC 4226
//!   §7.2).** A verifier accepts a code only for a time step
//!   strictly greater than the last accepted step for that
//!   account (`T > last_accepted_T`): a code replayed inside its
//!   own window — or in any earlier window — is rejected even
//!   though it is cryptographically correct. HOTP carries the
//!   same rule on its counter, with a bounded look-ahead window
//!   for resynchronisation.
//! - **Per-account rate limiting.** Verification attempts are
//!   counted per account over a trailing window; once the bound
//!   is hit, further attempts are refused *before* the code is
//!   checked, so a locked-out attempt can neither succeed nor
//!   consume a time step.
//!
//! SHA-256 / SHA-512 come from the crate's existing `sha2`
//! dependency. SHA-1 (required by the RFC 4226 / RFC 6238 test
//! vectors and by deployed authenticators) is implemented here
//! in the small: it is used only as an HMAC hash, never for
//! signatures or new designs.

use sha2::{Digest, Sha256, Sha512};

/// HMAC hash choice (RFC 4226 §5 / RFC 6238 §1.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtpAlgorithm {
    Sha1,
    Sha256,
    Sha512,
}

impl OtpAlgorithm {
    fn block_size(self) -> usize {
        match self {
            OtpAlgorithm::Sha1 | OtpAlgorithm::Sha256 => 64,
            OtpAlgorithm::Sha512 => 128,
        }
    }

    fn hash(self, data: &[u8]) -> Vec<u8> {
        match self {
            OtpAlgorithm::Sha1 => sha1(data).to_vec(),
            OtpAlgorithm::Sha256 => Sha256::digest(data).to_vec(),
            OtpAlgorithm::Sha512 => Sha512::digest(data).to_vec(),
        }
    }
}

/// HMAC (RFC 2104) over the selected hash.
fn hmac(alg: OtpAlgorithm, key: &[u8], message: &[u8]) -> Vec<u8> {
    let block = alg.block_size();
    let mut key_block = vec![0u8; block];
    if key.len() > block {
        let hashed = alg.hash(key);
        key_block[..hashed.len()].copy_from_slice(&hashed);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Vec::with_capacity(block + message.len());
    inner.extend(key_block.iter().map(|b| b ^ 0x36));
    inner.extend_from_slice(message);
    let inner_hash = alg.hash(&inner);
    let mut outer = Vec::with_capacity(block + inner_hash.len());
    outer.extend(key_block.iter().map(|b| b ^ 0x5c));
    outer.extend_from_slice(&inner_hash);
    alg.hash(&outer)
}

/// RFC 4226 §5.3 dynamic truncation: the offset is the low nibble
/// of the last byte; the four bytes at that offset are taken with
/// the top bit masked off (`0x7fff_ffff`) — a 31-bit unsigned
/// value, independent of platform signedness.
pub fn dynamic_truncate(hmac_result: &[u8]) -> u32 {
    let offset = (hmac_result[hmac_result.len() - 1] & 0x0f) as usize;
    let bytes = &hmac_result[offset..offset + 4];
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) & 0x7fff_ffff
}

/// Why a code cannot be generated or checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OtpError {
    /// Digit counts outside 6..=8 are outside the RFC 4226 §5.3
    /// deployment contract this provider issues.
    InvalidDigits(u32),
    /// The TOTP period must be non-zero.
    InvalidPeriod(u64),
}

fn check_digits(digits: u32) -> Result<u32, OtpError> {
    if (6..=8).contains(&digits) {
        Ok(10u32.pow(digits))
    } else {
        Err(OtpError::InvalidDigits(digits))
    }
}

/// The truncated numeric code for one counter (RFC 4226 §5.3,
/// before the decimal reduction) — exposed so tests can pin the
/// truncation and mask directly.
pub fn hotp_value(
    secret: &[u8],
    counter: u64,
    alg: OtpAlgorithm,
) -> u32 {
    let digest = hmac(alg, secret, &counter.to_be_bytes());
    dynamic_truncate(&digest)
}

/// HOTP (RFC 4226 §5.3): the zero-padded decimal code for
/// `counter`.
pub fn hotp(
    secret: &[u8],
    counter: u64,
    digits: u32,
    alg: OtpAlgorithm,
) -> Result<String, OtpError> {
    let modulus = check_digits(digits)?;
    Ok(format!(
        "{:0width$}",
        hotp_value(secret, counter, alg) % modulus,
        width = digits as usize
    ))
}

/// The time-step counter for a Unix time (RFC 6238 §4.2):
/// `T = (current Unix time - T0) / X`.
pub fn time_step(unix_time_secs: u64, t0: u64, period: u64) -> Result<u64, OtpError> {
    if period == 0 {
        return Err(OtpError::InvalidPeriod(period));
    }
    Ok(unix_time_secs.saturating_sub(t0) / period)
}

/// TOTP (RFC 6238 §4.2) for a Unix time.
pub fn totp(
    secret: &[u8],
    unix_time_secs: u64,
    period: u64,
    t0: u64,
    digits: u32,
    alg: OtpAlgorithm,
) -> Result<String, OtpError> {
    hotp(secret, time_step(unix_time_secs, t0, period)?, digits, alg)
}

/// Why a verification attempt was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VerifyRejection {
    /// The account exhausted its attempt budget for the trailing
    /// window; the code was not checked and no step was consumed.
    RateLimited,
    /// The code matches no step in the acceptance window.
    InvalidCode,
    /// The code is correct for a step at or below the last
    /// accepted step — a replay (RFC 6238 §5.2: a verifier must
    /// not accept the same code twice).
    Replay,
    /// The code could not even be generated under the policy
    /// (bad digit count / period).
    Policy(OtpError),
}

/// Per-account verifier state: the monotonicity watermark plus
/// the trailing attempt timestamps the rate limiter counts.
/// Held by the caller (one per account), never global.
#[derive(Clone, Debug, Default)]
pub struct AccountOtpState {
    /// Highest time step (TOTP) or counter (HOTP) ever accepted
    /// for this account. Acceptance requires strictly greater.
    pub last_accepted_step: Option<u64>,
    /// Unix-second timestamps of recent verification attempts,
    /// pruned to the rate-limit window on every call.
    pub attempt_times: Vec<u64>,
}

/// TOTP verifier policy (RFC 6238 §5.2 / §6): clock-skew window in
/// steps either side of the current step, and the per-account
/// attempt budget over its trailing window.
#[derive(Clone, Debug)]
pub struct TotpPolicy {
    pub period: u64,
    pub t0: u64,
    pub digits: u32,
    pub alg: OtpAlgorithm,
    /// Steps of clock skew tolerated either side of the current
    /// step. Monotonicity still applies inside the window: a
    /// skewed-but-old step never re-opens.
    pub skew_steps: u64,
    /// Maximum verification attempts per account inside
    /// `attempt_window_secs` before attempts are refused.
    pub max_attempts: usize,
    pub attempt_window_secs: u64,
}

impl Default for TotpPolicy {
    fn default() -> Self {
        TotpPolicy {
            period: 30,
            t0: 0,
            digits: 6,
            alg: OtpAlgorithm::Sha1,
            skew_steps: 1,
            max_attempts: 5,
            attempt_window_secs: 300,
        }
    }
}

/// Count this attempt against the account budget; `false` when
/// the budget is already exhausted for the trailing window.
fn record_attempt(state: &mut AccountOtpState, now: u64, policy: &TotpPolicy) -> bool {
    let floor = now.saturating_sub(policy.attempt_window_secs);
    state.attempt_times.retain(|&t| t > floor);
    if state.attempt_times.len() >= policy.max_attempts {
        return false;
    }
    state.attempt_times.push(now);
    true
}

/// Verify a TOTP code for one account at `now` (Unix seconds).
///
/// Order of checks is part of the contract: rate limit first
/// (a refused attempt checks nothing and consumes nothing),
/// then the code is matched against the skew window, then the
/// matched step must clear the monotonicity watermark.
pub fn verify_totp(
    policy: &TotpPolicy,
    state: &mut AccountOtpState,
    secret: &[u8],
    code: &str,
    now: u64,
) -> Result<u64, VerifyRejection> {
    if !record_attempt(state, now, policy) {
        return Err(VerifyRejection::RateLimited);
    }
    let current = time_step(now, policy.t0, policy.period).map_err(VerifyRejection::Policy)?;
    let first = current.saturating_sub(policy.skew_steps);
    let last = current.saturating_add(policy.skew_steps);
    let mut matched: Option<u64> = None;
    for step in first..=last {
        let candidate = hotp(secret, step, policy.digits, policy.alg)
            .map_err(VerifyRejection::Policy)?;
        if constant_time_eq(candidate.as_bytes(), code.as_bytes()) {
            matched = Some(step);
            break;
        }
    }
    let step = matched.ok_or(VerifyRejection::InvalidCode)?;
    if let Some(watermark) = state.last_accepted_step {
        if step <= watermark {
            return Err(VerifyRejection::Replay);
        }
    }
    state.last_accepted_step = Some(step);
    Ok(step)
}

/// HOTP verifier policy: the look-ahead resynchronisation window
/// of RFC 4226 §7.2 plus the same per-account attempt budget.
#[derive(Clone, Debug)]
pub struct HotpPolicy {
    pub digits: u32,
    pub alg: OtpAlgorithm,
    /// How far ahead of the watermark the verifier will scan for
    /// a match (the client may have generated codes it never
    /// submitted). The matched counter still must exceed the
    /// watermark.
    pub look_ahead: u64,
    pub max_attempts: usize,
    pub attempt_window_secs: u64,
}

impl Default for HotpPolicy {
    fn default() -> Self {
        HotpPolicy {
            digits: 6,
            alg: OtpAlgorithm::Sha1,
            look_ahead: 10,
            max_attempts: 5,
            attempt_window_secs: 300,
        }
    }
}

/// Verify an HOTP code for one account. On acceptance the
/// watermark advances to the matched counter, so every counter
/// at or below it — submitted or skipped — is dead (RFC 4226
/// §7.2 / §7.3 throttling + resynchronisation contract).
pub fn verify_hotp(
    policy: &HotpPolicy,
    state: &mut AccountOtpState,
    secret: &[u8],
    code: &str,
    now: u64,
) -> Result<u64, VerifyRejection> {
    let as_totp_policy = TotpPolicy {
        period: 30,
        t0: 0,
        digits: policy.digits,
        alg: policy.alg,
        skew_steps: 0,
        max_attempts: policy.max_attempts,
        attempt_window_secs: policy.attempt_window_secs,
    };
    if !record_attempt(state, now, &as_totp_policy) {
        return Err(VerifyRejection::RateLimited);
    }
    let start = state.last_accepted_step.map(|w| w + 1).unwrap_or(0);
    let end = start.saturating_add(policy.look_ahead);
    for counter in start..=end {
        let candidate = hotp(secret, counter, policy.digits, policy.alg)
            .map_err(VerifyRejection::Policy)?;
        if constant_time_eq(candidate.as_bytes(), code.as_bytes()) {
            state.last_accepted_step = Some(counter);
            return Ok(counter);
        }
    }
    Err(VerifyRejection::InvalidCode)
}

/// Length-checked constant-time comparison for code strings.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// SHA-1 (FIPS 180-1) — the small in-module implementation used
/// only as the HMAC hash for OTP. Pinned by the RFC 4226 /
/// RFC 6238 vectors in the test suite.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}
