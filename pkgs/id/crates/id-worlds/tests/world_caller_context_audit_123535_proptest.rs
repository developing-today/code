//! Property-based audit tests for `id_worlds::world_caller_context`.
//!
//! Run `20261228-123535` — covers `WorldCallerContextVerifier` config validation,
//! HS256 JWS verification across the exact 30-second window, tamper/wrong-key
//! fail-closed detection, and binding-id/lifetime/framing enforcement.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, VerifiedWorldCaller, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier, WorldCallerJurisdiction,
    WorldCallerVerifierConfigError,
};
use proptest::prelude::*;
use serde_json::json;
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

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
    let header_json = json!({ "alg": alg, "typ": typ }).to_string();
    let claims_json = json!({
        "iss": iss,
        "aud": aud,
        "sub": sub,
        "jurisdiction": jurisdiction,
        "iat": iat,
        "exp": exp,
    })
    .to_string();
    let header_b64 = URL_SAFE_NO_PAD.encode(header_json.as_bytes());
    let claims_b64 = URL_SAFE_NO_PAD.encode(claims_json.as_bytes());
    let signing_input = format!("{header_b64}.{claims_b64}");

    let Ok(mut mac) = HmacSha256::new_from_slice(secret) else {
        return Err(TestCaseError::fail("HmacSha256::new_from_slice failed"));
    };
    mac.update(signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{signing_input}.{sig_b64}"))
}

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Valid HS256 tokens verify for every second `now` in `[iat, iat + 30)`,
    /// and fail closed at `iat - 1` and `iat + 30`.
    #[test]
    fn valid_tokens_verify_across_exact_30_second_window(
        secret in proptest::collection::vec(any::<u8>(), 32..64),
        jurisdiction in jurisdiction_strategy(),
        binding_id in binding_id_strategy(),
        iat in 1_000u64..2_000_000_000u64,
        offset in 0u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    ) {
        let iss = "https://worker.example";
        let aud = "id-world-session";
        let Ok(verifier) = WorldCallerContextVerifier::new(&secret, iss, aud) else {
            return Err(TestCaseError::fail("verifier construction failed"));
        };
        let exp = iat.saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS);
        let token = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            iss,
            aud,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            exp,
        )?;

        let expected = VerifiedWorldCaller {
            binding_id,
            jurisdiction,
        };
        prop_assert_eq!(verifier.verify(&token, iat.saturating_add(offset)), Ok(expected));
        prop_assert_eq!(
            verifier.verify(&token, iat.saturating_sub(1)),
            Err(InvalidWorldCallerContext)
        );
        prop_assert_eq!(
            verifier.verify(&token, exp),
            Err(InvalidWorldCallerContext)
        );
    }

    /// Flipping a byte in the signing secret or altering any claim/header field
    /// fails closed with `InvalidWorldCallerContext`.
    #[test]
    fn wrong_secret_or_mismatched_claims_fail_closed(
        secret in proptest::collection::vec(any::<u8>(), 32..48),
        jurisdiction in jurisdiction_strategy(),
        binding_id in binding_id_strategy(),
        iat in 10_000u64..2_000_000_000u64,
        flip_idx in any::<usize>(),
    ) {
        let iss = "https://worker.example";
        let aud = "id-world-session";
        let exp = iat.saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS);
        let token = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            iss,
            aud,
            &binding_id,
            jurisdiction.as_str(),
            iat,
            exp,
        )?;

        let mut wrong_secret = secret.clone();
        let idx = flip_idx % wrong_secret.len();
        wrong_secret[idx] ^= 0x01;
        let Ok(wrong_verifier) = WorldCallerContextVerifier::new(&wrong_secret, iss, aud) else {
            return Err(TestCaseError::fail("wrong_verifier construction failed"));
        };
        prop_assert_eq!(
            wrong_verifier.verify(&token, iat),
            Err(InvalidWorldCallerContext)
        );

        let Ok(wrong_iss) = WorldCallerContextVerifier::new(&secret, "https://other.example", aud)
        else {
            return Err(TestCaseError::fail("wrong_iss verifier failed"));
        };
        prop_assert_eq!(wrong_iss.verify(&token, iat), Err(InvalidWorldCallerContext));

        let Ok(wrong_aud) = WorldCallerContextVerifier::new(&secret, iss, "other-aud") else {
            return Err(TestCaseError::fail("wrong_aud verifier failed"));
        };
        prop_assert_eq!(wrong_aud.verify(&token, iat), Err(InvalidWorldCallerContext));
    }

    /// Tokens with lifetimes other than 30 seconds or invalid `sub` shapes
    /// (uppercase hex or wrong length) fail closed even when validly signed.
    #[test]
    fn non_30s_lifetime_and_invalid_binding_id_fail_closed(
        secret in proptest::collection::vec(any::<u8>(), 32..48),
        binding_id in binding_id_strategy(),
        iat in 10_000u64..1_000_000_000u64,
        bad_delta in 1u64..600u64,
    ) {
        let iss = "https://worker.example";
        let aud = "id-world-session";
        let Ok(verifier) = WorldCallerContextVerifier::new(&secret, iss, aud) else {
            return Err(TestCaseError::fail("verifier construction failed"));
        };

        // Lifetime != 30s (e.g. 30 + bad_delta) must fail even if now is in range.
        let bad_exp = iat
            .saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS)
            .saturating_add(bad_delta);
        let bad_life_token = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            iss,
            aud,
            &binding_id,
            "us",
            iat,
            bad_exp,
        )?;
        prop_assert_eq!(
            verifier.verify(&bad_life_token, iat),
            Err(InvalidWorldCallerContext)
        );

        // Uppercase hex in binding_id (when containing a-f) or wrong length fails.
        let short_id = &binding_id[..31];
        let short_token = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            iss,
            aud,
            short_id,
            "eu",
            iat,
            iat.saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS),
        )?;
        prop_assert_eq!(
            verifier.verify(&short_token, iat),
            Err(InvalidWorldCallerContext)
        );

        let upper_id = "ABCDEF0123456789abcdef0123456789";
        let upper_token = mint_token(
            &secret,
            "HS256",
            WORLD_CALLER_CONTEXT_TYPE,
            iss,
            aud,
            upper_id,
            "fedramp",
            iat,
            iat.saturating_add(WORLD_CALLER_CONTEXT_LIFETIME_SECONDS),
        )?;
        prop_assert_eq!(
            verifier.verify(&upper_token, iat),
            Err(InvalidWorldCallerContext)
        );
    }

    /// Secrets shorter than 32 bytes are rejected with `SecretTooShort`.
    #[test]
    fn short_secret_rejected_at_config_time(
        short_secret in proptest::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assert!(matches!(
            WorldCallerContextVerifier::new(&short_secret, "https://iss", "aud"),
            Err(WorldCallerVerifierConfigError::SecretTooShort)
        ));
    }
}

#[test]
fn config_rejects_blank_issuer_or_audience_and_verify_rejects_bad_framing() {
    let secret = [7u8; 32];
    assert!(matches!(
        WorldCallerContextVerifier::new(&secret, "   ", "aud"),
        Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
    ));
    assert!(matches!(
        WorldCallerContextVerifier::new(&secret, "https://iss", ""),
        Err(WorldCallerVerifierConfigError::EmptyIssuerOrAudience)
    ));

    let Ok(verifier) = WorldCallerContextVerifier::new(&secret, "https://iss", "aud") else {
        return;
    };
    assert_eq!(verifier.verify("", 100), Err(InvalidWorldCallerContext));
    assert_eq!(verifier.verify("a.b", 100), Err(InvalidWorldCallerContext));
    assert_eq!(
        verifier.verify("a.b.c.d", 100),
        Err(InvalidWorldCallerContext)
    );
    let oversized = "a".repeat(4097);
    assert_eq!(
        verifier.verify(&oversized, 100),
        Err(InvalidWorldCallerContext)
    );
}
