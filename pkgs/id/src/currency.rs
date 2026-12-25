//! Currency rate authorisations as signed ID-graph objects (#2290,
//! Phase 1 = #3800).
//!
//! A `RateAuthorisation` is an ordinary signed chained event
//! ([`crate::chain`]) whose body is the authorisation object, following
//! the [`crate::attestation`] precedent. The ledger-facing field set is
//! decided by the conversion-engine design (#2063 §2); the graph
//! representation is the task 5741 design record on #2290:
//!
//! - **Authorisation** (kind `currency.rate_authorisation`): one
//!   direction only — `source_ledger` → `dest_ledger` at the
//!   integer-rational rate `rate_num / rate_den`, applied scale-aware
//!   as `y = floor(x · rate_num / rate_den)` (rounding always down).
//!   The reverse direction is a separate object or none; neither
//!   implies the other.
//! - **Revocation** (kind `currency.rate_authorisation_revoke`): a
//!   signed event on the issuer's chain naming the authorisation, the
//!   version from which it is revoked, and the effective time.
//!   Revocation stops new conversions only; posted conversions are
//!   untouched (#2063 §2).
//!
//! State is a fold over the objects alone ([`fold_authorisation`]):
//! the live object is the highest version, with the lexicographically
//! greatest canonical body bytes breaking equal-version ties; a signed
//! revoke covering that version folds the authorisation as revoked,
//! and no older version revives in its place. A body naming an issuer
//! other than the event's verified author is invalid, not merely
//! untrusted (design record, gateway verification step 1).
//!
//! Library-only: no gateway or control-plane code lives here (that is
//! Phases 2–3, #3801/#3802).

use p2panda_core::{Hash, SeqNum, SigningKey};
use serde::{Deserialize, Serialize};

use crate::chain::{self, ChainExt, Event};

pub use id_store::issuer_rotation::{IssuerId, author_id, issuer_id};

/// Graph-native currency definitions and value-event contracts.
pub mod graph;

/// Graph token rate offers and conversion receipts: wire bodies and the
/// exact output arithmetic (#2803, format spec §1.5, §1.6).
pub mod offer;

/// Graph-native conversion execution: the §5 pre-execution checks, swap
/// agreements, cited legs and recovery state (#2803, format spec §5).
pub mod swap;

/// Deterministic graph-native currency fold over the graph contracts.
pub mod fold;

/// Issuer snapshots over the fold: balance roots, frontier, recomputation.
pub mod snapshot;

/// The anchored half of snapshot reconciliation: identity-normalized
/// `ledger_accounts_root`, the mint-offset equation and the root check
/// (#10070 item 2, format spec §3).
#[cfg(feature = "world-state")]
pub mod anchored_root;

/// Graph-native app-facing currency client. The ledger-anchored client is
/// separate, in the `anchored_client` module.
pub mod client;

/// The currency gateway's signed request envelope (#2319).
#[cfg(feature = "world-state")]
pub mod gateway;

/// The ledger-anchored app-facing currency client over the gateway
/// (#2803, spec §4 anchored binding).
#[cfg(feature = "world-state")]
pub mod anchored_client;

/// The F5 proof of concept composing registry, factory, and gateway
/// over a single currency (#2321).
#[cfg(feature = "world-state")]
pub mod gateway_poc;

/// F4 reconciliation and supply audit over the composed gateway:
/// graph ↔ registry ↔ ledger drift, reported, never repaired
/// (#2320, design section 7.3).
#[cfg(feature = "world-state")]
pub mod reconcile;

/// The production currency gateway service (#5522, remainder of
/// #10070 item 1): the single logical writer (design §4.5)
/// running the §4.3 pipeline over the F1 registry, F2 factory,
/// and F3 envelope, with durable write-ahead intents and the
/// invariant-7 intent↔ledger join.
#[cfg(feature = "world-state")]
pub mod gateway_service;

/// The gateway verification flow for conversion submissions
/// (#3801, Phase 2 of #2290): chain decode + signature, LP-tier
/// eligibility, the account-control chain, and live-state checks
/// over the Phase 1 fold, consulted at submission time. Every
/// failure is a typed pre-flight refusal (FAILED_PRE_SUBMIT)
/// with zero TigerBeetle writes; settlement is #3802.
#[cfg(feature = "world-state")]
pub mod conversion;

/// The event kind carrying a rate authorisation body.
pub const RATE_AUTHORISATION_KIND: &str = "currency.rate_authorisation";

/// The event kind carrying a rate authorisation revocation body.
pub const RATE_AUTHORISATION_REVOKE_KIND: &str = "currency.rate_authorisation_revoke";

