//! Property-based tests for `id_worlds::world_caller_context` (#20785).
//!
//! ## ABI.md Boundary Note
//! World caller-context property-based tests in `id-worlds` exercise Rust HMAC/token verification only and do not define or invoke Roc host ABI shims.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `1c776abfa5e186098a811d7620631a273aa339fc` (Refs #20792, Refs #20785).

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, VerifiedWorldCaller, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier, WorldCallerJurisdiction,
    WorldCallerVerifierConfigError,
};
use proptest::prelude::*;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

fn jurisdiction_strategy() -> impl Strategy<Value = WorldCallerJurisdiction> {
    prop_oneof![
        Just(WorldCallerJurisdiction::Us),
        Just(WorldCallerJurisdiction::Eu),
        Just(WorldCallerJurisdiction::Fedramp),
    ]
}

fn binding_id_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{32}"
}

fn non_blank_label_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,24}"
}

fn mint_token(
    secret: &[u8],
    alg: &str,
    typ: &str,
    iss: &str,
    aud: &str,
    sub: &str,
    jurisdiction: &str,
    iat: u64,
    exp: u64,
) -> Result<String, TestCaseError> {
    let header = serde_json::json!({ "alg": alg, "typ": typ });
    let claims = serde_json::json!({
        "iss": iss,
        "aud": aud,
        "sub": sub,
        "jurisdiction": jurisdiction,
        "iat": iat,
        "exp": exp,
    });
    let header_bytes = serde_json::to_vec(&header)
        .map_err(|err| TestCaseError::fail(format!("header serialize failed: {err}")))?;
    let claims_bytes = serde_json::to_vec(&claims)
        .map_err(|err| TestCaseError::fail(format!("claims serialize failed: {err}")))?;
    let header_seg = URL_SAFE_NO_PAD.encode(header_bytes);
    let claims_seg = URL_SAFE_NO_PAD.encode(claims_bytes);
    let signing_input = format!("{header_seg}.{claims_seg}");
    let mut mac = HmacSha256::new_from_slice(secret)
        .map_err(|err| TestCaseError::fail(format!("hmac init failed: {err}")))?;
    mac.update(signing_input.as_bytes());
    let sig_seg = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{sig_seg}"))
}

proptest! {
    #[test]
    fn verifier_rejects_short_secrets_and_blank_issuer_or_audience(
        short_secret in prop::collection::vec(any::<u8>(), 0..32),
        valid_secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in non_blank_label_strategy(),
        audience in non_blank_label_strategy(),
        spaces in "[ \t\n]{0,8}",
    ) {
        prop_assert!(matches!(
            WorldCallerContextVerifier::new(&short_secret, &issuer, &audience),
            Err(WorldCallerVerifierConfigError::SecretTooShort)
        ));
        prop_assert!(matches!(
            WorldCallerContextVerifier::new(&valid_secret, &spaces, &audience),
            Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        ));
        prop_assert!(matches!(
            WorldCallerContextVerifier::new(&valid_secret, &issuer, &spaces),
            Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
        ));
        prop_assert!(WorldCallerContextVerifier::new(&valid_secret, &issuer, &audience).is_ok());
    }

    #[test]
    fn valid_hs256_token_verifies_strictly_inside_30s_half_open_window(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in non_blank_label_strategy(),
        audience in non_blank_label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        iat in 1_u64..1_000_000_000_000,
        offset in 0_u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    ) {
        let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let token = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            &issuer,
            &audience,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            exp,
        )?;

        // Inside [iat, exp) succeeds with exact caller identity
        let verified = verifier
            .verify(&token, iat + offset)
            .map_err(|err| TestCaseError::fail(format!("valid token rejected: {err}")))?;
        prop_assert_eq!(
            verified,
            VerifiedWorldCaller {
                binding_id,
                jurisdiction,
            }
        );

        // Before iat and at/after exp are rejected
        prop_assert_eq!(verifier.verify(&token, iat - 1), Err(InvalidWorldCallerContext));
        prop_assert_eq!(verifier.verify(&token, exp), Err(InvalidWorldCallerContext));
        prop_assert_eq!(verifier.verify(&token, exp + 1), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn tampered_header_claims_lifetime_or_signature_is_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in non_blank_label_strategy(),
        audience in non_blank_label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        iat in 10_u64..1_000_000_000,
        bad_delta in prop_oneof![1_u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, (WORLD_CALLER_CONTEXT_LIFETIME_SECONDS + 1)..120],
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;

        // Wrong lifetime (exp != iat + 30)
        let bad_ttl = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            &issuer,
            &audience,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            iat + bad_delta,
        )?;
        prop_assert_eq!(verifier.verify(&bad_ttl, iat), Err(InvalidWorldCallerContext));

        // Wrong alg
        let bad_alg = mint_token(
            &secret,
            "HS384",
            WORLD_CALLER_CONTEXT_TYPE,
            &issuer,
            &audience,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        )?;
        prop_assert_eq!(verifier.verify(&bad_alg, iat), Err(InvalidWorldCallerContext));

        // Wrong issuer
        let bad_iss = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            &format!("{issuer}-other"),
            &audience,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        )?;
        prop_assert_eq!(verifier.verify(&bad_iss, iat), Err(InvalidWorldCallerContext));

        // Wrong secret
        let mut wrong_secret = secret.clone();
        wrong_secret[0] ^= 0xff;
        let bad_sig = mint_token(
            &wrong_secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            &issuer,
            &audience,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
        )?;
        prop_assert_eq!(verifier.verify(&bad_sig, iat), Err(InvalidWorldCallerContext));

        // Uppercase binding_id rejected when it contains a-f
        let upper_sub = binding_id.to_ascii_uppercase();
        if upper_sub != binding_id {
            let bad_sub = mint_token(
                &secret,
                "HS256",
                WORLD_CALLER_CONTEXT_TYPE,
                &issuer,
                &audience,
                &upper_sub,
                jurisdiction.as_str(),
                iat,
                iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
            )?;
            prop_assert_eq!(verifier.verify(&bad_sub, iat), Err(InvalidWorldCallerContext));
        }
    }

    #[test]
    fn malformed_framing_tokens_are_always_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..48),
        raw in "[a-zA-Z0-9._-]{0,128}",
        now_seconds in any::<u64>(),
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, "iss", "aud")
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        prop_assert_eq!(verifier.verify(&raw, now_seconds), Err(InvalidWorldCallerContext));
    }
}
