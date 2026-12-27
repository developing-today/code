//! Property-based tests for `id_worlds::world_caller_context` strict JSON
//! schema enforcement (`deny_unknown_fields`), header/audience/jurisdiction
//! rejection, `iat` overflow safety, and framing boundaries (#20785).

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use hmac::{Hmac, KeyInit, Mac};
use id_worlds::world_caller_context::{
    InvalidWorldCallerContext, WORLD_CALLER_CONTEXT_LIFETIME_SECONDS, WORLD_CALLER_CONTEXT_TYPE,
    WorldCallerContextVerifier, WorldCallerJurisdiction,
};
use proptest::prelude::*;
use serde_json::{Map, Value};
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
    "[a-zA-Z0-9._:/-]{1,20}"
}

fn unknown_field_key_strategy() -> impl Strategy<Value = String> {
    "[a-z]{3,10}".prop_filter("must not collide with known JWS or claim keys", |k| {
        !matches!(
            k.as_str(),
            "alg" | "typ" | "iss" | "aud" | "sub" | "jurisdiction" | "iat" | "exp"
        )
    })
}

fn sign_raw_json(
    secret: &[u8],
    header: &Value,
    claims: &Value,
) -> Result<String, TestCaseError> {
    let header_bytes = serde_json::to_vec(header)
        .map_err(|err| TestCaseError::fail(format!("header serialize failed: {err}")))?;
    let claims_bytes = serde_json::to_vec(claims)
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
    fn strict_json_rejects_unknown_header_or_claim_fields(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        extra_key in unknown_field_key_strategy(),
        extra_val in label_strategy(),
        iat in 10_u64..1_000_000_000,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;

        // Extra unknown field in JWS header must be rejected.
        let mut header_map = Map::new();
        header_map.insert("alg".to_owned(), Value::String("HS256".to_owned()));
        header_map.insert(
            "typ".to_owned(),
            Value::String(WORLD_CALLER_CONTEXT_TYPE.to_owned()),
        );
        header_map.insert(extra_key.clone(), Value::String(extra_val.clone()));

        let base_claims = serde_json::json!({
            "iss": issuer,
            "aud": audience,
            "sub": binding_id,
            "jurisdiction": jurisdiction.as_str(),
            "iat": iat,
            "exp": exp,
        });
        let extra_header_token = sign_raw_json(&secret, &Value::Object(header_map), &base_claims)?;
        prop_assert_eq!(
            verifier.verify(&extra_header_token, iat),
            Err(InvalidWorldCallerContext)
        );

        // Extra unknown field in claims payload must be rejected.
        let base_header = serde_json::json!({
            "alg": "HS256",
            "typ": WORLD_CALLER_CONTEXT_TYPE,
        });
        let mut claims_map = Map::new();
        claims_map.insert("iss".to_owned(), Value::String(issuer.clone()));
        claims_map.insert("aud".to_owned(), Value::String(audience.clone()));
        claims_map.insert("sub".to_owned(), Value::String(binding_id));
        claims_map.insert(
            "jurisdiction".to_owned(),
            Value::String(jurisdiction.as_str().to_owned()),
        );
        claims_map.insert("iat".to_owned(), Value::from(iat));
        claims_map.insert("exp".to_owned(), Value::from(exp));
        claims_map.insert(extra_key, Value::String(extra_val));

        let extra_claims_token = sign_raw_json(&secret, &base_header, &Value::Object(claims_map))?;
        prop_assert_eq!(
            verifier.verify(&extra_claims_token, iat),
            Err(InvalidWorldCallerContext)
        );
    }

    #[test]
    fn wrong_typ_wrong_audience_and_unknown_jurisdiction_are_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        bad_typ in label_strategy().prop_filter("must differ from canonical typ", |t| t != WORLD_CALLER_CONTEXT_TYPE),
        bad_jurisdiction in "[a-zA-Z0-9_-]{1,12}".prop_filter("must not match known jurisdiction", |j| !matches!(j.as_str(), "us" | "eu" | "fedramp")),
        iat in 10_u64..1_000_000_000,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let exp = iat + WORLD_CALLER_CONTEXT_LIFETIME_SECONDS;

        // Wrong typ
        let bad_typ_token = sign_raw_json(
            &secret,
            &serde_json::json!({ "alg": "HS256", "typ": bad_typ }),
            &serde_json::json!({
                "iss": issuer,
                "aud": audience,
                "sub": binding_id,
                "jurisdiction": jurisdiction.as_str(),
                "iat": iat,
                "exp": exp,
            }),
        )?;
        prop_assert_eq!(verifier.verify(&bad_typ_token, iat), Err(InvalidWorldCallerContext));

        // Wrong audience
        let bad_aud_token = sign_raw_json(
            &secret,
            &serde_json::json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE }),
            &serde_json::json!({
                "iss": issuer,
                "aud": format!("{audience}-other"),
                "sub": binding_id,
                "jurisdiction": jurisdiction.as_str(),
                "iat": iat,
                "exp": exp,
            }),
        )?;
        prop_assert_eq!(verifier.verify(&bad_aud_token, iat), Err(InvalidWorldCallerContext));

        // Unknown jurisdiction tag
        let bad_jur_token = sign_raw_json(
            &secret,
            &serde_json::json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE }),
            &serde_json::json!({
                "iss": issuer,
                "aud": audience,
                "sub": binding_id,
                "jurisdiction": bad_jurisdiction,
                "iat": iat,
                "exp": exp,
            }),
        )?;
        prop_assert_eq!(verifier.verify(&bad_jur_token, iat), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn iat_near_u64_max_is_rejected_without_overflow_panic(
        secret in prop::collection::vec(any::<u8>(), 32..64),
        issuer in label_strategy(),
        audience in label_strategy(),
        binding_id in binding_id_strategy(),
        jurisdiction in jurisdiction_strategy(),
        distance_from_max in 0_u64..WORLD_CALLER_CONTEXT_LIFETIME_SECONDS,
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, &issuer, &audience)
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;
        let iat = u64::MAX - distance_from_max;
        let token = sign_raw_json(
            &secret,
            &serde_json::json!({ "alg": "HS256", "typ": WORLD_CALLER_CONTEXT_TYPE }),
            &serde_json::json!({
                "iss": issuer,
                "aud": audience,
                "sub": binding_id,
                "jurisdiction": jurisdiction.as_str(),
                "iat": iat,
                "exp": u64::MAX,
            }),
        )?;
        prop_assert_eq!(verifier.verify(&token, iat), Err(InvalidWorldCallerContext));
    }

    #[test]
    fn oversized_non_ascii_and_wrong_segment_tokens_are_rejected(
        secret in prop::collection::vec(any::<u8>(), 32..48),
        extra_len in 1_usize..256,
        seg_a in "[a-zA-Z0-9_-]{1,12}",
        seg_b in "[a-zA-Z0-9_-]{1,12}",
        seg_c in "[a-zA-Z0-9_-]{1,12}",
        seg_d in "[a-zA-Z0-9_-]{1,12}",
        now_seconds in any::<u64>(),
    ) {
        let verifier = WorldCallerContextVerifier::new(&secret, "iss", "aud")
            .map_err(|err| TestCaseError::fail(format!("verifier init failed: {err}")))?;

        // Oversized (> 4096 bytes)
        let oversized = format!("{seg_a}.{}.{seg_c}", "a".repeat(4097 + extra_len));
        prop_assert_eq!(
            verifier.verify(&oversized, now_seconds),
            Err(InvalidWorldCallerContext)
        );

        // Non-ASCII character inside framing
        let non_ascii = format!("{seg_a}.\u{00e9}{seg_b}.{seg_c}");
        prop_assert_eq!(
            verifier.verify(&non_ascii, now_seconds),
            Err(InvalidWorldCallerContext)
        );

        // 1, 2, 4 segments and empty middle segment
        prop_assert_eq!(verifier.verify(&seg_a, now_seconds), Err(InvalidWorldCallerContext));
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}.{seg_b}"), now_seconds),
            Err(InvalidWorldCallerContext)
        );
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}.{seg_b}.{seg_c}.{seg_d}"), now_seconds),
            Err(InvalidWorldCallerContext)
        );
        prop_assert_eq!(
            verifier.verify(&format!("{seg_a}..{seg_c}"), now_seconds),
            Err(InvalidWorldCallerContext)
        );
    }

    #[test]
    fn jurisdiction_canonical_tags_are_distinct_lowercase_ascii(
        j in jurisdiction_strategy(),
    ) {
        let tag = j.as_str();
        prop_assert!(!tag.is_empty());
        prop_assert!(tag.bytes().all(|b| b.is_ascii_lowercase()));
        match j {
            WorldCallerJurisdiction::Us => prop_assert_eq!(tag, "us"),
            WorldCallerJurisdiction::Eu => prop_assert_eq!(tag, "eu"),
            WorldCallerJurisdiction::Fedramp => prop_assert_eq!(tag, "fedramp"),
        }
    }
}