/// Who may convert under an authorisation (#2063 §2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthorisedCallers {
    /// Any caller.
    Any,
    /// Only the listed identities; the list must be non-empty.
    Allowlist(Vec<IssuerId>),
    /// Only this one counterparty.
    Single(IssuerId),
}

impl AuthorisedCallers {
    /// Whether `caller` is authorised under this policy.
    #[must_use]
    pub fn allows(&self, caller: &IssuerId) -> bool {
        match self {
            Self::Any => true,
            Self::Allowlist(list) => list.contains(caller),
            Self::Single(only) => only == caller,
        }
    }
}

/// A rate authorisation body: LP `issuer_id` offers conversions from
/// `source_ledger` to `dest_ledger` at `rate_num / rate_den`, under
/// the amount, cap, caller, and time policy carried here. One
/// direction only; the reverse is a separate object or none.
///
/// A new version is a new signed event on the issuer's chain with the
/// same `authorisation_id` and `version + 1`. No in-place edits, ever.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateAuthorisation {
    /// Stable across versions of this authorisation.
    pub authorisation_id: u128,
    /// Monotonic per `authorisation_id`.
    pub version: u64,
    /// The offering LP; must equal the event author (verifying key).
    pub issuer_id: IssuerId,
    /// The ledger conversions draw from; must be non-empty and differ
    /// from `dest_ledger`.
    pub source_ledger: String,
    /// The ledger conversions pay into; must be non-empty and differ
    /// from `source_ledger`.
    pub dest_ledger: String,
    /// Positive rate numerator (integer-rational rate, #2063 §2).
    pub rate_num: u128,
    /// Rate denominator; non-zero in a valid authorisation.
    pub rate_den: u128,
    /// Smallest convertible amount, in source-ledger units; at most
    /// `max_amount`.
    pub min_amount: u128,
    /// Largest convertible amount, in source-ledger units.
    pub max_amount: u128,
    /// Positive total convertible volume, in source-ledger units.
    pub total_cap: u128,
    /// Who may convert under this authorisation.
    pub authorised_callers: AuthorisedCallers,
    /// No conversions before this time (unix seconds).
    pub not_before: u64,
    /// Mandatory expiry (unix seconds), strictly after `not_before`;
    /// no conversions at or after this time.
    pub expires_at: u64,
    /// Optional window (seconds) in which a posted conversion may be
    /// reversed at the original rate (#2063 §4.4).
    pub reversal_window_secs: Option<u64>,
    /// Optional fee in basis points, at most 10,000; fees are
    /// non-refundable unless stated (#2063 §4.4).
    pub fee_bps: Option<u32>,
}

impl RateAuthorisation {
    /// The canonical body bytes this authorisation is signed over.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the authorisation cannot be serialized
    /// (not expected for this shape).
    pub fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Decodes an authorisation from a signed event's body bytes.
    ///
    /// # Errors
    ///
    /// Returns a JSON error if the bytes are not an authorisation object, or
    /// if they repeat an object key (#8794).
    pub fn from_body(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        id_core::json_unique::from_slice_without_duplicate_keys(bytes)
    }

    /// Checks this body against its event's verified author.
    ///
    /// # Errors
    ///
    /// Returns a [`ValidateError`] when the issuer does not match, the
    /// rate numerator or denominator is zero, the amount bounds or time
    /// window are invalid, the fee exceeds 10,000 basis points, either
    /// ledger is empty or both ledgers are equal, the total cap is zero,
    /// or the caller allowlist is empty.
    pub fn validate(&self, author: &IssuerId) -> Result<(), ValidateError> {
        if self.issuer_id != *author {
            return Err(ValidateError::IssuerMismatch);
        }
        if self.rate_den == 0 {
            return Err(ValidateError::ZeroRateDenominator);
        }
        if self.rate_num == 0 {
            return Err(ValidateError::ZeroRateNumerator);
        }
        if self.min_amount > self.max_amount {
            return Err(ValidateError::MinAmountExceedsMaxAmount);
        }
        if self.expires_at <= self.not_before {
            return Err(ValidateError::InvalidTimeWindow);
        }
        if self.fee_bps.is_some_and(|fee_bps| fee_bps > 10_000) {
            return Err(ValidateError::FeeBpsTooHigh);
        }
        if self.source_ledger.is_empty() {
            return Err(ValidateError::EmptySourceLedger);
        }
        if self.dest_ledger.is_empty() {
            return Err(ValidateError::EmptyDestinationLedger);
        }
        if self.source_ledger == self.dest_ledger {
            return Err(ValidateError::SameSourceAndDestinationLedger);
        }
        if self.total_cap == 0 {
            return Err(ValidateError::ZeroTotalCap);
        }
        if matches!(&self.authorised_callers, AuthorisedCallers::Allowlist(list) if list.is_empty())
        {
            return Err(ValidateError::EmptyAllowlist);
        }
        Ok(())
    }

