//! Property-based tests for `id_worlds::world_caller_context` verifier window,
//! framing, strict schema (`deny_unknown_fields`), and binding-id invariants
//! (Refs #20785).

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, VerifiedWorldCaller, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    WORLD_CALLER_CONTEXT_TYPE, WorldCallerContextVerifier, WorldCallerJurisdiction,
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

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,24}"
}

fn sign_jws(
    secret: &[u8],
    header: &serde_json::Value,
    claims: &serde_json::Value,
) -> Result<String, TestCaseError> {
    let header_bytes = serde_json::to_vec(header)
        .map_err(|err| TestCaseError::fail(format!("header encode failed: {err}")))?;
    let claims_bytes = serde_json::to_vec(claims)
        .map_err(|err| TestCaseError::fail(format!("claims encode failed: {err}")))?;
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
    fn valid_token_verifies_inside_exact_30s_window_and_rejects_boundaries(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        iat in 1_u64..(u64::MAX - 120),
        offset in 0_u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;
        let header = serde_json::json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });
        let claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
        });
        let token = sign_jws(&secret, &header, &claims)?;

        let verified = verifier.verify(&token, iat + offset);
        prop_assert_eq!(
            verified,
            Ok(VerifiedWorldCaller {
                binding_id,
                jurisdiction,
            })
        );

        // One second before iat is rejected.
        prop_assert_eq!(verifier.verify(&token, iat - 1), Err(InvalidWorldCallerContext));
        // Exact expiry second (now == exp) is rejected.
        prop_assert_eq!(verifier.verify(&token, exp), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn mismatched_lifetime_or_overflowing_iat_always_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..48),
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        iat in 100_u64..1_000_000_u64,
        bad_lifetime in prop_oneof![0_u64..29_u64, 31_u64..600_u64],
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let header = serde_json::json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });

        let bad_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": iat + bad_lifetime,
        });
        let bad_token = sign_jws(&secret, &header, &bad_claims)?;
        prop_assert_eq!(verifier.verify(&bad_token, iat), Err(InvalidWorldCallerContext));

        // Near-u64::MAX iat where checked_add(30) overflows must fail closed.
        let max_iat = u64::MAX - 5;
        let overflow_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": max_iat,
            "exp": u64::MAX,
        });
        let overflow_token = sign_jws(&secret, &header, &overflow_claims)?;
        prop_assert_eq!(
            verifier.verify(&overflow_token, max_iat),
            Err(InvalidWorldCallerContext)
        );
    }

    #[test]
    fn unknown_header_or_claim_fields_rejected_even_when_signed(
        secret in prop::collection::vec(any::<u8>(), 32..48),
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        extra_key in "[a-z]{4,10}".prop_filter("distinct from known keys", |k| {
            !matches!(
                k.as_str(),
                "alg" | "typ" | "iss" | "aud" | "sub" | "jurisdiction" | "iat" | "exp"
            )
        }),
        iat in 1_000_u64..1_000_000_u64,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;

        let extra_header = serde_json::json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
            extra_key.clone(): "unexpected",
        });
        let valid_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
        });
        let tok_bad_hdr = sign_jws(&secret, &extra_header, &valid_claims)?;
        prop_assert_eq!(verifier.verify(&tok_bad_hdr, iat), Err(InvalidWorldCallerContext));

        let valid_header = serde_json::json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });
        let extra_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
            extra_key: true,
        });
        let tok_bad_claims = sign_jws(&secret, &valid_header, &extra_claims)?;
        prop_assert_eq!(verifier.verify(&tok_bad_claims, iat), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn framing_oversized_and_non_ascii_tokens_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..48),
        issuer in label_strategy(),
        audience in label_strategy(),
        seg_a in "[A-Za-z0-9_-]{1,16}",
        seg_b in "[A-Za-z0-9_-]{1,16}",
        seg_c in "[A-Za-z0-9_-]{1,16}",
        seg_d in "[A-Za-z0-9_-]{1,16}",
        now in 1_000_u64..100_000_u64,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;

        // Empty token
        prop_assert_eq!(verifier.verify("", now), Err(InvalidWorldCallerContext));
        // Too few / too many segments
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}.{seg_b}"), now),
            Err(InvalidWorldCallerContext)
        );
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}.{seg_b}.{seg_c}.{seg_d}"), now),
            Err(InvalidWorldCallerContext)
        );
        // Empty segment
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}..{seg_c}"), now),
            Err(InvalidWorldCallerContext)
        );
        // Non-ASCII token
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}.{seg_b}.é{seg_c}"), now),
            Err(InvalidWorldCallerContext)
        );
        // Exceeds 4096-byte cap
        let oversized = format!("{}.{}.{}", "a".repeat(2048), "b".repeat(2048), "c".repeat(16));
        prop_assert_eq!(verifier.verify(&oversized, now), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn non_lowercase_hex_binding_id_or_flipped_secret_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..48),
        flip_idx in 0_usize..32_usize,
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        bad_sub in prop_oneof![
            "[0-9A-F]{32}".prop_filter("contains uppercase", |s| s.bytes().any(|b| b.is_ascii_uppercase())),
            "[0-9a-f]{31}",
            "[0-9a-f]{33}",
            "[g-z]{32}",
        ],
        iat in 1_000_u64..1_000_000_u64,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;
        let header = serde_json::json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });

        let bad_sub_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": bad_sub,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
        });
        let tok_bad_sub = sign_jws(&secret, &header, &bad_sub_claims)?;
        prop_assert_eq!(verifier.verify(&tok_bad_sub, iat), Err(InvalidWorldCallerContext));

        let valid_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
        });
        let valid_tok = sign_jws(&secret, &header, &valid_claims)?;
        let mut wrong_secret = secret;
        wrong_secret[flip_idx] ^= 0x01;
        let wrong_verifier = WorldCallerContextVerifier::new(&wrong_secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("wrong verifier init failed: {err}")))?;
        prop_assert_eq!(wrong_verifier.verify(&valid_tok, iat), Err(InvalidWorldCallerContext));
    }
}
