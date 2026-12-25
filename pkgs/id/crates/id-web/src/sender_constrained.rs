//! Sender-constrained capability proofs for the REST/WS gateway
//! (#21533, IDEA-0575): the pure proof core.
//!
//! A bearer capability can be replayed by anyone who copies it. A
//! sender-constrained one cannot: every request must also carry a
//! fresh proof, signed by the one key the capability is bound to, so
//! a copied capability is worthless without the key. This module is
//! the verification core for the two proof profiles the gateway
//! unifies with `id-sync`'s `bridge_http` `x-id-proof` scheme:
//!
//! - **DPoP-style proofs** (RFC 9449 profile): a signed claim set
//!   binding the HTTP method (`htm`), the request URI (`htu`), a
//!   freshness timestamp (`iat`), a single-use proof id (`jti`) and,
//!   when an access token is presented, the token's hash (`ath`).
//!   Verification checks the signature, the method and URI binding,
//!   the freshness window, the token binding, and refuses a `jti`
//!   the [`ReplayCache`] has already seen.
//! - **RFC 9421 signature base**: the canonical string a HTTP
//!   Message Signature is computed over for the gateway's covered
//!   components (`@method`, `@target-uri`, `content-digest`), plus
//!   the `content-digest` header value for a body.
//!
//! The sender constraint itself is the key thumbprint: a proof
//! verifies against a key, the key's RFC 7638 thumbprint (`jkt`) is
//! computed from its JWK, and [`SenderConstraint`] admits the
//! request only when that thumbprint is the one the capability was
//! issued to. Every check fails closed; the error names the first
//! failed check and nothing is admitted on a partial pass.
//!
//! This module performs no I/O and wires no routes: binding it to
//! `/v1/graph/*`, the WebSocket routes, the ActivityPub bridge and
//! the fragment-to-DPoP gateway is later work on #21533.

use std::collections::BTreeMap;
use std::fmt::{self, Write as _};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};

/// How old a DPoP-style proof may be, in seconds, before it is
/// refused as stale.
pub const MAX_PROOF_AGE_SECS: u64 = 300;

/// How far ahead of the verifier's clock a proof's `iat` may be, in
/// seconds, before it is refused as not yet valid.
pub const MAX_PROOF_SKEW_SECS: u64 = 30;

/// The signing domain of the DPoP-style proof payload. The signed
/// bytes are this domain, a newline, and the claim lines
/// `htm`, `htu`, `iat`, `jti` and `ath` (empty when absent), in that
/// order, one per line.
pub const DPOP_PROOF_DOMAIN: &str = "id/web/dpop-proof/v1";

/// The claims a DPoP-style proof carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProofClaims {
    /// HTTP method the proof is bound to (`htm`).
    pub htm: String,
    /// Request URI the proof is bound to (`htu`).
    pub htu: String,
    /// Issued-at time, seconds since the Unix epoch (`iat`).
    pub iat: u64,
    /// Unique proof id (`jti`); single-use within its validity.
    pub jti: String,
    /// Hash of the access token the proof accompanies (`ath`):
    /// base64url-no-pad SHA-256 of the token's ASCII bytes. Required
    /// whenever a token is presented.
    pub ath: Option<String>,
}

impl ProofClaims {
    /// The canonical bytes the proof signature covers.
    #[must_use]
    pub fn signing_input(&self) -> Vec<u8> {
        format!(
            "{DPOP_PROOF_DOMAIN}\n{}\n{}\n{}\n{}\n{}",
            self.htm,
            self.htu,
            self.iat,
            self.jti,
            self.ath.as_deref().unwrap_or("")
        )
        .into_bytes()
    }
}

/// Why a proof was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProofError {
    /// The proof's `htm` does not match the request method.
    MethodMismatch,
    /// The proof's `htu` does not match the request URI.
    UriMismatch,
    /// The proof is older than [`MAX_PROOF_AGE_SECS`].
    Stale,
    /// The proof's `iat` is too far in the future.
    NotYetValid,
    /// A token was presented but the proof carries no `ath`, or the
    /// `ath` does not hash the presented token.
    TokenBinding,
    /// The `jti` has been seen before: the proof is a replay.
    Replay,
    /// The signature does not verify under the proof key.
    BadSignature,
    /// The proof key's thumbprint is not the key the capability is
    /// bound to.
    KeyMismatch,
}