    /// Converts a source amount at this authorisation's rate:
    /// `floor(amount · rate_num / rate_den)`, rounding always down in
    /// the LP's favour (#2063 §2). Callers apply ledger scale
    /// normalisation to the result.
    ///
    /// Returns `None` on overflow or a zero denominator.
    #[must_use]
    pub fn apply_rate(&self, amount: u128) -> Option<u128> {
        amount
            .checked_mul(self.rate_num)?
            .checked_div(self.rate_den)
    }
}

/// A revocation body: the issuer revokes `authorisation_id` from
/// version `revoked_version_from` at `effective_at`. Only the
/// issuer's signature revokes in the graph; the platform can only
/// suspend gateway acceptance locally (#2290 design record).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateAuthorisationRevoke {
    /// The authorisation being revoked.
    pub authorisation_id: u128,
    /// The first revoked version; this and later versions are revoked.
    pub revoked_version_from: u64,
    /// When the revocation takes effect (unix seconds).
    pub effective_at: u64,
    /// Optional human-readable reason.
    pub reason: Option<String>,
}

impl RateAuthorisationRevoke {
    /// The canonical body bytes this revocation is signed over.
    ///
    /// # Errors
    ///
    /// As [`RateAuthorisation::body`].
    pub fn body(&self) -> Result<Vec<u8>, serde_json::Error> {
        serde_json::to_vec(self)
    }

    /// Decodes a revocation from a signed event's body bytes.
    ///
    /// # Errors
    ///
    /// As [`RateAuthorisation::from_body`].
    pub fn from_body(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        id_core::json_unique::from_slice_without_duplicate_keys(bytes)
    }
}

/// Why an authorisation body is invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidateError {
    /// The body names an issuer other than the event author.
    IssuerMismatch,
    /// The rate numerator is zero.
    ZeroRateNumerator,
    /// The rate denominator is zero.
    ZeroRateDenominator,
    /// The minimum amount is greater than the maximum amount.
    MinAmountExceedsMaxAmount,
    /// The expiry is not after the start of the validity window.
    InvalidTimeWindow,
    /// The optional fee is greater than 10,000 basis points.
    FeeBpsTooHigh,
    /// The source ledger is empty.
    EmptySourceLedger,
    /// The destination ledger is empty.
    EmptyDestinationLedger,
    /// The source and destination ledgers are equal.
    SameSourceAndDestinationLedger,
    /// The total conversion cap is zero.
    ZeroTotalCap,
    /// The caller allowlist contains no identities.
    EmptyAllowlist,
}

impl std::fmt::Display for ValidateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::IssuerMismatch => write!(
                f,
                "authorisation body names an issuer other than the event author"
            ),
            Self::ZeroRateNumerator => write!(f, "authorisation rate numerator is zero"),
            Self::ZeroRateDenominator => write!(f, "authorisation rate denominator is zero"),
            Self::MinAmountExceedsMaxAmount => {
                write!(f, "authorisation minimum amount exceeds maximum amount")
            }
            Self::InvalidTimeWindow => {
                write!(f, "authorisation expiry must be after not-before time")
            }
            Self::FeeBpsTooHigh => {
                write!(f, "authorisation fee exceeds 10,000 basis points")
            }
            Self::EmptySourceLedger => write!(f, "authorisation source ledger is empty"),
            Self::EmptyDestinationLedger => {
                write!(f, "authorisation destination ledger is empty")
            }
            Self::SameSourceAndDestinationLedger => {
                write!(f, "authorisation source and destination ledgers are equal")
            }
            Self::ZeroTotalCap => write!(f, "authorisation total cap is zero"),
            Self::EmptyAllowlist => write!(f, "authorisation caller allowlist is empty"),
        }
    }
}

impl std::error::Error for ValidateError {}

/// The folded state of one authorisation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuthorisationState {
    /// The highest version stands and no signed revoke covers it.
    Live(RateAuthorisation),
    /// The highest version is covered by an issuer-signed revoke.
    /// No older version revives in its place: revocation is terminal
    /// for the versions it covers, and a superseded lower version was
    /// never live once a higher version existed.
    Revoked {
        /// The highest (revoked) version of the authorisation.
        authorisation: RateAuthorisation,
        /// The first revoked version, from the covering revoke.
        revoked_version_from: u64,
        /// When the covering revocation takes effect (unix seconds).
        effective_at: u64,
    },
}

// Every field in RateAuthorisation is infallibly serializable by serde_json.
#[allow(clippy::expect_used, clippy::panic)]
fn canonical_authorisation_body_bytes(body: &RateAuthorisation) -> Vec<u8> {
    body.body()
        .expect("RateAuthorisation fields are always JSON-serializable")
}

