//! How a caller proves who it is: an account credential, a session, a public
//! key it signed with, or the admin token. Also the one-time codes that prove
//! an email address.
//!
//! Sessions, codes and replay records live in memory beside the world, so a
//! restart signs everyone out and forgets pending codes. None of it is
//! journaled, and no session token or code is kept in a form that can be used
//! after its time is up.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::time::Duration;

use anyhow::{Context as _, Result};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use rand::RngExt as _;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq as _;

use crate::directory::{Refusal, normalize_key};
use id_core::hex::hex_encode;

/// How long a session lasts after it is opened.
pub const SESSION_TTL_MS: u64 = 12 * 60 * 60 * 1000;
/// Hard cap on live sessions across every principal (#10643). Sessions are
/// minted for any resolved account or admin viewer and live for
/// [`SESSION_TTL_MS`], so without a bound one caller could grow the map
/// without limit (memory exhaustion, and a longer whole-map sweep on every
/// open). Keeping the map under this cap makes the expired-entry sweep cost
/// O(cap), a constant.
const SESSION_LIMIT: usize = 4096;
/// Hard cap on live sessions held by one principal (#10643): a sixteenth of
/// [`SESSION_LIMIT`], so a single account can never starve the others out of
/// the map — at least sixteen principals can hold their full allowance at
/// the same time. A principal's allowance refills as its sessions expire.
const SESSION_PER_PRINCIPAL: usize = SESSION_LIMIT / 16;
const CODE_TTL_MS: u64 = 15 * 60 * 1000;
const CODE_RESEND_MS: u64 = 60 * 1000;
const CODE_ATTEMPTS: u32 = 5;

/// Context carrying an accurate retry delay for a directory refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryAfterMs {
    /// The remaining cooldown, in milliseconds.
    pub remaining: u64,
}

impl std::fmt::Display for RetryAfterMs {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "retry after {} milliseconds", self.remaining)
    }
}

impl std::error::Error for RetryAfterMs {}
/// Hard cap on pending email codes across every address (#5749). The map
/// can never grow past this, so issuance cost — the expired-entry sweep
/// plus the per-account count below — stays bounded no matter how many
/// distinct addresses are asked about.
const CODE_PENDING_LIMIT: usize = 4096;
/// Hard cap on pending email codes held for one account (#5749), far
/// below the global cap, so one account cannot consume the whole
/// capacity and starve unrelated accounts of codes.
const CODE_PENDING_PER_ACCOUNT: usize = 16;
/// How far a signed request's timestamp may be from the server's clock.
pub const SIGNED_WINDOW_MS: u64 = 5 * 60 * 1000;
const SIGNED_NONCE_LIMIT: usize = 4096;
/// How many of the shared replay budget's entries one key may hold at
/// once: a sixteenth of [`SIGNED_NONCE_LIMIT`], so a single key can
/// never starve the others out of the guard — at least sixteen keys can
/// always hold their full allowance at the same time. Entries expire
/// with the signed-request window, so the allowance refills as the
/// window slides.
const SIGNED_NONCE_PER_KEY_LIMIT: usize = SIGNED_NONCE_LIMIT / 16;
const SIGNED_DOMAIN: &str = "id-request-v1";
const CODE_DOMAIN: &str = "id-code-v1";

/// Who a session stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Principal {
    /// A signed-in account, by ID.
    Account(String),
    /// The admin token, opened as a session.
    Admin,
}

impl Principal {
    /// Returns `true` when this principal is the admin token session.
    #[must_use]
    pub const fn is_admin(&self) -> bool {
        matches!(self, Self::Admin)
    }

    /// Returns the signed-in account ID, or `None` for an admin session.
    #[must_use]
    pub fn account_id(&self) -> Option<&str> {
        match self {
            Self::Account(id) => Some(id.as_str()),
            Self::Admin => None,
        }
    }
}

/// What a confirmation code was sent for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Attach the address to the account that asked.
    Confirm {
        /// The account that asked.
        account: String,
    },
    /// Sign in as the account the address belongs to.
    SignIn {
        /// The account the address belongs to.
        account: String,
    },
}

/// Which flow a pending code was issued for.
///
/// A flow, rather than the account carried by [`Purpose`], selects the
/// independent pending-code slot for an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PurposeKind {
    /// Attach the address to an account.
    Confirm,
    /// Sign in to the account that owns the address.
    SignIn,
}

impl Purpose {
    /// The account a code was issued for, whichever purpose it serves.
    fn account(&self) -> &str {
        match self {
            Purpose::Confirm { account } | Purpose::SignIn { account } => account,
        }
    }

    fn kind(&self) -> PurposeKind {
        match self {
            Self::Confirm { .. } => PurposeKind::Confirm,
            Self::SignIn { .. } => PurposeKind::SignIn,
        }
    }
}

/// Everything a request presented to prove who it is. Each field is checked
/// by the transport or the directory before it counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Caller {
    /// The admin token was presented and checked.
    pub admin: bool,
    /// An account credential, `acct.<id>.<secret>`.
    pub credential: Option<String>,
    /// A session token, `sess.<hex>`.
    pub session: Option<String>,
    /// A public key the request was signed with, as lower-case hex.
    pub key: Option<String>,
}

impl Caller {
    /// A caller from one secret: a session token, an account credential, or
    /// nothing when empty. The admin token is checked by the transport.
    #[must_use]
    pub fn from_secret(secret: &str) -> Self {
        if secret.is_empty() {
            Self::default()
        } else if secret.starts_with("sess.") {
            Self {
                session: Some(secret.to_owned()),
                ..Self::default()
            }
        } else {
            Self {
                credential: Some(secret.to_owned()),
                ..Self::default()
            }
        }
    }

    /// Returns `true` when no admin flag, credential, session, or signing key was presented.
    #[must_use]
    pub const fn is_anonymous(&self) -> bool {
        !self.admin && self.credential.is_none() && self.session.is_none() && self.key.is_none()
    }
}

#[derive(Debug)]
struct PendingCode {
    purpose: Purpose,
    digest: [u8; 32],
    expires_at: u64,
    sent_at: u64,
    attempts: u32,
}

#[derive(Debug)]
struct SessionRecord {
    principal: Principal,
    expires_at: u64,
}

/// Sessions and pending email codes for one world.
#[derive(Debug, Default)]
pub struct DirectoryAuth {
    /// Keyed by the SHA-256 of the token, so memory never holds a usable token.
    sessions: HashMap<[u8; 32], SessionRecord>,
    codes: HashMap<(String, PurposeKind), PendingCode>,
}

impl DirectoryAuth {
    /// Open a session for a principal and return its token, shown once.
    ///
    /// Expired sessions are swept first, so expiry always frees capacity.
    /// The map is hard-bounded (#10643): at most [`SESSION_LIMIT`] live
    /// sessions in total and [`SESSION_PER_PRINCIPAL`] per principal, so
    /// the sweep's whole-map scan costs O(cap) however many sessions have
    /// been opened. A live session is never evicted to make room, so a
    /// refusal is deterministic: the caller waits for expiry or closes a
    /// session it no longer uses.
    ///
    /// # Errors
    ///
    /// Fails with [`Refusal::RateLimited`] if the requesting principal or
    /// the world as a whole is at its cap.
    pub fn open_session(&mut self, principal: Principal, now: u64) -> Result<String> {
        self.sessions.retain(|_, record| record.expires_at > now);
        let held = self
            .sessions
            .values()
            .filter(|record| record.principal == principal)
            .count();
        if held >= SESSION_PER_PRINCIPAL {
            return Err(Refusal::RateLimited(
                "too many sessions are open for this account; sign out or try again later"
                    .to_owned(),
            )
            .into());
        }
        if self.sessions.len() >= SESSION_LIMIT {
            return Err(Refusal::RateLimited(
                "too many sessions are open; try again shortly".to_owned(),
            )
            .into());
        }
        let mut secret = [0_u8; 32];
        rand::rng().fill(&mut secret);
        let token = format!("sess.{}", hex_encode(&secret));
        self.sessions.insert(
            Sha256::digest(token.as_bytes()).into(),
            SessionRecord {
                principal,
                expires_at: now + SESSION_TTL_MS,
            },
        );
        Ok(token)
    }

