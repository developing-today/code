//! Verification for the hosted Worker's short-lived world caller context.
//!
//! This verifies identity evidence; it does not authorize a world capability
//! or enable a transport. Callers must mint contexts only after authenticating
//! the bearer and resolving its active binding on the hosted Worker.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use sha2::Sha256;
use thiserror::Error;

/// The dedicated JWS type emitted by the hosted Worker's context signer.
pub const WORLD_CALLER_CONTEXT_TYPE: &str = "id-world-caller+jwt";

/// The fixed context lifetime emitted by the hosted Worker's signer.
pub const WORLD_CALLER_CONTEXT_LIFETIME_SECONDS: u64 = 30;

const MAX_TOKEN_BYTES: usize = 4096;
const MIN_SECRET_BYTES: usize = 32;
type HmacSha256 = Hmac<Sha256>;

/// A jurisdiction accepted by the hosted caller-context contract.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum WorldCallerJurisdiction {
    /// United States jurisdiction.
    Us,
    /// European Union jurisdiction.
    Eu,
    /// FedRAMP jurisdiction.
    Fedramp,
}

impl WorldCallerJurisdiction {
    /// Return the wire spelling used by the hosted Worker.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Us => "us",
            Self::Eu => "eu",
            Self::Fedramp => "fedramp",
        }
    }
}

/// Verified caller identity carried across the hosted service boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifiedWorldCaller {
    /// Stable 32-character lowercase hexadecimal binding id.
    pub binding_id: String,
    /// Authoritative jurisdiction resolved by the hosted Worker.
    pub jurisdiction: WorldCallerJurisdiction,
}

/// Invalid verifier configuration. This is an operator setup error and should
/// be caught before a transport begins accepting requests.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum WorldCallerVerifierConfigError {
    /// The shared HMAC key is shorter than 256 bits.
    #[error("world caller verifier requires a secret of at least 32 bytes")]
    SecretTooShort,
    /// The expected issuer or audience is empty.
    #[error("world caller verifier requires non-empty issuer and audience")]
    EmptyIssuerOrAudience,
}

/// Invalid or untrusted caller context. All token failures intentionally have
/// one public result so transports cannot expose a claim-validation oracle.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
#[error("invalid world caller context")]
pub struct InvalidWorldCallerContext;

/// Verifies signed caller contexts from the mutually trusted hosted Worker.
///
/// This type deliberately has no `Debug` implementation so key bytes are not
/// accidentally logged.
pub struct WorldCallerContextVerifier<'a> {
    secret: &'a [u8],
    issuer: &'a str,
    audience: &'a str,
}