/// Folds one authorisation's state from its signed objects alone.
///
/// `authorisations` pairs each authorisation event's verified author
/// with the body decoded from it; `revokes` does the same for revoke
/// events. The caller obtains authors from decoded events
/// ([`author_id`]) — [`chain::decode`] has already verified every
/// signature before this function sees an object.
///
/// Rules: bodies for other authorisation ids are ignored. Version
/// selection is bound to `expected_issuer`: an `authorisation_id`
/// alone does not establish ownership, so only objects whose event
/// author is the expected issuer are considered — a foreign signer
/// reusing the id with a higher version cannot hijack the fold, and
/// a revoke signed by anyone other than the expected issuer is
/// ignored. Among the expected issuer's valid versions the highest
/// is the candidate: if an issuer-signed revoke covers it
/// (`revoked_version_from <=` highest version) the state is
/// [`AuthorisationState::Revoked`] with the *earliest* effective
/// covering revocation (ties break to the smallest
/// `revoked_version_from`, deterministically); otherwise
/// [`AuthorisationState::Live`]. If valid bodies tie at the highest
/// version, the lexicographically greatest canonical body bytes win,
/// independent of input order. Returns `None` when the expected issuer
/// has no valid version of the authorisation.
#[must_use]
pub fn fold_authorisation(
    authorisation_id: u128,
    expected_issuer: &IssuerId,
    authorisations: &[(IssuerId, RateAuthorisation)],
    revokes: &[(IssuerId, RateAuthorisationRevoke)],
) -> Option<AuthorisationState> {
    let live = authorisations
        .iter()
        .filter(|(author, _)| author == expected_issuer)
        .filter(|(_, body)| body.authorisation_id == authorisation_id)
        .filter(|(author, body)| body.validate(author).is_ok())
        .max_by(|(_, left), (_, right)| {
            left.version.cmp(&right.version).then_with(|| {
                canonical_authorisation_body_bytes(left)
                    .cmp(&canonical_authorisation_body_bytes(right))
            })
        })?;
    let covering = revokes
        .iter()
        .filter(|(author, _)| author == expected_issuer)
        .filter(|(_, body)| body.authorisation_id == authorisation_id)
        .filter(|(_, body)| body.revoked_version_from <= live.1.version)
        .min_by_key(|(_, body)| (body.effective_at, body.revoked_version_from));
    match covering {
        Some((_, revoke)) => Some(AuthorisationState::Revoked {
            authorisation: live.1.clone(),
            revoked_version_from: revoke.revoked_version_from,
            effective_at: revoke.effective_at,
        }),
        None => Some(AuthorisationState::Live(live.1.clone())),
    }
}

/// Signs a rate authorisation as a `currency.rate_authorisation` event.
///
/// The authorisation is validated against the signing key's issuer
/// before anything is signed (#6422): a body the fold would always
/// ignore — one naming another issuer, a zero rate denominator, and
/// the rest of [`RateAuthorisation::validate`]'s rules — is refused
/// here instead of signing successfully and being dead on arrival.
///
/// # Errors
///
/// Returns a validation error if the authorisation fails
/// [`RateAuthorisation::validate`] for the signing key's issuer, a
/// chain error if the extension or backlink is invalid, or a JSON
/// error if the authorisation cannot be serialized.
pub fn sign_authorisation(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    authorisation: &RateAuthorisation,
    after: Vec<Hash>,
) -> Result<Event, SignError> {
    authorisation.validate(&issuer_id(key))?;
    let body = authorisation.body()?;
    Ok(chain::sign(
        key,
        seq_num,
        backlink,
        Some(&body),
        ChainExt {
            kind: RATE_AUTHORISATION_KIND.to_owned(),
            group: None,
            after,
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,

            chat: None,
            anchor: None,
            thread: None,
        },
    )?)
}

/// Signs a revocation as a `currency.rate_authorisation_revoke` event.
///
/// # Errors
///
/// As [`sign_authorisation`].
pub fn sign_revoke(
    key: &SigningKey,
    seq_num: SeqNum,
    backlink: Option<Hash>,
    revoke: &RateAuthorisationRevoke,
    after: Vec<Hash>,
) -> Result<Event, SignError> {
    let body = revoke.body()?;
    Ok(chain::sign(
        key,
        seq_num,
        backlink,
        Some(&body),
        ChainExt {
            kind: RATE_AUTHORISATION_REVOKE_KIND.to_owned(),
            group: None,
            after,
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,

            chat: None,
            anchor: None,
            thread: None,
        },
    )?)
}