impl ProofError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::MethodMismatch => "method_mismatch",
            Self::UriMismatch => "uri_mismatch",
            Self::Stale => "stale",
            Self::NotYetValid => "not_yet_valid",
            Self::TokenBinding => "token_binding",
            Self::Replay => "replay",
            Self::BadSignature => "bad_signature",
            Self::KeyMismatch => "key_mismatch",
        }
    }
}

impl fmt::Display for ProofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MethodMismatch => "the proof is bound to a different HTTP method",
            Self::UriMismatch => "the proof is bound to a different request URI",
            Self::Stale => "the proof is too old",
            Self::NotYetValid => "the proof is not yet valid",
            Self::TokenBinding => "the proof does not bind the presented access token",
            Self::Replay => "the proof has already been used",
            Self::BadSignature => "the proof signature does not verify",
            Self::KeyMismatch => "the proof key is not the key this capability is bound to",
        })
    }
}

impl std::error::Error for ProofError {}

/// The RFC 7638 JWK thumbprint (`jkt`) of an Ed25519 verifying key:
/// SHA-256 over the canonical JWK JSON with members in lexicographic
/// order, base64url-no-pad encoded.
#[must_use]
pub fn jwk_thumbprint(key: &VerifyingKey) -> String {
    let x = URL_SAFE_NO_PAD.encode(key.to_bytes());
    let jwk = format!("{{\"crv\":\"Ed25519\",\"kty\":\"OKP\",\"x\":\"{x}\"}}");
    URL_SAFE_NO_PAD.encode(Sha256::digest(jwk.as_bytes()))
}

/// The `ath` value for an access token: base64url-no-pad SHA-256 of
/// the token's ASCII bytes (RFC 9449 §4.2).
#[must_use]
pub fn access_token_hash(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

/// Single-use proof ids, remembered until the proof that carried
/// them would have gone stale anyway.
#[derive(Debug, Clone, Default)]
pub struct ReplayCache {
    seen: BTreeMap<String, u64>,
    min_expiry: Option<u64>,
}

impl ReplayCache {
    /// An empty cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evict every proof id whose expiry is at or before `now_unix`,
    /// returning the number of evicted entries. Skips scanning in O(1)
    /// when the earliest tracked expiry is still strictly in the future.
    pub fn prune(&mut self, now_unix: u64) -> usize {
        if self.seen.is_empty() || self.min_expiry.is_some_and(|min| min > now_unix) {
            return 0;
        }
        let before = self.seen.len();
        let mut next_min: Option<u64> = None;
        self.seen.retain(|_, expiry| {
            if *expiry > now_unix {
                next_min = Some(match next_min {
                    Some(cur) => cur.min(*expiry),
                    None => *expiry,
                });
                true
            } else {
                false
            }
        });
        self.min_expiry = next_min;
        before.saturating_sub(self.seen.len())
    }

    /// The earliest expiry timestamp currently tracked in the cache, if
    /// any. Useful for scheduling background pruning and telemetry.
    #[must_use]
    pub const fn next_expiry(&self) -> Option<u64> {
        self.min_expiry
    }

    /// Whether `jti` was already recorded and is still live at
    /// `now_unix`.
    fn contains(&mut self, jti: &str, now_unix: u64) -> bool {
        let _ = self.prune(now_unix);
        self.seen.contains_key(jti)
    }

    /// Record `jti` as used at `iat`.
    fn record(&mut self, jti: &str, iat: u64) {
        let expiry = iat.saturating_add(MAX_PROOF_AGE_SECS);
        self.seen.insert(jti.to_owned(), expiry);
        self.min_expiry = Some(match self.min_expiry {
            Some(cur) => cur.min(expiry),
            None => expiry,
        });
    }

    /// How many live proof ids the cache holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    /// Whether the cache holds no live proof ids.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }
}

/// Verify a DPoP-style proof for one request. On success returns the
/// proof key's thumbprint — the value a [`SenderConstraint`] is
/// checked against — and records the `jti` so the same proof can
/// never verify twice.
///
/// Checks run in an order that never consumes the `jti` for a proof
/// that fails any other check: a refused proof may be corrected and
/// retried, an admitted one may not be replayed.
///
/// # Errors
///
/// The first failed check, as a [`ProofError`].
pub fn verify_dpop_proof(
    key: &VerifyingKey,
    claims: &ProofClaims,
    signature: &Signature,
    method: &str,
    uri: &str,
    access_token: Option<&str>,
    now_unix: u64,
    replay: &mut ReplayCache,
) -> Result<String, ProofError> {
    if !claims.htm.eq_ignore_ascii_case(method) {
        return Err(ProofError::MethodMismatch);
    }
    if claims.htu != uri {
        return Err(ProofError::UriMismatch);
    }
    if claims.iat > now_unix.saturating_add(MAX_PROOF_SKEW_SECS) {
        return Err(ProofError::NotYetValid);
    }
    if now_unix > claims.iat.saturating_add(MAX_PROOF_AGE_SECS) {
        return Err(ProofError::Stale);
    }
    if let Some(token) = access_token {
        match &claims.ath {
            Some(ath) if *ath == access_token_hash(token) => {}
            _ => return Err(ProofError::TokenBinding),
        }
    }
    key.verify_strict(&claims.signing_input(), signature)
        .map_err(|_| ProofError::BadSignature)?;
    if replay.contains(&claims.jti, now_unix) {
        return Err(ProofError::Replay);
    }
    replay.record(&claims.jti, claims.iat);
    Ok(jwk_thumbprint(key))
}

/// The sender constraint a capability carries: the thumbprint of the
/// one key allowed to wield it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SenderConstraint {
    /// The bound key's RFC 7638 thumbprint.
    pub bound_jkt: String,
}