impl<'a> WorldCallerContextVerifier<'a> {
    /// Create a verifier pinned to one HMAC key, issuer, and audience.
    ///
    /// # Errors
    ///
    /// Returns [`WorldCallerVerifierConfigError::SecretTooShort`] if `secret`
    /// is shorter than 32 bytes, or
    /// [`WorldCallerVerifierConfigError::EmptyIssuerOrAudience`] if `issuer` or
    /// `audience` is empty or whitespace-only.
    pub fn new(
        secret: &'a [u8],
        issuer: &'a str,
        audience: &'a str,
    ) -> Result<Self, WorldCallerVerifierConfigError> {
        if secret.len() < MIN_SECRET_BYTES {
            return Err(WorldCallerVerifierConfigError::SecretTooShort);
        }
        if issuer.trim().is_empty() || audience.trim().is_empty() {
            return Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience);
        }
        Ok(Self {
            secret,
            issuer,
            audience,
        })
    }

    /// Verify a compact HS256 JWS and return only its server-resolved caller.
    ///
    /// The algorithm, JWS type, issuer, audience, identity shape, supported
    /// jurisdiction, and exact 30-second time window are all pinned here.
    /// Every invalid token returns the same error.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidWorldCallerContext`] if the token fails framing, header,
    /// MAC, claim, binding-id, or 30-second window validation.
    pub fn verify(
        &self,
        token: &str,
        now_seconds: u64,
    ) -> Result<VerifiedWorldCaller, InvalidWorldCallerContext> {
        if token.is_empty() || token.len() > MAX_TOKEN_BYTES || !token.is_ascii() {
            return Err(InvalidWorldCallerContext);
        }
        let mut segments = token.split('.');
        let (Some(header_segment), Some(claims_segment), Some(signature_segment)) =
            (segments.next(), segments.next(), segments.next())
        else {
            return Err(InvalidWorldCallerContext);
        };
        if segments.next().is_some()
            || header_segment.is_empty()
            || claims_segment.is_empty()
            || signature_segment.is_empty()
        {
            return Err(InvalidWorldCallerContext);
        }

        // Read only enough unsigned header data to pin the supported algorithm
        // and token type. The claims are not parsed until after MAC validation.
        let header_bytes = URL_SAFE_NO_PAD
            .decode(header_segment)
            .map_err(|_| InvalidWorldCallerContext)?;
        let header: JwsHeader =
            serde_json::from_slice(&header_bytes).map_err(|_| InvalidWorldCallerContext)?;
        if header.algorithm != "HS256" || header.token_type != WORLD_CALLER_CONTEXT_TYPE {
            return Err(InvalidWorldCallerContext);
        }

        let signature = URL_SAFE_NO_PAD
            .decode(signature_segment)
            .map_err(|_| InvalidWorldCallerContext)?;
        let signing_input = format!("{header_segment}.{claims_segment}");
        let mut mac =
            HmacSha256::new_from_slice(self.secret).map_err(|_| InvalidWorldCallerContext)?;
        mac.update(signing_input.as_bytes());
        mac.verify_slice(&signature)
            .map_err(|_| InvalidWorldCallerContext)?;

        let claims_bytes = URL_SAFE_NO_PAD
            .decode(claims_segment)
            .map_err(|_| InvalidWorldCallerContext)?;
        let claims: CallerClaims =
            serde_json::from_slice(&claims_bytes).map_err(|_| InvalidWorldCallerContext)?;
        if claims.issuer != self.issuer
            || claims.audience != self.audience
            || !is_binding_id(&claims.subject)
            || claims.issued_at > now_seconds
            || claims.expires_at <= now_seconds
            || claims
                .issued_at
                .checked_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS)
                != Some(claims.expires_at)
        {
            return Err(InvalidWorldCallerContext);
        }

        Ok(VerifiedWorldCaller {
            binding_id: claims.subject,
            jurisdiction: claims.jurisdiction,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JwsHeader {
    #[serde(rename = "alg")]
    algorithm: String,
    #[serde(rename = "typ")]
    token_type: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CallerClaims {
    #[serde(rename = "iss")]
    issuer: String,
    #[serde(rename = "aud")]
    audience: String,
    #[serde(rename = "sub")]
    subject: String,
    jurisdiction: WorldCallerJurisdiction,
    #[serde(rename = "iat")]
    issued_at: u64,
    #[serde(rename = "exp")]
    expires_at: u64,
}

fn is_binding_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const NOW: u64 = 1_800_000_000;
    const ISSUER: &str = "https://hosted.example";
    const AUDIENCE: &str = "world-service";
    const BINDING_ID: &str = "0123456789abcdef0123456789abcdef";

    fn secret() -> [u8; 32] {
        [42; 32]
    }

    fn claims(jurisdiction: &str) -> Value {
        json!({
            "iss": ISSUER,
            "aud": AUDIENCE,
            "sub": BINDING_ID,
            "jurisdiction": jurisdiction,
            "iat": NOW - 1,
            "exp": NOW + 29,
        })
    }

    fn signed_token(key: &[u8], header: Value, claims: Value) -> String {
        let claims = serde_json::to_vec(&claims).unwrap();
        signed_raw_claims(key, header, &claims)
    }

    fn signed_raw_claims(key: &[u8], header: Value, claims: &[u8]) -> String {
        let header = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap());
        let claims = URL_SAFE_NO_PAD.encode(claims);
        let signing_input = format!("{header}.{claims}");
        let mut mac = HmacSha256::new_from_slice(key).unwrap();
        mac.update(signing_input.as_bytes());
        let signature = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        format!("{signing_input}.{signature}")
    }

    fn header() -> Value {
        json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE })
    }

    fn configured_verifier<'a>(key: &'a [u8]) -> WorldCallerContextVerifier<'a> {
        WorldCallerContextVerifier::new(key, ISSUER, AUDIENCE).unwrap()
    }

    #[test]
    fn accepts_only_mac_valid_contexts_with_exact_identity_and_supported_jurisdiction() {
        // Oracle: valid signatures and exact issuer/audience/time claims yield
        // the server-resolved identity for every jurisdiction the Worker emits.
        let key = secret();
        let verifier = configured_verifier(&key);
        for (wire, jurisdiction) in [
            ("us", WorldCallerJurisdiction::Us),
            ("eu", WorldCallerJurisdiction::Eu),
            ("fedramp", WorldCallerJurisdiction::Fedramp),
        ] {
            let token = signed_token(&key, header(), claims(wire));
            assert_eq!(
                verifier.verify(&token, NOW),
                Ok(VerifiedWorldCaller {
                    binding_id: BINDING_ID.to_owned(),
                    jurisdiction,
                })
            );
        }
    }

    #[test]
    fn rejects_wrong_key_and_tampered_segments_with_one_public_error() {
        // Oracle: only the configured HMAC key can authenticate the token, and
        // a changed compact-JWS segment never produces caller identity.
        let key = secret();
        let token = signed_token(&key, header(), claims("us"));
        let wrong_key = [43; 32];
        let verifier = configured_verifier(&key);
        assert_eq!(
            configured_verifier(&wrong_key).verify(&token, NOW),
            Err(InvalidWorldCallerContext)
        );
        let mut parts = token.split('.').map(str::to_owned).collect::<Vec<_>>();
        let replacement = if parts[1].starts_with('A') { "B" } else { "A" };
        parts[1].replace_range(0..1, replacement);
        assert_eq!(
            verifier.verify(&parts.join("."), NOW),
            Err(InvalidWorldCallerContext)
        );
    }

    #[test]
    fn pins_algorithm_type_issuer_audience_and_fixed_expiry() {
        // Oracle: even correctly MAC-signed tokens fail unless every boundary
        // claim matches the configured HS256 context contract exactly.
        let key = secret();
        let verifier = configured_verifier(&key);
        let mut bad_header = header();
        bad_header["alg"] = json!("HS512");
        let mut bad_type = header();
        bad_type["typ"] = json!("JWT");
        let mut bad_issuer = claims("us");
        bad_issuer["iss"] = json!("https://other.example");
        let mut bad_audience = claims("us");
        bad_audience["aud"] = json!("other-service");
        let mut future = claims("us");
        future["iat"] = json!(NOW + 1);
        future["exp"] = json!(NOW + 31);
        let mut expired = claims("us");
        expired["iat"] = json!(NOW - 31);
        expired["exp"] = json!(NOW - 1);
        let mut wrong_lifetime = claims("us");
        wrong_lifetime["iat"] = json!(NOW - 2);
        wrong_lifetime["exp"] = json!(NOW + 29);

        for token in [
            signed_token(&key, bad_header, claims("us")),
            signed_token(&key, bad_type, claims("us")),
            signed_token(&key, header(), bad_issuer),
            signed_token(&key, header(), bad_audience),
            signed_token(&key, header(), future),
            signed_token(&key, header(), expired),
            signed_token(&key, header(), wrong_lifetime),
        ] {
            assert_eq!(verifier.verify(&token, NOW), Err(InvalidWorldCallerContext));
        }
    }

    #[test]
    fn rejects_malformed_identity_claims_and_noncanonical_json_fields() {
        // Oracle: unsupported jurisdictions, malformed binding ids, unknown
        // claims, and duplicate claims cannot reach the session adapter.
        let key = secret();
        let verifier = configured_verifier(&key);
        let mut unsupported = claims("us");
        unsupported["jurisdiction"] = json!("unknown");
        let mut malformed_binding = claims("us");
        malformed_binding["sub"] = json!("0123456789ABCDEF0123456789ABCDEF");
        let mut extra_claim = claims("us");
        extra_claim["admin"] = json!(true);

        for token in [
            signed_token(&key, header(), unsupported),
            signed_token(&key, header(), malformed_binding),
            signed_token(&key, header(), extra_claim),
            signed_raw_claims(
                &key,
                header(),
                br#"{"iss":"https://hosted.example","aud":"world-service","aud":"other","sub":"0123456789abcdef0123456789abcdef","jurisdiction":"us","iat":1799999999,"exp":1800000029}"#,
            ),
        ] {
            assert_eq!(verifier.verify(&token, NOW), Err(InvalidWorldCallerContext));
        }
    }

    #[test]
    fn refuses_short_keys_and_empty_pinned_configuration() {
        // Oracle: verifier construction fails before serving when operator
        // configuration cannot meet the mutually trusted key contract.
        assert_eq!(
            WorldCallerContextVerifier::new(&[0; 31], ISSUER, AUDIENCE).err(),
            Some(WorldCallerVerifierConfigError::SecretTooShort)
        );
        let key = secret();
        assert_eq!(
            WorldCallerContextVerifier::new(&key, " ", AUDIENCE).err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );
        assert_eq!(
            WorldCallerContextVerifier::new(&key, ISSUER, "").err(),
            Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        );
    }

    #[allow(clippy::panic)]
    mod proptest_invariants {
        use proptest::prelude::*;

        use super::*;

        fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
            prop_oneof![
                Just(WorldCallerJurisdiction::Us),
                Just(WorldCallerJurisdiction::Eu),
                Just(WorldCallerJurisdiction::Fedramp),
            ]
        }

        proptest! {
            #[test]
            fn verifier_config_validation_precedence_and_bounds(
                secret in proptest::collection::vec(any::<u8>(), 0..=64),
                issuer in "[a-zA-Z0-9 :/._-]{0,24}",
                audience in "[a-zA-Z0-9 :/._-]{0,24}",
            ) {
                let result = WorldCallerContextVerifier::new(&secret, &issuer, &audience);
                if secret.len() < MIN_SECRET_BYTES {
                    prop_assert_eq!(
                        result.err(),
                        Some(WorldCallerVerifierConfigError::SecretTooShort)
                    );
                } else if issuer.trim().is_empty() || audience.trim().is_empty() {
                    prop_assert_eq!(
                        result.err(),
                        Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
                    );
                } else {
                    prop_assert!(result.is_ok());
                }
            }

            #[test]
            fn valid_tokens_round_trip_across_keys_claims_and_window_bounds(
                key in proptest::collection::vec(any::<u8>(), 32..=64),
                issuer in "[a-z0-9._:/-]{1,24}",
                audience in "[a-z0-9._:/-]{1,24}",
                binding_id in "[0-9a-f]{32}",
                jurisdiction in jurisdiction_strategy(),
                iat in 0u64..=(u64::MAX - WORLD_CALLER_CONTEXT_LIFETIME_SECONDS),
                offset in 0u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
            ) {
                let verifier = WorldCallerContextVerifier::new(&key, &issuer, &audience)
                    .expect("valid verifier config");
                let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;
                let token = signed_token(
                    &key,
                    header(),
                    json!({
                        "iss": issuer,
                        "aud": audience,
                        "sub": binding_id,
                        "jurisdiction": jurisdiction.as_str(),
                        "iat": iat,
                        "exp": exp,
                    }),
                );
                let now = iat + offset;
                prop_assert_eq!(
                    verifier.verify(&token, now),
                    Ok(VerifiedWorldCaller {
                        binding_id,
                        jurisdiction,
                    })
                );
                prop_assert_eq!(
                    verifier.verify(&token, exp),
                    Err(InvalidWorldCallerContext)
                );
                if let Some(before_iat) = iat.checked_sub(1) {
                    prop_assert_eq!(
                        verifier.verify(&token, before_iat),
                        Err(InvalidWorldCallerContext)
                    );
                }
            }

            #[test]
            fn wrong_key_or_any_tampered_segment_always_fails(
                key in proptest::collection::vec(any::<u8>(), 32..=64),
                other_key in proptest::collection::vec(any::<u8>(), 32..=64),
                binding_id in "[0-9a-f]{32}",
                jurisdiction in jurisdiction_strategy(),
                segment_idx in 0usize..3,
            ) {
                prop_assume!(key != other_key);
                let token = signed_token(
                    &key,
                    header(),
                    json!({
                        "iss": ISSUER,
                        "aud": AUDIENCE,
                        "sub": binding_id,
                        "jurisdiction": jurisdiction.as_str(),
                        "iat": NOW,
                        "exp": NOW + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
                    }),
                );
                let other_verifier = configured_verifier(&other_key);
                prop_assert_eq!(
                    other_verifier.verify(&token, NOW),
                    Err(InvalidWorldCallerContext)
                );

                let verifier = configured_verifier(&key);
                let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
                let target = &mut parts[segment_idx];
                let replacement = if target.starts_with('A') { "B" } else { "A" };
                target.replace_range(0..1, replacement);
                prop_assert_eq!(
                    verifier.verify(&parts.join("."), NOW),
                    Err(InvalidWorldCallerContext)
                );
            }

            #[test]
            fn non_canonical_binding_id_or_lifetime_is_rejected(
                bad_sub in "[0-9a-zA-Z_-]{0,40}",
                lifetime_delta in 1u64..=100,
                add_delta in any::<bool>(),
            ) {
                let key = secret();
                let verifier = configured_verifier(&key);

                if !is_binding_id(&bad_sub) {
                    let token = signed_token(
                        &key,
                        header(),
                        json!({
                            "iss": ISSUER,
                            "aud": AUDIENCE,
                            "sub": bad_sub,
                            "jurisdiction": "us",
                            "iat": NOW,
                            "exp": NOW + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
                        }),
                    );
                    prop_assert_eq!(
                        verifier.verify(&token, NOW),
                        Err(InvalidWorldCallerContext)
                    );
                }

                let bad_exp = if add_delta {
                    NOW + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS + lifetime_delta
                } else {
                    (NOW + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS).saturating_sub(lifetime_delta)
                };
                let lifetime_token = signed_token(
                    &key,
                    header(),
                    json!({
                        "iss": ISSUER,
                        "aud": AUDIENCE,
                        "sub": BINDING_ID,
                        "jurisdiction": "eu",
                        "iat": NOW,
                        "exp": bad_exp,
                    }),
                );
                prop_assert_eq!(
                    verifier.verify(&lifetime_token, NOW),
                    Err(InvalidWorldCallerContext)
                );
            }
        }
    }
}
#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod proptests {
    use proptest::prelude::*;
    use serde_json::json;

    use super::*;

    fn sign_hs256(key: &[u8], header: &serde_json::Value, claims: &serde_json::Value) -> String {
        let header_seg = URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).unwrap());
        let claims_seg = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
        let signing_input = format!("{header_seg}.{claims_seg}");
        let mut mac = HmacSha256::new_from_slice(key).unwrap();
        mac.update(signing_input.as_bytes());
        let sig_seg = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        format!("{signing_input}.{sig_seg}")
    }

    fn jurisdiction_case(idx: u8) -> (&'static str, WorldCallerJurisdiction) {
        match idx % 3 {
            0 => ("us", WorldCallerJurisdiction::Us),
            1 => ("eu", WorldCallerJurisdiction::Eu),
            _ => ("fedramp", WorldCallerJurisdiction::Fedramp),
        }
    }

    proptest! {
        #[test]
        fn verifier_config_enforces_min_secret_and_non_empty_issuer_audience(
            secret in prop::collection::vec(any::<u8>(), 0..64),
            issuer in "[ a-z]{0,12}",
            audience in "[ a-z]{0,12}",
        ) {
            let res = WorldCallerContextVerifier::new(&secret, &issuer, &audience);
            if secret.len() < MIN_SECRET_BYTES {
                prop_assert_eq!(res.err(), Some(WorldCallerVerifierConfigError::SecretTooShort));
            } else if issuer.trim().is_empty() || audience.trim().is_empty() {
                prop_assert_eq!(
                    res.err(),
                    Some(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
                );
            } else {
                prop_assert!(res.is_ok());
            }
        }

        #[test]
        fn valid_hs256_token_verifies_only_inside_exact_30s_window(
            secret in any::<[u8; 32]>(),
            binding_id in "[0-9a-f]{32}",
            jur_idx in 0u8..3u8,
            iat in 10u64..10_000_000_000u64,
            offset in 0u64..60u64,
        ) {
            let (wire_jur, expected_jur) = jurisdiction_case(jur_idx);
            prop_assert_eq!(expected_jur.as_str(), wire_jur);

            let verifier =
                WorldCallerContextVerifier::new(&secret, "https://worker.test", "world-svc")
                    .unwrap();
            let header = json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE });
            let claims = json!({
                "iss": "https://worker.test",
                "aud": "world-svc",
                "sub": binding_id,
                "jurisdiction": wire_jur,
                "iat": iat,
                "exp": iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
            });
            let token = sign_hs256(&secret, &header, &claims);
            let now = iat + offset;

            if offset < WORLD_CALLER_CONTEXT_LIFETIME_SECONDS {
                prop_assert_eq!(
                    verifier.verify(&token, now),
                    Ok(VerifiedWorldCaller {
                        binding_id: binding_id.clone(),
                        jurisdiction: expected_jur,
                    })
                );
            } else {
                prop_assert_eq!(verifier.verify(&token, now), Err(InvalidWorldCallerContext));
            }

            // Before iat must fail closed.
            prop_assert_eq!(
                verifier.verify(&token, iat - 1),
                Err(InvalidWorldCallerContext)
            );

            // Wrong lifetime (exp != iat + 30) must fail closed even when signed.
            let bad_lifetime = json!({
                "iss": "https://worker.test",
                "aud": "world-svc",
                "sub": binding_id,
                "jurisdiction": wire_jur,
                "iat": iat,
                "exp": iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS + 1,
            });
            let bad_token = sign_hs256(&secret, &header, &bad_lifetime);
            prop_assert_eq!(verifier.verify(&bad_token, iat), Err(InvalidWorldCallerContext));
        }

        #[test]
        fn wrong_secret_tampered_sig_and_uppercase_binding_id_fail_closed(
            secret in any::<[u8; 32]>(),
            other_secret in any::<[u8; 32]>(),
            binding_id in "[0-9a-f]{32}",
            flip_pos in 0usize..43usize,
        ) {
            prop_assume!(secret != other_secret);
            let verifier =
                WorldCallerContextVerifier::new(&secret, "https://worker.test", "world-svc")
                    .unwrap();
            let wrong_verifier =
                WorldCallerContextVerifier::new(&other_secret, "https://worker.test", "world-svc")
                    .unwrap();
            let header = json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE });
            let claims = json!({
                "iss": "https://worker.test",
                "aud": "world-svc",
                "sub": binding_id,
                "jurisdiction": "us",
                "iat": 1_000,
                "exp": 1_030,
            });
            let token = sign_hs256(&secret, &header, &claims);

            prop_assert_eq!(
                wrong_verifier.verify(&token, 1_005),
                Err(InvalidWorldCallerContext)
            );

            let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
            let mut sig_bytes = parts[2].clone().into_bytes();
            if let Some(slot) = sig_bytes.get_mut(flip_pos) {
                *slot = if *slot == b'A' { b'B' } else { b'A' };
            }
            parts[2] = String::from_utf8(sig_bytes).unwrap();
            prop_assert_eq!(
                verifier.verify(&parts.join("."), 1_005),
                Err(InvalidWorldCallerContext)
            );

            // Uppercase binding_id must fail closed whenever it contains a-f.
            let upper = binding_id.to_ascii_uppercase();
            if upper != binding_id {
                let upper_claims = json!({
                    "iss": "https://worker.test",
                    "aud": "world-svc",
                    "sub": upper,
                    "jurisdiction": "us",
                    "iat": 1_000,
                    "exp": 1_030,
                });
                let upper_token = sign_hs256(&secret, &header, &upper_claims);
                prop_assert_eq!(
                    verifier.verify(&upper_token, 1_005),
                    Err(InvalidWorldCallerContext)
                );
            }
        }

        #[test]
        fn arbitrary_untrusted_strings_never_panic_and_fail_closed(
            raw in ".*",
            now in any::<u64>(),
        ) {
            let secret = [7u8; 32];
            let verifier =
                WorldCallerContextVerifier::new(&secret, "https://worker.test", "world-svc")
                    .unwrap();
            prop_assert_eq!(verifier.verify(&raw, now), Err(InvalidWorldCallerContext));
        }
    }
}