    /// Who a session token stands for, if it is current.
    pub fn principal(&mut self, token: &str, now: u64) -> Option<Principal> {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        let record = self.sessions.get(&digest)?;
        if record.expires_at <= now {
            self.sessions.remove(&digest);
            return None;
        }
        Some(record.principal.clone())
    }

    /// End a session. Unknown tokens are ignored.
    pub fn close_session(&mut self, token: &str) {
        let digest: [u8; 32] = Sha256::digest(token.as_bytes()).into();
        self.sessions.remove(&digest);
    }

    /// Total session entries currently retained in memory (including unexpired and not-yet-swept entries).
    #[must_use]
    pub fn session_count(&self) -> usize {
        self.sessions.len()
    }

    /// Number of sessions still valid at `now` (Unix milliseconds).
    #[must_use]
    pub fn active_session_count(&self, now: u64) -> usize {
        self.sessions
            .values()
            .filter(|record| record.expires_at > now)
            .count()
    }

    /// Total pending confirmation/sign-in code entries currently retained in memory.
    #[must_use]
    pub fn pending_code_count(&self) -> usize {
        self.codes.len()
    }

    /// Number of pending codes still unexpired at `now` (Unix milliseconds).
    #[must_use]
    pub fn active_pending_code_count(&self, now: u64) -> usize {
        self.codes
            .values()
            .filter(|code| code.expires_at > now)
            .count()
    }

    /// Make a six-digit code for an address and remember its digest. Returns
    /// the code, which is sent by mail and never stored.
    ///
    /// Issuing first sweeps every expired pending code, for any address, so
    /// a code whose address never comes back does not sit in the map forever
    /// (#1732). The sweep is opportunistic: it runs only when a code is
    /// issued, so nothing is reclaimed while the world is idle. The map
    /// itself is hard-bounded (#5749): at most CODE_PENDING_LIMIT
    /// pending codes in total and CODE_PENDING_PER_ACCOUNT per
    /// account, so `HashMap::retain`'s whole-map scan — and the
    /// per-account count taken beside it — costs O(cap), a constant,
    /// however many distinct addresses have been asked about. Expired
    /// entries are swept before the caps are checked, so expiry always
    /// frees capacity. A new address that would pass a cap is refused
    /// deterministically; no unrelated valid code is ever evicted to
    /// make room. Replacing the code for an address and flow already
    /// in the map (a resend past the cooldown) is not new state and is
    /// always allowed. Unexpired codes are all kept, including ones
    /// that have run out of attempts, so resend throttling and the
    /// attempt limit are unchanged. Callers decide how a refusal
    /// surfaces: `SignInEmail` ignores issuance failures, so its
    /// response stays uniform whether or not a code was sent, while
    /// `AddEmail` propagates the refusal to the signed-in caller on
    /// purpose.
    ///
    /// # Errors
    ///
    /// Fails with [`Refusal::RateLimited`] if a code for this address and flow
    /// was sent less than a minute ago, or if a cap would be exceeded.
    pub fn issue_code(&mut self, purpose: Purpose, address: &str, now: u64) -> Result<String> {
        self.codes.retain(|_, pending| pending.expires_at > now);
        let kind = purpose.kind();
        let key = (address.to_owned(), kind);
        if let Some(pending) = self.codes.get(&key)
            && pending.sent_at.saturating_add(CODE_RESEND_MS) > now
        {
            let retry_after_ms = pending
                .sent_at
                .saturating_add(CODE_RESEND_MS)
                .saturating_sub(now);
            return Err(anyhow::Error::new(Refusal::RateLimited(
                "a code was sent a moment ago; wait a minute before asking again".to_owned(),
            ))
            .context(RetryAfterMs {
                remaining: retry_after_ms,
            }));
        }
        if !self.codes.contains_key(&key) {
            if self.codes.len() >= CODE_PENDING_LIMIT {
                return Err(Refusal::RateLimited(
                    "too many codes are pending; try again shortly".to_owned(),
                )
                .into());
            }
            let held = self
                .codes
                .values()
                .filter(|pending| pending.purpose.account() == purpose.account())
                .count();
            if held >= CODE_PENDING_PER_ACCOUNT {
                return Err(Refusal::RateLimited(
                    "too many codes are pending for this account; try again shortly".to_owned(),
                )
                .into());
            }
        }
        let code = format!("{:06}", rand::rng().random_range(0..1_000_000_u32));
        self.codes.insert(
            key,
            PendingCode {
                purpose,
                digest: code_digest(address, kind, &code),
                expires_at: now + CODE_TTL_MS,
                sent_at: now,
                attempts: 0,
            },
        );
        Ok(code)
    }

    /// Check a code for an address and flow. A code is used up by a correct
    /// answer, by its expiry, or by too many wrong answers. Checking the other
    /// flow cannot consume or count an attempt against this flow's code.
    ///
    /// # Errors
    ///
    /// Fails if no code is pending, it has expired or run out of attempts, or
    /// the answer is wrong.
    pub fn check_code(
        &mut self,
        address: &str,
        kind: PurposeKind,
        code: &str,
        now: u64,
    ) -> Result<Purpose> {
        let refused =
            || anyhow::Error::from(Refusal::Unauthenticated("no matching code".to_owned()));
        let key = (address.to_owned(), kind);
        let pending = self.codes.get_mut(&key).ok_or_else(refused)?;
        if pending.expires_at <= now || pending.attempts >= CODE_ATTEMPTS {
            self.codes.remove(&key);
            return Err(refused());
        }
        let digest = code_digest(address, kind, code.trim());
        if !bool::from(digest.ct_eq(&pending.digest)) {
            pending.attempts += 1;
            return Err(refused());
        }
        let pending = self.codes.remove(&key).context("code vanished")?;
        Ok(pending.purpose)
    }
}

fn code_digest(address: &str, kind: PurposeKind, code: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(CODE_DOMAIN.as_bytes());
    hasher.update(b"\n");
    hasher.update(match kind {
        PurposeKind::Confirm => b"confirm".as_slice(),
        PurposeKind::SignIn => b"sign-in".as_slice(),
    });
    hasher.update(b"\n");
    hasher.update(address.as_bytes());
    hasher.update(b"\n");
    hasher.update(code.as_bytes());
    hasher.finalize().into()
}

/// Remembers signed requests for their window, so a captured one cannot be
/// replayed inside it. The memory is empty after a restart, so a boot window
/// refuses every signed request until it closes.
#[derive(Debug, Default)]
pub struct ReplayGuard {
    seen: HashMap<String, u64>,
    // Avoid scanning the full replay window on every request: expire entries
    // from the heap and use `seen_by_key` for constant-time key-limit checks.
    expirations: BinaryHeap<Reverse<(u64, String, String)>>,
    seen_by_key: HashMap<String, usize>,
    quiet_until: u64,
}

impl ReplayGuard {
    /// A guard that refuses signed requests until `window` has passed since
    /// `boot` (Unix milliseconds). A zero window refuses nothing.
    #[must_use]
    pub fn after_boot(boot: u64, window: Duration) -> Self {
        let window_ms = u64::try_from(window.as_millis()).unwrap_or(u64::MAX);
        Self {
            seen: HashMap::new(),
            expirations: BinaryHeap::new(),
            seen_by_key: HashMap::new(),
            quiet_until: boot.saturating_add(window_ms),
        }
    }