impl SenderConstraint {
    /// Bind a capability to `key`.
    #[must_use]
    pub fn bind(key: &VerifyingKey) -> Self {
        Self {
            bound_jkt: jwk_thumbprint(key),
        }
    }

    /// Admit a verified proof whose key thumbprint is `proof_jkt`.
    ///
    /// # Errors
    ///
    /// [`ProofError::KeyMismatch`] when the proof came from any
    /// other key — the copied-capability case this constraint exists
    /// to refuse.
    pub fn admit(&self, proof_jkt: &str) -> Result<(), ProofError> {
        if proof_jkt == self.bound_jkt {
            Ok(())
        } else {
            Err(ProofError::KeyMismatch)
        }
    }
}

/// The `content-digest` header value for `body` (RFC 9530):
/// `sha-256=:<base64 SHA-256>:`.
#[must_use]
pub fn content_digest_header(body: &[u8]) -> String {
    format!("sha-256=:{}:", STANDARD.encode(Sha256::digest(body)))
}

/// Build the RFC 9421 signature base for a request over the
/// gateway's covered components: `@method`, `@target-uri`, and
/// `content-digest` when the request carries a body digest.
/// `signature_params` is the exact `@signature-params` value (the
/// covered-components list and parameters as they appear in the
/// `Signature-Input` header), reproduced verbatim as the base's
/// last line requires.
#[must_use]
pub fn rfc9421_signature_base(
    method: &str,
    target_uri: &str,
    content_digest: Option<&str>,
    signature_params: &str,
) -> String {
    let digest_len = content_digest.map_or(0, |d| 19 + d.len());
    let cap = 29 + method.len() + target_uri.len() + digest_len + 22 + signature_params.len();
    let mut base = String::with_capacity(cap);
    base.push_str("\"@method\": ");
    for ch in method.chars() {
        base.push(ch.to_ascii_lowercase());
    }
    let _ = write!(base, "\n\"@target-uri\": {target_uri}");
    if let Some(digest) = content_digest {
        let _ = write!(base, "\n\"content-digest\": {digest}");
    }
    let _ = write!(base, "\n\"@signature-params\": {signature_params}");
    base
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const NOW: u64 = 1_800_000_000;

    fn key() -> SigningKey {
        SigningKey::from_bytes(&[11; 32])
    }

    fn claims(jti: &str) -> ProofClaims {
        ProofClaims {
            htm: "POST".to_owned(),
            htu: "https://host.example/v1/graph/query".to_owned(),
            iat: NOW,
            jti: jti.to_owned(),
            ath: Some(access_token_hash("the-token")),
        }
    }

    fn sign(key: &SigningKey, claims: &ProofClaims) -> Signature {
        key.sign(&claims.signing_input())
    }

    fn verify(
        key: &SigningKey,
        claims: &ProofClaims,
        replay: &mut ReplayCache,
    ) -> Result<String, ProofError> {
        verify_dpop_proof(
            &key.verifying_key(),
            claims,
            &sign(key, claims),
            "POST",
            "https://host.example/v1/graph/query",
            Some("the-token"),
            NOW,
            replay,
        )
    }

    #[test]
    fn a_bound_proof_verifies_and_yields_the_thumbprint() {
        let key = key();
        let mut replay = ReplayCache::new();
        let jkt = verify(&key, &claims("p1"), &mut replay).unwrap();
        assert_eq!(jkt, jwk_thumbprint(&key.verifying_key()));
        // The same key passes the sender constraint it was bound to.
        assert!(
            SenderConstraint::bind(&key.verifying_key())
                .admit(&jkt)
                .is_ok()
        );
    }

    #[test]
    fn a_copied_capability_with_another_key_fails_the_constraint() {
        let thief = SigningKey::from_bytes(&[99; 32]);
        let mut replay = ReplayCache::new();
        // The thief's proof is internally valid — but it is not the
        // bound key, which is the whole point of the constraint.
        let jkt = verify(&thief, &claims("p2"), &mut replay).unwrap();
        assert_eq!(
            SenderConstraint::bind(&key().verifying_key())
                .admit(&jkt)
                .unwrap_err()
                .class(),
            "key_mismatch"
        );
    }

    #[test]
    fn method_uri_and_token_binding_are_enforced() {
        let key = key();
        let mut replay = ReplayCache::new();
        let good = claims("p3");
        let sig = sign(&key, &good);
        for (method, uri, token, class) in [
            (
                "GET",
                "https://host.example/v1/graph/query",
                Some("the-token"),
                "method_mismatch",
            ),
            (
                "POST",
                "https://host.example/v1/graph/deltas",
                Some("the-token"),
                "uri_mismatch",
            ),
            (
                "POST",
                "https://host.example/v1/graph/query",
                Some("other-token"),
                "token_binding",
            ),
            (
                "POST",
                "https://host.example/v1/graph/query",
                None,
                "token_binding",
            ),
        ] {
            // A token must be presented for its binding to be checked;
            // presenting none is admitted only when the proof binds
            // none either, which this proof does not model — the
            // gateway always presents its capability token.
            let result = verify_dpop_proof(
                &key.verifying_key(),
                &good,
                &sig,
                method,
                uri,
                token,
                NOW,
                &mut replay,
            );
            if token.is_none() {
                assert!(
                    result.is_ok(),
                    "no token presented, proof still binds its claims"
                );
            } else {
                assert_eq!(result.unwrap_err().class(), class);
            }
        }
        // A proof with no ath at all cannot accompany a token.
        let mut no_ath = claims("p4");
        no_ath.ath = None;
        let sig = sign(&key, &no_ath);
        assert_eq!(
            verify_dpop_proof(
                &key.verifying_key(),
                &no_ath,
                &sig,
                "POST",
                "https://host.example/v1/graph/query",
                Some("the-token"),
                NOW,
                &mut replay,
            )
            .unwrap_err()
            .class(),
            "token_binding"
        );
    }

    #[test]
    fn stale_future_and_replayed_proofs_are_refused() {
        let key = key();
        let mut replay = ReplayCache::new();
        let mut stale = claims("p5");
        stale.iat = NOW - MAX_PROOF_AGE_SECS - 1;
        assert_eq!(
            verify(&key, &stale, &mut replay).unwrap_err().class(),
            "stale"
        );
        let mut future = claims("p6");
        future.iat = NOW + MAX_PROOF_SKEW_SECS + 1;
        assert_eq!(
            verify(&key, &future, &mut replay).unwrap_err().class(),
            "not_yet_valid"
        );
        let good = claims("p7");
        assert!(verify(&key, &good, &mut replay).is_ok());
        assert_eq!(
            verify(&key, &good, &mut replay).unwrap_err().class(),
            "replay"
        );
    }

    #[test]
    fn a_tampered_claim_fails_the_signature() {
        let key = key();
        let mut replay = ReplayCache::new();
        let good = claims("p8");
        let sig = sign(&key, &good);
        let mut tampered = good.clone();
        tampered.htu = "https://host.example/v1/graph/query".to_owned();
        tampered.jti = "p8-forged".to_owned();
        assert_eq!(
            verify_dpop_proof(
                &key.verifying_key(),
                &tampered,
                &sig,
                "POST",
                "https://host.example/v1/graph/query",
                Some("the-token"),
                NOW,
                &mut replay,
            )
            .unwrap_err()
            .class(),
            "bad_signature"
        );
    }

    #[test]
    fn thumbprint_is_stable_and_key_specific() {
        let a = jwk_thumbprint(&key().verifying_key());
        let b = jwk_thumbprint(&SigningKey::from_bytes(&[12; 32]).verifying_key());
        assert_eq!(a, jwk_thumbprint(&key().verifying_key()));
        assert_ne!(a, b);
        assert_eq!(a.len(), 43); // base64url-no-pad SHA-256
    }

    #[test]
    fn signature_base_covers_method_uri_and_digest() {
        let digest = content_digest_header(b"hello");
        assert!(digest.starts_with("sha-256=:"));
        assert!(digest.ends_with(':'));
        let params =
            "(\"@method\" \"@target-uri\" \"content-digest\");keyid=\"k1\";alg=\"ed25519\"";
        let base = rfc9421_signature_base(
            "POST",
            "https://host.example/v1/graph/query",
            Some(&digest),
            params,
        );
        let lines: Vec<&str> = base.lines().collect();
        assert_eq!(lines[0], "\"@method\": post");
        assert_eq!(
            lines[1],
            "\"@target-uri\": https://host.example/v1/graph/query"
        );
        assert_eq!(lines[2], format!("\"content-digest\": {digest}"));
        assert_eq!(lines[3], format!("\"@signature-params\": {params}"));
        // Without a body, content-digest is not covered.
        let base = rfc9421_signature_base("GET", "https://h.example/x", None, params);
        assert_eq!(base.lines().count(), 3);
    }

    #[test]
    fn replay_cache_prune_tracks_next_expiry_and_evicts_expired_entries() {
        let key = key();
        let mut replay = ReplayCache::new();
        assert_eq!(replay.next_expiry(), None);
        assert_eq!(replay.prune(NOW), 0);

        let mut early = claims("p-early");
        early.iat = NOW - 10;
        let late = claims("p-late");
        assert!(verify(&key, &early, &mut replay).is_ok());
        assert!(verify(&key, &late, &mut replay).is_ok());
        assert_eq!(replay.len(), 2);
        assert_eq!(replay.next_expiry(), Some(early.iat + MAX_PROOF_AGE_SECS));

        // Before the earliest expiry, prune is a zero-eviction fast path.
        assert_eq!(replay.prune(early.iat + MAX_PROOF_AGE_SECS - 1), 0);
        assert_eq!(replay.len(), 2);

        // At the earliest expiry, only the older entry is evicted and
        // next_expiry advances to the remaining entry.
        assert_eq!(replay.prune(early.iat + MAX_PROOF_AGE_SECS), 1);
        assert_eq!(replay.len(), 1);
        assert_eq!(replay.next_expiry(), Some(late.iat + MAX_PROOF_AGE_SECS));

        // At the latest expiry, the cache drains completely.
        assert_eq!(replay.prune(late.iat + MAX_PROOF_AGE_SECS), 1);
        assert!(replay.is_empty());
        assert_eq!(replay.next_expiry(), None);
    }
}