/// A signing failure: the object would not serialize, or the chain
/// refused the event.
#[derive(Debug)]
pub enum SignError {
    /// The object would not serialize to its canonical body.
    Json(serde_json::Error),
    /// The chain refused the event (extension or backlink rules).
    Chain(chain::ChainError),
    /// The authorisation failed validation for the signing issuer
    /// (#6422): signing it would produce an event the fold always
    /// ignores.
    Validate(ValidateError),
}

impl From<serde_json::Error> for SignError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

impl From<chain::ChainError> for SignError {
    fn from(err: chain::ChainError) -> Self {
        Self::Chain(err)
    }
}

impl From<ValidateError> for SignError {
    fn from(err: ValidateError) -> Self {
        Self::Validate(err)
    }
}

impl std::fmt::Display for SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(err) => write!(f, "currency object would not serialize: {err}"),
            Self::Chain(err) => write!(f, "chain refused the currency event: {err:?}"),
            Self::Validate(err) => write!(f, "authorisation failed validation: {err}"),
        }
    }
}

impl std::error::Error for SignError {}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn lp_key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn other_key() -> SigningKey {
        SigningKey::from_bytes(&[9; 32])
    }

    /// The #2290 worked example, forward direction: LP offers
    /// ABC→123 at 0.8123 (8123/10000).
    fn forward() -> RateAuthorisation {
        RateAuthorisation {
            authorisation_id: 7,
            version: 1,
            issuer_id: issuer_id(&lp_key()),
            source_ledger: "ABC".to_owned(),
            dest_ledger: "123".to_owned(),
            rate_num: 8123,
            rate_den: 10_000,
            min_amount: 1,
            max_amount: 10_000,
            total_cap: 1_000_000,
            authorised_callers: AuthorisedCallers::Any,
            not_before: 0,
            expires_at: 4_102_444_800,
            reversal_window_secs: None,
            fee_bps: None,
        }
    }

    /// The #2290 worked example, reverse direction: a separate object
    /// by the ABC-side LP, 123→ABC at 1.20 (120/100).
    fn reverse() -> RateAuthorisation {
        RateAuthorisation {
            authorisation_id: 8,
            version: 1,
            issuer_id: issuer_id(&other_key()),
            source_ledger: "123".to_owned(),
            dest_ledger: "ABC".to_owned(),
            rate_num: 120,
            rate_den: 100,
            min_amount: 1,
            max_amount: 10_000,
            total_cap: 500_000,
            authorised_callers: AuthorisedCallers::Any,
            not_before: 0,
            expires_at: 4_102_444_800,
            reversal_window_secs: Some(3600),
            fee_bps: Some(25),
        }
    }

    /// #8794: a signed body with a repeated key is refused by name, and a
    /// full-width id still decodes.
    #[test]
    fn bodies_with_a_repeated_key_are_refused_by_name() {
        let mut wide = forward();
        wide.authorisation_id = u128::MAX;
        let body = wide.body().unwrap();
        assert_eq!(RateAuthorisation::from_body(&body).unwrap(), wide);
        let mut repeated = br#"{"rate_num":1,"#.to_vec();
        repeated.extend_from_slice(&body[1..]);
        let error = RateAuthorisation::from_body(&repeated).unwrap_err();
        assert!(error.to_string().contains(r#""rate_num""#), "{error}");

        let revoke = RateAuthorisationRevoke {
            authorisation_id: u128::MAX,
            revoked_version_from: 1,
            effective_at: 0,
            reason: None,
        };
        let body = revoke.body().unwrap();
        assert_eq!(RateAuthorisationRevoke::from_body(&body).unwrap(), revoke);
        let mut repeated = br#"{"effective_at":5,"#.to_vec();
        repeated.extend_from_slice(&body[1..]);
        let error = RateAuthorisationRevoke::from_body(&repeated).unwrap_err();
        assert!(error.to_string().contains(r#""effective_at""#), "{error}");
    }

    #[test]
    fn golden_forward_rate_applies_floor() {
        let auth = forward();
        // 100 ABC at 0.8123 yields floor(100 · 8123 / 10000) = 81
        // whole dest units before scale normalisation (#2290 record).
        assert_eq!(auth.apply_rate(100), Some(81));
        assert_eq!(auth.apply_rate(10_000), Some(8123));
    }

    #[test]
    fn test_rejects_minimum_above_maximum_amount() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.min_amount = auth.max_amount + 1;
        assert_eq!(
            auth.validate(&author),
            Err(ValidateError::MinAmountExceedsMaxAmount)
        );
    }

    #[test]
    fn test_rejects_expiry_at_or_before_not_before() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.not_before = 2_000;
        for expires_at in [2_000, 1_999] {
            auth.expires_at = expires_at;
            assert_eq!(
                auth.validate(&author),
                Err(ValidateError::InvalidTimeWindow)
            );
        }
    }

    #[test]
    fn test_rejects_fee_above_ten_thousand_basis_points() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.fee_bps = Some(10_001);
        assert_eq!(auth.validate(&author), Err(ValidateError::FeeBpsTooHigh));
    }

    #[test]
    fn test_rejects_empty_source_ledger() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.source_ledger.clear();
        assert_eq!(
            auth.validate(&author),
            Err(ValidateError::EmptySourceLedger)
        );
    }

    #[test]
    fn test_rejects_empty_destination_ledger() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.dest_ledger.clear();
        assert_eq!(
            auth.validate(&author),
            Err(ValidateError::EmptyDestinationLedger)
        );
    }

    #[test]
    fn test_rejects_equal_source_and_destination_ledgers() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.dest_ledger = auth.source_ledger.clone();
        assert_eq!(
            auth.validate(&author),
            Err(ValidateError::SameSourceAndDestinationLedger)
        );
    }

    #[test]
    fn test_rejects_zero_rate_numerator() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.rate_num = 0;
        assert_eq!(
            auth.validate(&author),
            Err(ValidateError::ZeroRateNumerator)
        );
    }

    #[test]
    fn test_rejects_zero_total_cap() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.total_cap = 0;
        assert_eq!(auth.validate(&author), Err(ValidateError::ZeroTotalCap));
    }

    #[test]
    fn test_rejects_empty_caller_allowlist() {
        let author = issuer_id(&lp_key());
        let mut auth = forward();
        auth.authorised_callers = AuthorisedCallers::Allowlist(vec![]);
        assert_eq!(auth.validate(&author), Err(ValidateError::EmptyAllowlist));
    }

    #[test]
    fn test_fold_ignores_invalid_higher_version_and_keeps_prior_valid_body() {
        let author = issuer_id(&lp_key());
        let valid = forward();
        let mut invalid = valid.clone();
        invalid.version = 2;
        invalid.min_amount = invalid.max_amount + 1;

        assert_eq!(
            fold_authorisation(
                7,
                &author,
                &[(author, valid.clone()), (author, invalid)],
                &[]
            ),
            Some(AuthorisationState::Live(valid))
        );
    }

    #[test]
    fn golden_reverse_is_a_separate_object() {
        let fwd = forward();
        let rev = reverse();
        assert_eq!(rev.apply_rate(100), Some(120));
        // Neither object implies the other: folding one id never sees
        // the other direction's object.
        let objects = [
            (issuer_id(&lp_key()), fwd.clone()),
            (issuer_id(&other_key()), rev.clone()),
        ];
        assert_eq!(
            fold_authorisation(7, &issuer_id(&lp_key()), &objects, &[]),
            Some(AuthorisationState::Live(fwd))
        );
        assert_eq!(
            fold_authorisation(8, &issuer_id(&other_key()), &objects, &[]),
            Some(AuthorisationState::Live(rev))
        );
    }

    #[test]
    fn body_naming_another_issuer_is_invalid() {
        let auth = forward();
        let stranger = issuer_id(&other_key());
        assert_eq!(auth.validate(&stranger), Err(ValidateError::IssuerMismatch));
        // And the fold ignores a mismatched body entirely.
        assert_eq!(
            fold_authorisation(7, &issuer_id(&lp_key()), &[(stranger, auth)], &[]),
            None
        );
    }

    #[test]
    fn superseded_version_does_not_fold_as_live() {
        let v1 = forward();
        let mut v2 = v1.clone();
        v2.version = 2;
        v2.rate_num = 8000;
        let author = issuer_id(&lp_key());
        let objects = [(author, v1), (author, v2.clone())];
        assert_eq!(
            fold_authorisation(7, &author, &objects, &[]),
            Some(AuthorisationState::Live(v2))
        );
    }

    #[test]
    fn same_version_authorisation_tie_break_is_input_order_independent() {
        let author = issuer_id(&lp_key());
        let mut rate_8000 = forward();
        rate_8000.rate_num = 8000;
        let mut rate_9000 = rate_8000.clone();
        rate_9000.rate_num = 9000;

        // The canonical signed body is the tie-break key. For these two
        // valid bodies, the lexicographically greater bytes select 9000.
        assert!(matches!(
            (rate_8000.body(), rate_9000.body()),
            (Ok(lower), Ok(greater)) if lower < greater
        ));

        let forward_order = [(author, rate_8000.clone()), (author, rate_9000.clone())];
        let reverse_order = [(author, rate_9000.clone()), (author, rate_8000)];
        let expected = Some(AuthorisationState::Live(rate_9000));
        assert_eq!(
            fold_authorisation(7, &author, &forward_order, &[]),
            expected
        );
        assert_eq!(
            fold_authorisation(7, &author, &reverse_order, &[]),
            expected
        );
    }

    #[test]
    fn revoked_authorisation_folds_as_revoked() {
        let v1 = forward();
        let mut v2 = v1.clone();
        v2.version = 2;
        let author = issuer_id(&lp_key());
        let objects = [(author, v1), (author, v2.clone())];
        let revoke = RateAuthorisationRevoke {
            authorisation_id: 7,
            revoked_version_from: 2,
            effective_at: 1_700_000_000,
            reason: None,
        };
        assert_eq!(
            fold_authorisation(7, &author, &objects, &[(author, revoke)]),
            Some(AuthorisationState::Revoked {
                authorisation: v2,
                revoked_version_from: 2,
                effective_at: 1_700_000_000,
            })
        );
    }

    #[test]
    fn revoke_from_a_stranger_does_not_revoke() {
        let auth = forward();
        let revoke = RateAuthorisationRevoke {
            authorisation_id: 7,
            revoked_version_from: 1,
            effective_at: 1_700_000_000,
            reason: None,
        };
        assert_eq!(
            fold_authorisation(
                7,
                &issuer_id(&lp_key()),
                &[(issuer_id(&lp_key()), auth.clone())],
                &[(issuer_id(&other_key()), revoke)],
            ),
            Some(AuthorisationState::Live(auth))
        );
    }

    #[test]
    fn foreign_signer_cannot_hijack_authorisation_id() {
        // Codex P1 on PR #3888: a foreign signer reuses the
        // authorisation id with their own issuer and a higher
        // version. Folding for the expected (original) issuer must
        // ignore it entirely.
        let v1 = forward();
        let lp = issuer_id(&lp_key());
        let attacker = issuer_id(&other_key());
        let mut hijack = v1.clone();
        hijack.version = 99;
        hijack.issuer_id = attacker;
        hijack.rate_num = 1;
        let objects = [(lp, v1.clone()), (attacker, hijack.clone())];
        assert_eq!(
            fold_authorisation(7, &lp, &objects, &[]),
            Some(AuthorisationState::Live(v1))
        );
        // Under the attacker's own issuer scope the object is theirs
        // alone; it never displaces the LP's authorisation.
        assert_eq!(
            fold_authorisation(7, &attacker, &objects, &[]),
            Some(AuthorisationState::Live(hijack))
        );
    }

    #[test]
    fn earliest_effective_covering_revoke_wins() {
        // Codex P2 on PR #3888: revokes from version 2 effective at
        // t=100 and from version 1 effective at t=200 both cover
        // version 2; the folded state must carry the earliest
        // effective revocation (t=100), not the smallest
        // revoked_version_from.
        let v1 = forward();
        let mut v2 = v1.clone();
        v2.version = 2;
        let author = issuer_id(&lp_key());
        let objects = [(author, v1), (author, v2.clone())];
        let revokes = [
            (
                author,
                RateAuthorisationRevoke {
                    authorisation_id: 7,
                    revoked_version_from: 1,
                    effective_at: 200,
                    reason: None,
                },
            ),
            (
                author,
                RateAuthorisationRevoke {
                    authorisation_id: 7,
                    revoked_version_from: 2,
                    effective_at: 100,
                    reason: None,
                },
            ),
        ];
        assert_eq!(
            fold_authorisation(7, &author, &objects, &revokes),
            Some(AuthorisationState::Revoked {
                authorisation: v2,
                revoked_version_from: 2,
                effective_at: 100,
            })
        );
    }

    #[test]
    fn sign_authorisation_refuses_an_authorisation_for_another_issuer() {
        // Oracle: #6422 — the fold ignores any authorisation whose
        // body names an issuer other than the event author, so
        // signing one with a different key must refuse at sign time
        // instead of succeeding silently.
        let auth = forward();
        let error = sign_authorisation(&other_key(), 0, None, &auth, vec![])
            .expect_err("an authorisation naming another issuer must not sign");
        assert!(
            matches!(error, SignError::Validate(ValidateError::IssuerMismatch)),
            "expected SignError::Validate(IssuerMismatch), got {error:?}"
        );
    }

    #[test]
    fn sign_authorisation_refuses_a_zero_rate_denominator() {
        // Oracle: #6422 — a rate_den of 0 is dead on arrival in the
        // fold (validate's ZeroRateDenominator); signing must refuse.
        let mut auth = forward();
        auth.rate_den = 0;
        let error = sign_authorisation(&lp_key(), 0, None, &auth, vec![])
            .expect_err("a zero rate denominator must not sign");
        assert!(
            matches!(
                error,
                SignError::Validate(ValidateError::ZeroRateDenominator)
            ),
            "expected SignError::Validate(ZeroRateDenominator), got {error:?}"
        );
    }

    #[test]
    fn signed_events_round_trip_through_the_fold() {
        let key = lp_key();
        let auth = forward();
        let event = sign_authorisation(&key, 0, None, &auth, vec![]).expect("sign authorisation");
        let decoded = chain::decode(&event.bytes).expect("decode authorisation");
        assert_eq!(author_id(&decoded), issuer_id(&key));
        let body =
            RateAuthorisation::from_body(&auth.body().expect("body bytes")).expect("decode body");
        assert_eq!(
            fold_authorisation(7, &issuer_id(&key), &[(author_id(&decoded), body)], &[]),
            Some(AuthorisationState::Live(auth))
        );
    }

    fn callers_strategy() -> impl Strategy<Value = AuthorisedCallers> {
        prop_oneof![
            Just(AuthorisedCallers::Any),
            any::<[u8; 32]>().prop_map(AuthorisedCallers::Single),
            proptest::collection::vec(any::<[u8; 32]>(), 0..3)
                .prop_map(AuthorisedCallers::Allowlist),
        ]
    }

    /// Small domains so every `validate` rule is hit both ways.
    fn ledger_strategy() -> impl Strategy<Value = String> {
        proptest::sample::select(vec!["", "ABC", "123", "XYZ"]).prop_map(str::to_owned)
    }

    fn rate_part_strategy() -> impl Strategy<Value = u128> {
        prop_oneof![0u128..3, any::<u128>()]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// #6487: whatever `sign_authorisation` signs, the receipt side
        /// accepts. The event decodes as a `currency.rate_authorisation`
        /// event by the signer that commits to the body, the body decodes
        /// back unchanged and names its author, and the fold reports it
        /// live. Every refusal is the `validate` rule the fold applies.
        #[test]
        fn signed_authorisations_are_authorisations_the_fold_accepts(
            seed in any::<[u8; 32]>(),
            other_seed in any::<[u8; 32]>(),
            names_signer in any::<bool>(),
            authorisation_id in any::<u128>(),
            version in any::<u64>(),
            source_ledger in ledger_strategy(),
            dest_ledger in ledger_strategy(),
            rate_num in rate_part_strategy(),
            rate_den in rate_part_strategy(),
            min_amount in 0u128..4,
            max_amount in 0u128..4,
            total_cap in 0u128..3,
            authorised_callers in callers_strategy(),
            not_before in 0u64..4,
            expires_at in 0u64..4,
            reversal_window_secs in proptest::option::of(any::<u64>()),
            fee_bps in proptest::option::of(9_998u32..10_003),
        ) {
            let key = SigningKey::from_bytes(&seed);
            let issuer = if names_signer {
                issuer_id(&key)
            } else {
                issuer_id(&SigningKey::from_bytes(&other_seed))
            };
            let auth = RateAuthorisation {
                authorisation_id,
                version,
                issuer_id: issuer,
                source_ledger,
                dest_ledger,
                rate_num,
                rate_den,
                min_amount,
                max_amount,
                total_cap,
                authorised_callers,
                not_before,
                expires_at,
                reversal_window_secs,
                fee_bps,
            };
            let expected = auth.validate(&issuer_id(&key));
            match sign_authorisation(&key, 0, None, &auth, vec![]) {
                Ok(event) => {
                    prop_assert_eq!(expected, Ok(()), "signed a body validate refuses");
                    let decoded = chain::decode(&event.bytes)
                        .map_err(|err| TestCaseError::fail(format!("decode: {err:?}")))?;
                    prop_assert_eq!(
                        decoded.header.extensions.kind.as_str(),
                        RATE_AUTHORISATION_KIND
                    );
                    let body = auth
                        .body()
                        .map_err(|err| TestCaseError::fail(format!("body: {err}")))?;
                    prop_assert_eq!(decoded.header.payload_hash, Some(Hash::digest(&body)));
                    let received = RateAuthorisation::from_body(&body)
                        .map_err(|err| TestCaseError::fail(format!("from_body: {err}")))?;
                    prop_assert_eq!(&received, &auth);
                    prop_assert_eq!(author_id(&decoded), received.issuer_id);
                    prop_assert_eq!(
                        fold_authorisation(
                            authorisation_id,
                            &issuer_id(&key),
                            &[(author_id(&decoded), received)],
                            &[],
                        ),
                        Some(AuthorisationState::Live(auth))
                    );
                }
                Err(SignError::Validate(error)) => {
                    prop_assert_eq!(expected, Err(error));
                }
                Err(other) => {
                    return Err(TestCaseError::fail(format!("unexpected sign error {other:?}")));
                }
            }
        }
    }
}