    /// Returns `true` when `now` (Unix milliseconds) is still inside the post-boot refusal window.
    #[must_use]
    pub const fn in_boot_window(&self, now: u64) -> bool {
        now < self.quiet_until
    }

    /// Total nonce entries currently retained in the replay map.
    #[must_use]
    pub fn tracked_nonce_count(&self) -> usize {
        self.seen.len()
    }

    /// Number of distinct signing keys currently holding at least one retained nonce.
    #[must_use]
    pub fn tracked_key_count(&self) -> usize {
        self.seen_by_key.len()
    }

    /// Number of retained nonces currently attributed to `key`.
    #[must_use]
    pub fn key_nonce_count(&self, key: &str) -> usize {
        self.seen_by_key.get(key).copied().unwrap_or(0)
    }

    /// Record a request's key and nonce.
    ///
    /// # Errors
    ///
    /// Fails during the boot window, if the same key and nonce were already
    /// used in the window, if this key already holds
    /// [`SIGNED_NONCE_PER_KEY_LIMIT`] remembered nonces, or if too many
    /// requests are being remembered in total. Retained state is hard
    /// bounded by [`SIGNED_NONCE_LIMIT`] entries; a live entry is never
    /// evicted to make room, so a replay can never be admitted merely
    /// because the guard is full.
    pub fn accept(&mut self, key: &str, nonce: &str, at: u64, now: u64) -> Result<()> {
        if now < self.quiet_until {
            let seconds = (self.quiet_until - now).div_ceil(1000);
            return Err(Refusal::RateLimited(format!(
                "the server started recently; signed requests are refused for {seconds} more seconds"
            ))
            .into());
        }
        // Keep nonces through the same inclusive boundary as `verify_signed`'s
        // `window_ok` below. The heap lets the common case avoid a full-map scan.
        while self
            .expirations
            .peek()
            .is_some_and(|Reverse((expires_at, _, _))| *expires_at < now)
        {
            if let Some(Reverse((_, expired_key, expired_id))) = self.expirations.pop() {
                self.seen.remove(&expired_id);
                if let Some(count) = self.seen_by_key.get_mut(&expired_key) {
                    *count -= 1;
                    if *count == 0 {
                        self.seen_by_key.remove(&expired_key);
                    }
                }
            }
        }
        let id = format!("{key}:{nonce}");
        if self.seen.contains_key(&id) {
            return Err(Refusal::Unauthenticated("request was already used".to_owned()).into());
        }
        let held_by_key = self.seen_by_key.get(key).copied().unwrap_or(0);
        if held_by_key >= SIGNED_NONCE_PER_KEY_LIMIT {
            return Err(Refusal::RateLimited(
                "too many signed requests from one key; try again shortly".to_owned(),
            )
            .into());
        }
        if self.seen.len() >= SIGNED_NONCE_LIMIT {
            return Err(Refusal::RateLimited(
                "too many signed requests; try again shortly".to_owned(),
            )
            .into());
        }
        self.seen.insert(id.clone(), at);
        self.expirations.push(Reverse((
            at.saturating_add(SIGNED_WINDOW_MS),
            key.to_owned(),
            id,
        )));
        *self.seen_by_key.entry(key.to_owned()).or_default() += 1;
        Ok(())
    }
}

/// The headers a signed request carries.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Signed {
    /// The public key, as lower-case hex.
    pub key: String,
    /// When the request was made, in Unix milliseconds.
    pub at: u64,
    /// A random value, unique per request.
    pub nonce: String,
    /// Hex Ed25519 signature over the canonical message.
    pub signature: String,
}

/// The bytes a request signs: its method, its path and query, its time, its
/// nonce, and the hash of its body.
#[must_use]
pub fn signed_message(method: &str, target: &str, at: u64, nonce: &str, body: &[u8]) -> String {
    format!(
        "{SIGNED_DOMAIN}\n{method}\n{target}\n{at}\n{nonce}\n{}",
        hex_encode(&Sha256::digest(body))
    )
}

/// Whether `nonce` is one `verify_signed` can accept: 1-64 ASCII
/// alphanumeric characters or '-'.
fn nonce_in_domain(nonce: &str) -> bool {
    !nonce.is_empty()
        && nonce.len() <= 64
        && nonce.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Sign a request as a client holding `key` would.
///
/// # Errors
///
/// Fails if `nonce` is empty, longer than 64 characters, or has a character
/// other than an ASCII letter, digit or '-': `verify_signed` refuses every
/// such nonce, so no signature is produced for one.
pub fn sign_request(
    key: &SigningKey,
    method: &str,
    target: &str,
    body: &[u8],
    at: u64,
    nonce: &str,
) -> Result<Signed> {
    anyhow::ensure!(
        nonce_in_domain(nonce),
        "nonce must be 1-64 ASCII letters, digits or '-'"
    );
    let message = signed_message(method, target, at, nonce, body);
    Ok(Signed {
        key: hex_encode(&key.verifying_key().to_bytes()),
        at,
        nonce: nonce.to_owned(),
        signature: hex_encode(&key.sign(message.as_bytes()).to_bytes()),
    })
}

/// Check a signed request and return the key that made it.
///
/// # Errors
///
/// Fails if the time is outside the window, the key or signature is malformed
/// or does not verify, or the request was already used.
pub fn verify_signed(
    replays: &mut ReplayGuard,
    signed: &Signed,
    method: &str,
    target: &str,
    body: &[u8],
    now: u64,
) -> Result<String> {
    let refused = || {
        anyhow::Error::from(Refusal::Unauthenticated(
            "signature does not verify".to_owned(),
        ))
    };
    // This inclusive window shares its boundary with `ReplayGuard::accept`'s retention above.
    let window_ok = signed.at.abs_diff(now) <= SIGNED_WINDOW_MS;
    if !window_ok {
        return Err(Refusal::Unauthenticated(
            "signed request is outside its time window".to_owned(),
        )
        .into());
    }
    if !nonce_in_domain(&signed.nonce) {
        return Err(refused());
    }
    let key = normalize_key(&signed.key).ok().ok_or_else(refused)?;
    let raw: [u8; 32] = hex_bytes(&key).ok_or_else(refused)?;
    let verifying = VerifyingKey::from_bytes(&raw).ok().ok_or_else(refused)?;
    let raw_signature: [u8; 64] = hex_bytes(&signed.signature).ok_or_else(refused)?;
    let message = signed_message(method, target, signed.at, &signed.nonce, body);
    verifying
        .verify_strict(message.as_bytes(), &Signature::from_bytes(&raw_signature))
        .ok()
        .ok_or_else(refused)?;
    replays.accept(&key, &signed.nonce, signed.at, now)?;
    Ok(key)
}

fn hex_bytes<const N: usize>(text: &str) -> Option<[u8; N]> {
    // Every byte must be an ASCII hex digit (#2517): u8::from_str_radix
    // also accepts a leading '+', so without this gate a byte 0x00-0x0f
    // has two accepted spellings ('0x' and '+x') — and the replay guard,
    // keyed on the key string, would treat the '+' spelling of a
    // captured request as a fresh id.
    if text.len() != N * 2 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0_u8; N];
    for (slot, pair) in out.iter_mut().zip(text.as_bytes().chunks(2)) {
        let digits = std::str::from_utf8(pair).ok()?;
        *slot = u8::from_str_radix(digits, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use id_core::test_forgeries::{IDENTITY_KEY, identity_forgery, with_non_canonical_s};

    fn now() -> u64 {
        1_000_000_000_000
    }

    #[test]
    fn a_session_lasts_its_ttl_and_closes_on_request() {
        let mut auth = DirectoryAuth::default();
        let token = auth.open_session(Principal::Admin, now()).unwrap();
        assert!(token.starts_with("sess."));
        assert_eq!(auth.principal(&token, now()), Some(Principal::Admin));
        assert_eq!(auth.principal(&token, now() + SESSION_TTL_MS), None);
        let again = auth
            .open_session(Principal::Account("ab".repeat(32)), now())
            .unwrap();
        auth.close_session(&again);
        assert_eq!(auth.principal(&again, now()), None);
    }

    #[test]
    fn sessions_are_capped_globally_and_refusal_is_deterministic() {
        let mut auth = DirectoryAuth::default();
        // Fill the global cap with distinct principals, so only the
        // global bound can bind.
        let first = auth
            .open_session(Principal::Account("acct-0".to_owned()), now())
            .unwrap();
        for i in 1..SESSION_LIMIT {
            auth.open_session(Principal::Account(format!("acct-{i}")), now())
                .unwrap();
        }
        assert_eq!(auth.sessions.len(), SESSION_LIMIT);
        // A new principal is refused, deterministically: the same
        // refusal on retry, and nothing is evicted to make room.
        for _ in 0..2 {
            let error = auth
                .open_session(Principal::Account("acct-new".to_owned()), now())
                .unwrap_err();
            assert!(matches!(
                error.downcast_ref::<Refusal>(),
                Some(Refusal::RateLimited(_))
            ));
        }
        assert_eq!(auth.sessions.len(), SESSION_LIMIT);
        // Expiry is what frees a bounded map: the next open sweeps the
        // dead entries first, so a new principal takes the freed space.
        auth.open_session(
            Principal::Account("acct-new".to_owned()),
            now() + SESSION_TTL_MS,
        )
        .unwrap();
        assert!(auth.principal(&first, now() + SESSION_TTL_MS).is_none());
    }

    #[test]
    fn one_principal_cannot_consume_the_whole_session_capacity() {
        let mut auth = DirectoryAuth::default();
        let account = "ab".repeat(32);
        for _ in 0..SESSION_PER_PRINCIPAL {
            auth.open_session(Principal::Account(account.clone()), now())
                .unwrap();
        }
        // The principal's next session is refused at its own cap…
        let error = auth
            .open_session(Principal::Account(account.clone()), now())
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<Refusal>(),
            Some(Refusal::RateLimited(_))
        ));
        assert_eq!(auth.sessions.len(), SESSION_PER_PRINCIPAL);
        // …but the global capacity is untouched: another principal (and
        // the admin) opens normally, so one account cannot starve the rest.
        auth.open_session(Principal::Account("cd".repeat(32)), now())
            .unwrap();
        auth.open_session(Principal::Admin, now()).unwrap();
        assert_eq!(auth.sessions.len(), SESSION_PER_PRINCIPAL + 2);
        // Expiry frees the principal's whole allowance without a refusal.
        let later = now() + SESSION_TTL_MS;
        for _ in 0..SESSION_PER_PRINCIPAL {
            auth.open_session(Principal::Account(account.clone()), later)
                .unwrap();
        }
        assert_eq!(auth.sessions.len(), SESSION_PER_PRINCIPAL);
    }

    #[test]
    fn a_code_is_used_once_and_only_by_its_purpose() {
        let mut auth = DirectoryAuth::default();
        let purpose = Purpose::SignIn {
            account: "ab".repeat(32),
        };
        let code = auth.issue_code(purpose.clone(), "a@b.co", now()).unwrap();
        assert_eq!(
            auth.check_code("a@b.co", PurposeKind::SignIn, &code, now())
                .unwrap(),
            purpose
        );
        assert!(
            auth.check_code("a@b.co", PurposeKind::SignIn, &code, now())
                .is_err()
        );
    }

    #[test]
    fn confirmation_and_sign_in_codes_have_independent_slots() {
        let mut auth = DirectoryAuth::default();
        let confirm = Purpose::Confirm {
            account: "ab".repeat(32),
        };
        let sign_in = Purpose::SignIn {
            account: "cd".repeat(32),
        };
        let confirm_code = auth.issue_code(confirm.clone(), "a@b.co", now()).unwrap();
        // The other flow can issue during the first flow's resend window.
        let mut sign_in_code = auth
            .issue_code(sign_in.clone(), "a@b.co", now() + 1)
            .unwrap();
        let same_flow_error = auth
            .issue_code(confirm.clone(), "a@b.co", now() + 1)
            .unwrap_err();
        assert!(matches!(
            same_flow_error.downcast_ref::<Refusal>(),
            Some(Refusal::RateLimited(_))
        ));

        // The two codes are sampled independently from the same
        // 1,000,000-value space, so they can coincide; when they do,
        // the sign-in code IS a correct confirmation code and the
        // cross-flow rejections below cannot hold. Re-issue the
        // sign-in code past its resend window until it differs, and
        // run the remaining checks at that issuance time.
        let mut issued_at = now() + 1;
        while sign_in_code == confirm_code {
            issued_at += CODE_RESEND_MS + 1;
            sign_in_code = auth
                .issue_code(sign_in.clone(), "a@b.co", issued_at)
                .unwrap();
        }

        // Presenting one flow's code to the other neither consumes nor
        // increments attempts on the code's own slot.
        assert!(
            auth.check_code("a@b.co", PurposeKind::Confirm, &sign_in_code, issued_at)
                .is_err()
        );
        assert!(
            auth.check_code("a@b.co", PurposeKind::SignIn, &confirm_code, issued_at)
                .is_err()
        );
        assert_eq!(
            auth.check_code("a@b.co", PurposeKind::Confirm, &confirm_code, issued_at)
                .unwrap(),
            confirm
        );
        assert_eq!(
            auth.check_code("a@b.co", PurposeKind::SignIn, &sign_in_code, issued_at)
                .unwrap(),
            sign_in
        );
    }

    #[test]
    fn issuing_again_for_the_same_purpose_replaces_its_slot_at_the_resend_boundary() {
        let mut auth = DirectoryAuth::default();
        let purpose = Purpose::Confirm {
            account: "ab".repeat(32),
        };
        let old_code = auth.issue_code(purpose.clone(), "a@b.co", now()).unwrap();
        let wrong = if old_code == "999999" {
            "000000"
        } else {
            "999999"
        };
        assert!(
            auth.check_code("a@b.co", PurposeKind::Confirm, wrong, now())
                .is_err()
        );
        let key = ("a@b.co".to_owned(), PurposeKind::Confirm);
        assert_eq!(auth.codes[&key].attempts, 1);

        let new_code = auth
            .issue_code(purpose.clone(), "a@b.co", now() + CODE_RESEND_MS)
            .unwrap();
        let pending = &auth.codes[&key];
        assert_eq!(pending.attempts, 0);
        assert_eq!(pending.sent_at, now() + CODE_RESEND_MS);
        assert_eq!(
            pending.digest,
            code_digest("a@b.co", PurposeKind::Confirm, &new_code)
        );
        assert_eq!(
            auth.check_code(
                "a@b.co",
                PurposeKind::Confirm,
                &new_code,
                now() + CODE_RESEND_MS,
            )
            .unwrap(),
            purpose
        );
    }

    #[test]
    fn a_code_is_refused_after_five_wrong_answers_and_after_expiry() {
        let mut auth = DirectoryAuth::default();
        let code = auth
            .issue_code(
                Purpose::Confirm {
                    account: "ab".repeat(32),
                },
                "a@b.co",
                now(),
            )
            .unwrap();
        let wrong = if code == "999999" { "000000" } else { "999999" };
        for _ in 0..CODE_ATTEMPTS {
            assert!(
                auth.check_code("a@b.co", PurposeKind::Confirm, wrong, now())
                    .is_err()
            );
        }
        assert!(
            auth.check_code("a@b.co", PurposeKind::Confirm, &code, now())
                .is_err()
        );

        let code = auth
            .issue_code(
                Purpose::Confirm {
                    account: "ab".repeat(32),
                },
                "a@b.co",
                now() + CODE_RESEND_MS,
            )
            .unwrap();
        assert!(
            auth.check_code(
                "a@b.co",
                PurposeKind::Confirm,
                &code,
                now() + CODE_RESEND_MS + CODE_TTL_MS,
            )
            .is_err()
        );
    }

    #[test]
    fn a_code_cannot_be_asked_for_again_within_a_minute() {
        let mut auth = DirectoryAuth::default();
        let purpose = Purpose::SignIn {
            account: "ab".repeat(32),
        };
        auth.issue_code(purpose.clone(), "a@b.co", now()).unwrap();
        let error = auth.issue_code(purpose, "a@b.co", now() + 1).unwrap_err();
        assert!(matches!(
            error.downcast_ref::<Refusal>(),
            Some(Refusal::RateLimited(_))
        ));
        assert_eq!(
            error.downcast_ref::<RetryAfterMs>(),
            Some(&RetryAfterMs { remaining: 59_999 })
        );
    }

    #[test]
    fn issuing_for_another_address_evicts_expired_codes_at_the_ttl_boundary() {
        let mut auth = DirectoryAuth::default();
        let purpose = Purpose::SignIn {
            account: "ab".repeat(32),
        };
        auth.issue_code(purpose.clone(), "a@b.co", now()).unwrap();
        // One millisecond before expiry the first code is still pending:
        // issuing for a second address must keep it.
        auth.issue_code(purpose.clone(), "c@d.co", now() + CODE_TTL_MS - 1)
            .unwrap();
        assert!(
            auth.codes
                .contains_key(&("a@b.co".to_owned(), PurposeKind::SignIn))
        );
        // At exactly expires_at the code is expired (check_code refuses at
        // expires_at <= now), so the same issuance sweep evicts it without
        // the first address ever checking.
        auth.issue_code(purpose, "e@f.co", now() + CODE_TTL_MS)
            .unwrap();
        assert!(
            !auth
                .codes
                .contains_key(&("a@b.co".to_owned(), PurposeKind::SignIn))
        );
        assert!(
            auth.codes
                .contains_key(&("c@d.co".to_owned(), PurposeKind::SignIn))
        );
        assert!(
            auth.codes
                .contains_key(&("e@f.co".to_owned(), PurposeKind::SignIn))
        );
    }

    #[test]
    fn the_sweep_keeps_unexpired_codes_even_after_their_attempts_run_out() {
        let mut auth = DirectoryAuth::default();
        let purpose = Purpose::Confirm {
            account: "ab".repeat(32),
        };
        let code = auth.issue_code(purpose.clone(), "a@b.co", now()).unwrap();
        let wrong = if code == "999999" { "000000" } else { "999999" };
        for _ in 0..CODE_ATTEMPTS {
            assert!(
                auth.check_code("a@b.co", PurposeKind::Confirm, wrong, now())
                    .is_err()
            );
        }
        // Issuing for another address inside the TTL sweeps expired codes
        // only: the exhausted code stays, so the attempt limit still refuses
        // even the right answer, and the new code verifies normally.
        let other = auth
            .issue_code(purpose.clone(), "c@d.co", now() + CODE_RESEND_MS)
            .unwrap();
        assert!(
            auth.codes
                .contains_key(&("a@b.co".to_owned(), PurposeKind::Confirm))
        );
        assert!(
            auth.check_code(
                "a@b.co",
                PurposeKind::Confirm,
                &code,
                now() + CODE_RESEND_MS,
            )
            .is_err()
        );
        assert_eq!(
            auth.check_code(
                "c@d.co",
                PurposeKind::Confirm,
                &other,
                now() + CODE_RESEND_MS,
            )
            .unwrap(),
            purpose
        );
    }

    #[test]
    fn pending_codes_are_capped_globally_and_refusal_is_deterministic() {
        let mut auth = DirectoryAuth::default();
        // Fill the global cap with distinct addresses and distinct
        // accounts, so only the global cap can bind.
        let mut first_code = None;
        for i in 0..CODE_PENDING_LIMIT {
            let code = auth
                .issue_code(
                    Purpose::SignIn {
                        account: format!("acct-{i}"),
                    },
                    &format!("user{i}@x.co"),
                    now(),
                )
                .unwrap();
            if i == 0 {
                first_code = Some(code);
            }
        }
        assert_eq!(auth.codes.len(), CODE_PENDING_LIMIT);
        // A new address from a new account is refused, deterministically:
        // the same refusal on retry, and nothing is evicted to make room.
        for _ in 0..2 {
            let error = auth
                .issue_code(
                    Purpose::SignIn {
                        account: "acct-new".to_owned(),
                    },
                    "new@x.co",
                    now(),
                )
                .unwrap_err();
            assert!(matches!(
                error.downcast_ref::<Refusal>(),
                Some(Refusal::RateLimited(_))
            ));
        }
        assert_eq!(auth.codes.len(), CODE_PENDING_LIMIT);
        // A resend for an address already in the map replaces its code
        // and still works at capacity once the cooldown has passed.
        let resent = auth
            .issue_code(
                Purpose::SignIn {
                    account: "acct-0".to_owned(),
                },
                "user0@x.co",
                now() + CODE_RESEND_MS,
            )
            .unwrap();
        assert_eq!(auth.codes.len(), CODE_PENDING_LIMIT);
        // The replaced code verifies exactly once; the superseded one
        // no longer does.
        assert!(
            auth.check_code(
                "user0@x.co",
                PurposeKind::SignIn,
                &first_code.unwrap(),
                now() + CODE_RESEND_MS
            )
            .is_err()
        );
        assert!(
            auth.check_code(
                "user0@x.co",
                PurposeKind::SignIn,
                &resent,
                now() + CODE_RESEND_MS
            )
            .is_ok()
        );
        assert!(
            auth.check_code(
                "user0@x.co",
                PurposeKind::SignIn,
                &resent,
                now() + CODE_RESEND_MS
            )
            .is_err()
        );
    }

    #[test]
    fn one_account_cannot_consume_the_whole_pending_capacity() {
        let mut auth = DirectoryAuth::default();
        let account = "ab".repeat(32);
        for i in 0..CODE_PENDING_PER_ACCOUNT {
            auth.issue_code(
                Purpose::Confirm {
                    account: account.clone(),
                },
                &format!("mine{i}@x.co"),
                now(),
            )
            .unwrap();
        }
        // The account's next new address is refused at its own cap…
        let error = auth
            .issue_code(
                Purpose::Confirm {
                    account: account.clone(),
                },
                "mine-next@x.co",
                now(),
            )
            .unwrap_err();
        assert!(matches!(
            error.downcast_ref::<Refusal>(),
            Some(Refusal::RateLimited(_))
        ));
        // …but the global capacity is untouched: another account issues
        // normally, so one account cannot starve the rest.
        let other = auth
            .issue_code(
                Purpose::SignIn {
                    account: "cd".repeat(32),
                },
                "other@x.co",
                now(),
            )
            .unwrap();
        assert_eq!(auth.codes.len(), CODE_PENDING_PER_ACCOUNT + 1);
        assert!(
            auth.check_code("other@x.co", PurposeKind::SignIn, &other, now())
                .is_ok()
        );
        // A resend for one of the account's own pending addresses still
        // replaces at the per-account cap. (Checking the other account's
        // code above consumed it, so the map is back to the account's own
        // cap count; the resend replaces in place and changes nothing.)
        auth.issue_code(
            Purpose::Confirm { account },
            "mine0@x.co",
            now() + CODE_RESEND_MS,
        )
        .unwrap();
        assert_eq!(auth.codes.len(), CODE_PENDING_PER_ACCOUNT);
    }

    #[test]
    fn expired_codes_free_capacity_before_the_caps_are_checked() {
        let mut auth = DirectoryAuth::default();
        let account = "ab".repeat(32);
        for i in 0..CODE_PENDING_PER_ACCOUNT {
            auth.issue_code(
                Purpose::Confirm {
                    account: account.clone(),
                },
                &format!("old{i}@x.co"),
                now(),
            )
            .unwrap();
        }
        // At the TTL boundary every pending code for the account has
        // expired; the issuance sweep reclaims them first, so a new
        // address is admitted instead of refused.
        auth.issue_code(
            Purpose::Confirm { account },
            "fresh@x.co",
            now() + CODE_TTL_MS,
        )
        .unwrap();
        assert_eq!(auth.codes.len(), 1);
        assert!(
            auth.codes
                .contains_key(&("fresh@x.co".to_owned(), PurposeKind::Confirm))
        );
    }

    #[test]
    fn a_signed_request_verifies_once_inside_its_window() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let signed = sign_request(
            &key,
            "GET",
            "/api/world/directory?world=x",
            b"",
            now(),
            "n1",
        )
        .unwrap();
        let mut replays = ReplayGuard::default();
        let who = verify_signed(
            &mut replays,
            &signed,
            "GET",
            "/api/world/directory?world=x",
            b"",
            now(),
        )
        .unwrap();
        assert_eq!(who, signed.key);
        assert!(
            verify_signed(
                &mut replays,
                &signed,
                "GET",
                "/api/world/directory?world=x",
                b"",
                now()
            )
            .is_err()
        );
    }

    #[test]
    fn a_signed_request_replay_is_refused_through_the_inclusive_window_edge() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let at = now();
        let target = "/api/world/directory?world=x";
        let signed = sign_request(&key, "GET", target, b"", at, "edge").unwrap();
        let mut replays = ReplayGuard::default();

        assert!(verify_signed(&mut replays, &signed, "GET", target, b"", at).is_ok());
        for instant in [
            at + SIGNED_WINDOW_MS - 1,
            at + SIGNED_WINDOW_MS,
            at + SIGNED_WINDOW_MS + 1,
        ] {
            assert!(
                verify_signed(&mut replays, &signed, "GET", target, b"", instant).is_err(),
                "replay accepted at {instant}"
            );
        }

        let mut boundary_replays = ReplayGuard::default();
        assert!(
            verify_signed(
                &mut boundary_replays,
                &signed,
                "GET",
                target,
                b"",
                at + SIGNED_WINDOW_MS,
            )
            .is_ok()
        );
    }

    #[test]
    fn one_key_filling_its_allowance_cannot_starve_a_second_key() {
        // End to end through verify_signed: one key spends its whole
        // per-key allowance on distinct valid requests, its next fresh
        // request is refused, and a second key is still admitted.
        let first = SigningKey::from_bytes(&[7; 32]);
        let second = SigningKey::from_bytes(&[8; 32]);
        let target = "/api/world/directory?world=x";
        let at = now();
        let mut replays = ReplayGuard::default();
        for i in 0..SIGNED_NONCE_PER_KEY_LIMIT {
            let signed =
                sign_request(&first, "GET", target, b"", at, &format!("fill-{i}")).unwrap();
            verify_signed(&mut replays, &signed, "GET", target, b"", at).unwrap();
        }
        let one_more = sign_request(&first, "GET", target, b"", at, "fill-one-more").unwrap();
        let err = verify_signed(&mut replays, &one_more, "GET", target, b"", at).unwrap_err();
        assert!(format!("{err:#}").contains("one key"), "{err:#}");
        let other = sign_request(&second, "GET", target, b"", at, "fresh").unwrap();
        assert!(verify_signed(&mut replays, &other, "GET", target, b"", at).is_ok());
    }

    #[test]
    fn a_replay_is_still_refused_when_its_key_is_at_its_allowance() {
        let at = now();
        let mut replays = ReplayGuard::default();
        for i in 0..SIGNED_NONCE_PER_KEY_LIMIT {
            replays.accept("aa", &format!("n{i}"), at, at).unwrap();
        }
        // A fresh nonce from the same key is refused by the bound...
        let err = replays.accept("aa", "fresh", at, at).unwrap_err();
        assert!(format!("{err:#}").contains("one key"), "{err:#}");
        // ...but a replay of an admitted nonce is refused as a replay,
        // never admitted merely because the guard is full.
        let err = replays.accept("aa", "n0", at, at).unwrap_err();
        assert!(format!("{err:#}").contains("already used"), "{err:#}");
    }

    #[test]
    fn expired_replay_entries_refill_the_key_allowance() {
        let at = now();
        let mut replays = ReplayGuard::default();
        for i in 0..SIGNED_NONCE_PER_KEY_LIMIT {
            replays.accept("aa", &format!("n{i}"), at, at).unwrap();
        }

        let later = at + SIGNED_WINDOW_MS + 1;
        replays.accept("aa", "fresh", later, later).unwrap();
        assert_eq!(replays.seen.len(), 1);
        assert_eq!(replays.seen_by_key.get("aa"), Some(&1));
    }

    #[test]
    fn retained_replay_state_stays_within_the_documented_hard_bound() {
        let at = now();
        let mut replays = ReplayGuard::default();
        // Sixteen keys can hold a full allowance each: exactly the
        // global limit. A seventeenth key is refused by the global
        // bound, and no key's entries are evicted to make room.
        for k in 0..16 {
            let key = format!("key{k}");
            for i in 0..SIGNED_NONCE_PER_KEY_LIMIT {
                replays.accept(&key, &format!("n{i}"), at, at).unwrap();
            }
        }
        assert_eq!(replays.seen.len(), SIGNED_NONCE_LIMIT);
        assert!(replays.accept("key16", "n0", at, at).is_err());
        assert_eq!(replays.seen.len(), SIGNED_NONCE_LIMIT);
    }

    #[test]
    fn concurrent_duplicates_cannot_race_past_admission() {
        // The hub shares one guard behind a mutex; the same signed
        // request presented from many threads at once is admitted
        // exactly once.
        let key = SigningKey::from_bytes(&[9; 32]);
        let target = "/api/world/directory?world=x";
        let at = now();
        let signed = sign_request(&key, "GET", target, b"", at, "race").unwrap();
        let shared = std::sync::Arc::new(std::sync::Mutex::new(ReplayGuard::default()));
        let admitted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let shared = shared.clone();
                let admitted = admitted.clone();
                let signed = signed.clone();
                std::thread::spawn(move || {
                    let mut replays = shared.lock().unwrap();
                    if verify_signed(&mut replays, &signed, "GET", target, b"", at).is_ok() {
                        admitted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        assert_eq!(admitted.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn a_signed_request_is_bound_to_its_method_target_body_and_time() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let signed =
            sign_request(&key, "POST", "/api/world/directory", b"{}", now(), "n2").unwrap();
        for (method, target, body, at) in [
            ("GET", "/api/world/directory", b"{}".as_slice(), now()),
            ("POST", "/api/world/other", b"{}".as_slice(), now()),
            ("POST", "/api/world/directory", b"{ }".as_slice(), now()),
            (
                "POST",
                "/api/world/directory",
                b"{}".as_slice(),
                now() + SIGNED_WINDOW_MS + 1,
            ),
        ] {
            let mut replays = ReplayGuard::default();
            let mut moved = signed.clone();
            moved.at = at;
            assert!(verify_signed(&mut replays, &moved, method, target, body, now()).is_err());
        }
    }

    fn boot_refused(error: &anyhow::Error) -> bool {
        matches!(
            error.downcast_ref::<Refusal>(),
            Some(Refusal::RateLimited(_))
        )
    }

    #[test]
    fn signed_requests_are_refused_inside_the_boot_window_and_accepted_after_it() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let boot = now();
        let window = Duration::from_mins(10);
        let mut replays = ReplayGuard::after_boot(boot, window);
        let target = "/api/world/directory";

        let early = sign_request(&key, "GET", target, b"", boot + 599_000, "b1").unwrap();
        let error =
            verify_signed(&mut replays, &early, "GET", target, b"", boot + 599_000).unwrap_err();
        assert!(boot_refused(&error), "{error:#}");

        let late = sign_request(&key, "GET", target, b"", boot + 600_000, "b2").unwrap();
        assert!(verify_signed(&mut replays, &late, "GET", target, b"", boot + 600_000).is_ok());
    }

    #[test]
    fn a_request_captured_before_a_restart_is_refused_during_the_boot_window() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let boot = now();
        let captured = sign_request(&key, "GET", "/x", b"", boot - 60_000, "old").unwrap();
        let mut replays = ReplayGuard::after_boot(boot, Duration::from_mins(10));
        let error =
            verify_signed(&mut replays, &captured, "GET", "/x", b"", boot + 60_000).unwrap_err();
        assert!(boot_refused(&error), "{error:#}");
    }

    #[test]
    fn a_zero_boot_window_refuses_nothing() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let mut replays = ReplayGuard::after_boot(now(), Duration::ZERO);
        let signed = sign_request(&key, "GET", "/x", b"", now(), "z1").unwrap();
        assert!(verify_signed(&mut replays, &signed, "GET", "/x", b"", now()).is_ok());
    }

    #[test]
    fn sign_request_refuses_nonces_verify_signed_would_reject() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let long = "a".repeat(65);
        for bad in [
            "",
            long.as_str(),
            "has space",
            "under_score",
            "plus+sign",
            "dot.name",
            "n\u{e9}",
        ] {
            let error = sign_request(&key, "GET", "/x", b"", now(), bad).unwrap_err();
            assert!(format!("{error:#}").contains("nonce"), "{bad:?}: {error:#}");
        }
        let max = "a".repeat(64);
        for good in ["n1", "abc-DEF-123", max.as_str()] {
            let signed = sign_request(&key, "GET", "/x", b"", now(), good).unwrap();
            let mut replays = ReplayGuard::default();
            assert!(
                verify_signed(&mut replays, &signed, "GET", "/x", b"", now()).is_ok(),
                "{good:?}"
            );
        }
    }

    // Property coverage for the nonce-domain invariant (Codex finding on
    // PR #6539): for every generated nonce, `sign_request` succeeds exactly
    // when an independent oracle — written from the `verify_signed` contract,
    // not from `nonce_in_domain` — accepts the nonce, and every accepted
    // nonce round-trips through `verify_signed`.
    proptest::proptest! {
        #[test]
        fn sign_request_accepts_exactly_the_verify_signed_nonce_domain(
            nonce in proptest::string::string_regex(".{0,70}").unwrap()
        ) {
            // Independent oracle: 1-64 chars, each an ASCII letter, digit
            // or '-', measured in bytes to mirror the wire contract.
            let oracle = !nonce.is_empty()
                && nonce.len() <= 64
                && nonce.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            let key = SigningKey::from_bytes(&[7; 32]);
            let result = sign_request(&key, "GET", "/x", b"", now(), &nonce);
            proptest::prop_assert_eq!(result.is_ok(), oracle, "nonce {:?}", nonce);
            if let Ok(signed) = result {
                let mut replays = ReplayGuard::default();
                proptest::prop_assert!(
                    verify_signed(&mut replays, &signed, "GET", "/x", b"", now()).is_ok(),
                    "oracle-accepted nonce {:?} must verify", nonce
                );
            }
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum Guess {
        /// The target slot's own current code.
        Own,
        /// The other flow's current code (the #6177 confusion).
        Other,
        /// A code that is not the target slot's.
        Wrong,
    }

    #[derive(Clone, Copy, Debug)]
    enum PendingCodeOp {
        Issue(usize),
        Check(usize, Guess),
        Advance(u64),
    }

    fn pending_code_op_strategy() -> impl proptest::strategy::Strategy<Value = PendingCodeOp> {
        use proptest::prelude::*;
        prop_oneof![
            3 => (0..2usize).prop_map(PendingCodeOp::Issue),
            4 => (0..2usize, 0..3u8).prop_map(|(idx, g)| PendingCodeOp::Check(
                idx,
                match g {
                    0 => Guess::Own,
                    1 => Guess::Other,
                    _ => Guess::Wrong,
                },
            )),
            2 => (0..90_000u64).prop_map(PendingCodeOp::Advance),
            1 => (90_000..1_200_000u64).prop_map(PendingCodeOp::Advance),
        ]
    }

    // Property coverage for pending-code flow isolation (Codex P1 on
    // PR #6479): generate interleaved issuance, verification, and time
    // advancement across both flows for one address, and check every
    // step against an independent per-slot model. An operation on one
    // flow's slot must preserve the other slot's code, resend window,
    // and attempt budget exactly. The one cross-slot effect in the
    // production code is the issuance sweep, which removes EXPIRED
    // slots of either flow and nothing else — the model accounts for
    // exactly that and nothing more.
    proptest::proptest! {
        #[test]
        fn pending_code_slots_are_isolated_across_flows(
            ops in proptest::collection::vec(pending_code_op_strategy(), 1..48)
        ) {
            #[derive(Clone, Debug)]
            struct SlotModel {
                code: String,
                sent_at: u64,
                expires_at: u64,
                attempts: u32,
            }

            fn wrong_code(exclude: Option<&str>) -> String {
                if exclude == Some("000000") {
                    "000001".to_owned()
                } else {
                    "000000".to_owned()
                }
            }

            let address = "a@b.co";
            let purposes = [
                Purpose::Confirm {
                    account: "ab".repeat(32),
                },
                Purpose::SignIn {
                    account: "cd".repeat(32),
                },
            ];
            let kinds = [PurposeKind::Confirm, PurposeKind::SignIn];
            // The full observable state of one production slot.
            let snapshot = |auth: &DirectoryAuth, idx: usize| -> Option<([u8; 32], u64, u64, u32)> {
                auth.codes
                    .get(&(address.to_owned(), kinds[idx]))
                    .map(|p| (p.digest, p.sent_at, p.expires_at, p.attempts))
            };

            let mut auth = DirectoryAuth::default();
            let mut model: [Option<SlotModel>; 2] = [None, None];
            let mut now = now();

            for op in &ops {
                match *op {
                    PendingCodeOp::Advance(dt) => {
                        now += dt;
                    }
                    PendingCodeOp::Issue(idx) => {
                        let other = 1 - idx;
                        let other_before = snapshot(&auth, other);
                        // Post-sweep view of the target slot: issuance
                        // sweeps expired codes first, so an expired slot
                        // cannot rate-limit a fresh issuance.
                        let live = match model[idx].take() {
                            Some(slot) if slot.expires_at > now => Some(slot),
                            _ => None,
                        };
                        let rate_limited = matches!(
                            &live,
                            Some(slot) if slot.sent_at + CODE_RESEND_MS > now
                        );
                        let result = auth.issue_code(purposes[idx].clone(), address, now);
                        if rate_limited {
                            let err = result.expect_err("model predicts the resend window");
                            proptest::prop_assert!(
                                matches!(
                                    err.downcast_ref::<Refusal>(),
                                    Some(Refusal::RateLimited(_))
                                ),
                                "issue inside the resend window must be rate-limited, got {err:?}"
                            );
                            model[idx] = live;
                        } else {
                            let code = result.expect("model predicts issuance");
                            model[idx] = Some(SlotModel {
                                code,
                                sent_at: now,
                                expires_at: now + CODE_TTL_MS,
                                attempts: 0,
                            });
                        }
                        // The other slot survives issuance untouched
                        // while unexpired; an expired other slot is
                        // removed by the sweep and only by the sweep.
                        let expected_other = match &model[other] {
                            Some(slot) if slot.expires_at > now => {
                                proptest::prop_assert!(
                                    other_before.is_some(),
                                    "live modelled slot missing from production state"
                                );
                                other_before
                            }
                            _ => None,
                        };
                        proptest::prop_assert_eq!(
                            snapshot(&auth, other),
                            expected_other,
                            "issue on flow {} mutated the other flow's slot",
                            idx
                        );
                    }
                    PendingCodeOp::Check(idx, guess) => {
                        let other = 1 - idx;
                        let other_before = snapshot(&auth, other);
                        let guess_code = match guess {
                            Guess::Own => model[idx]
                                .as_ref()
                                .map_or_else(|| wrong_code(None), |s| s.code.clone()),
                            Guess::Other => model[other].as_ref().map_or_else(
                                || wrong_code(model[idx].as_ref().map(|s| s.code.as_str())),
                                |s| s.code.clone(),
                            ),
                            Guess::Wrong => {
                                wrong_code(model[idx].as_ref().map(|s| s.code.as_str()))
                            }
                        };
                        #[derive(PartialEq)]
                        enum CheckExpect {
                            Absent,
                            Dead,
                            Wrong,
                            Match,
                        }
                        let expectation = match &model[idx] {
                            None => CheckExpect::Absent,
                            Some(slot)
                                if slot.expires_at <= now
                                    || slot.attempts >= CODE_ATTEMPTS =>
                            {
                                CheckExpect::Dead
                            }
                            Some(slot) if guess_code != slot.code => CheckExpect::Wrong,
                            Some(_) => CheckExpect::Match,
                        };
                        let result = auth.check_code(address, kinds[idx], &guess_code, now);
                        match expectation {
                            CheckExpect::Absent => {
                                proptest::prop_assert!(
                                    result.is_err(),
                                    "check with no pending code must fail"
                                );
                            }
                            CheckExpect::Dead => {
                                proptest::prop_assert!(
                                    result.is_err(),
                                    "expired or attempt-exhausted code must fail"
                                );
                                model[idx] = None;
                            }
                            CheckExpect::Wrong => {
                                proptest::prop_assert!(
                                    result.is_err(),
                                    "a wrong code must fail"
                                );
                                model[idx].as_mut().expect("slot modelled live").attempts += 1;
                            }
                            CheckExpect::Match => {
                                let purpose =
                                    result.expect("model predicts the presented code matches");
                                proptest::prop_assert_eq!(purpose, purposes[idx].clone());
                                model[idx] = None;
                            }
                        }
                        // check_code never touches the other slot — it
                        // does not even sweep it.
                        proptest::prop_assert_eq!(
                            snapshot(&auth, other),
                            other_before,
                            "check on flow {} mutated the other flow's slot",
                            idx
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hex_bytes_refuses_plus_encoded_pairs() {
        // #2517: '+' pairs must not decode at either auth shape.
        assert!(hex_bytes::<32>(&"+a".repeat(32)).is_none());
        assert!(hex_bytes::<64>(&"+a".repeat(64)).is_none());
        let mut mixed = "0a".repeat(64);
        mixed.replace_range(0..2, "+a");
        assert!(hex_bytes::<64>(&mixed).is_none());
        // Canonical hex in either case still decodes, identically.
        assert_eq!(
            hex_bytes::<64>(&"0a".repeat(64)),
            hex_bytes::<64>(&"0A".repeat(64))
        );
    }

    #[test]
    fn a_signed_request_replayed_in_plus_encoding_is_refused() {
        // #2517: a byte below 0x10 has a canonical pair with a leading
        // '0' ("07") and a '+' spelling ("+7") that decodes identically.
        // Before the hexdigit gate, re-encoding a captured request's
        // key that way verified again under a fresh replay-guard id
        // (the guard keys on the key string); now it is refused.
        // Find a signing key whose verifying-key hex has at least one
        // pair with a leading '0' — each such pair has a '+' spelling.
        let plus_encode = |hex: &str| -> String {
            hex.as_bytes()
                .chunks(2)
                .map(|pair| {
                    if pair[0] == b'0' {
                        format!("+{}", pair[1] as char)
                    } else {
                        String::from_utf8(pair.to_vec()).unwrap()
                    }
                })
                .collect()
        };
        let mut signed = None;
        for seed in 0_u8..=255 {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let candidate = sign_request(&key, "GET", "/x", b"", now(), "n1").unwrap();
            if plus_encode(&candidate.key) != candidate.key {
                signed = Some(candidate);
                break;
            }
        }
        let signed = signed.expect("some seed's key has a '+'-spellable pair");
        let mut replays = ReplayGuard::default();
        assert!(verify_signed(&mut replays, &signed, "GET", "/x", b"", now()).is_ok());
        let mut replayed = signed.clone();
        replayed.key = plus_encode(&signed.key);
        assert_ne!(replayed.key, signed.key);
        assert!(verify_signed(&mut replays, &replayed, "GET", "/x", b"", now()).is_err());
    }

    #[test]
    fn a_signed_request_with_a_non_canonical_s_is_refused() {
        let key = SigningKey::from_bytes(&[7; 32]);
        let mut signed = sign_request(&key, "GET", "/x", b"", now(), "z2").unwrap();
        let raw = hex_bytes::<64>(&signed.signature).unwrap();
        signed.signature = hex_encode(&with_non_canonical_s(raw));
        let mut replays = ReplayGuard::default();
        assert!(verify_signed(&mut replays, &signed, "GET", "/x", b"", now()).is_err());
    }

    #[test]
    fn a_signed_request_under_a_small_order_key_is_refused() {
        let signed = Signed {
            key: hex_encode(&IDENTITY_KEY),
            at: now(),
            nonce: "z3".to_owned(),
            signature: hex_encode(&identity_forgery()),
        };
        let mut replays = ReplayGuard::default();
        assert!(verify_signed(&mut replays, &signed, "GET", "/x", b"", now()).is_err());
    }

    #[test]
    fn observability_helpers_track_sessions_codes_and_replay_guard_capacity() -> Result<()> {
        assert!(Principal::Admin.is_admin());
        assert_eq!(Principal::Admin.account_id(), None);
        let acct = Principal::Account("acct-1".to_owned());
        assert!(!acct.is_admin());
        assert_eq!(acct.account_id(), Some("acct-1"));

        assert!(Caller::default().is_anonymous());
        assert!(!Caller::from_secret("sess.abc").is_anonymous());

        let mut auth = DirectoryAuth::default();
        assert_eq!(auth.session_count(), 0);
        assert_eq!(auth.active_session_count(1_000), 0);
        assert_eq!(auth.pending_code_count(), 0);
        assert_eq!(auth.active_pending_code_count(1_000), 0);

        let token = auth.open_session(acct, 1_000)?;
        assert_eq!(auth.session_count(), 1);
        assert_eq!(auth.active_session_count(1_000), 1);
        assert_eq!(auth.active_session_count(1_000 + SESSION_TTL_MS), 0);
        auth.close_session(&token);
        assert_eq!(auth.session_count(), 0);

        let _code = auth.issue_code(
            Purpose::Confirm {
                account: "acct-1".to_owned(),
            },
            "alice@example.com",
            2_000,
        )?;
        assert_eq!(auth.pending_code_count(), 1);
        assert_eq!(auth.active_pending_code_count(2_000), 1);

        let mut guard = ReplayGuard::after_boot(1_000, Duration::from_secs(10));
        assert!(guard.in_boot_window(5_000));
        assert!(!guard.in_boot_window(11_000));
        assert_eq!(guard.tracked_nonce_count(), 0);
        assert_eq!(guard.tracked_key_count(), 0);
        assert_eq!(guard.key_nonce_count("key-a"), 0);

        guard.accept("key-a", "nonce-1", 12_000, 12_000)?;
        assert_eq!(guard.tracked_nonce_count(), 1);
        assert_eq!(guard.tracked_key_count(), 1);
        assert_eq!(guard.key_nonce_count("key-a"), 1);
        assert_eq!(guard.key_nonce_count("key-b"), 0);
        Ok(())
    }
}
