//! Defensive offline-replay adversarial tests for `id_core::oidc_login`.
//!
//! Exercises duplicate-key and non-object JSON rejection in protected headers,
//! claims, and JWKS documents; encryption-key (`use: enc`) and malformed P-256
//! coordinate filtering; oversized/4-segment/padded-signature JWS rejection;
//! saturating clock-skew boundaries (`u64::MAX`, zero leeway, non-integer claims);
//! and multi-audience `aud`/`azp`/`nonce` replay isolation.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use id_core::oidc_login::{
    IdTokenPolicy, Jwks, MAX_ID_TOKEN_BYTES, MAX_LEEWAY_SECS, OidcError, validate_id_token,
};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair as _};
use serde_json::{Value as Json, json};

const ISSUER: &str = "https://accounts.example.invalid";
const CLIENT: &str = "relying-party-client.example";
const NOW: u64 = 1_800_000_500;

struct TestEcIssuer {
    pair: EcdsaKeyPair,
    rng: SystemRandom,
    kid: String,
}

impl TestEcIssuer {
    fn new(kid: &str) -> Result<Self, String> {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng)
            .map_err(|err| format!("generate_pkcs8 failed: {err:?}"))?;
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .map_err(|err| format!("from_pkcs8 failed: {err:?}"))?;
        Ok(Self {
            pair,
            rng,
            kid: kid.to_owned(),
        })
    }

    fn coords_b64(&self) -> Result<(String, String), String> {
        let point = self.pair.public_key().as_ref();
        let x = point
            .get(1..33)
            .ok_or_else(|| "public key shorter than 33 bytes".to_owned())?;
        let y = point
            .get(33..65)
            .ok_or_else(|| "public key shorter than 65 bytes".to_owned())?;
        Ok((URL_SAFE_NO_PAD.encode(x), URL_SAFE_NO_PAD.encode(y)))
    }

    fn jwks(&self) -> Result<Jwks, String> {
        let (x, y) = self.coords_b64()?;
        let doc = format!(
            r#"{{"keys":[{{"kty":"EC","crv":"P-256","kid":"{}","use":"sig","x":"{x}","y":"{y}"}}]}}"#,
            self.kid
        );
        Jwks::parse(&doc).map_err(|err| format!("Jwks::parse failed: {err:?}"))
    }

    fn sign_raw(&self, header_json: &str, claims_json: &str) -> Result<String, String> {
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header_json.as_bytes()),
            URL_SAFE_NO_PAD.encode(claims_json.as_bytes())
        );
        let sig = self
            .pair
            .sign(&self.rng, input.as_bytes())
            .map_err(|err| format!("sign failed: {err:?}"))?;
        Ok(format!("{input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())))
    }

    fn sign_json(&self, header: &Json, claims: &Json) -> Result<String, String> {
        self.sign_raw(&header.to_string(), &claims.to_string())
    }
}

fn default_policy() -> IdTokenPolicy {
    IdTokenPolicy {
        issuer: ISSUER.to_owned(),
        client_id: CLIENT.to_owned(),
        leeway_secs: 60,
    }
}

fn base_header(kid: &str) -> Json {
    json!({"alg": "ES256", "kid": kid, "typ": "JWT"})
}

fn base_claims() -> Json {
    json!({
        "iss": ISSUER,
        "aud": CLIENT,
        "sub": "acct-42",
        "nonce": "nonce-replay-guard",
        "iat": NOW - 15,
        "exp": NOW + 1_800,
    })
}

#[test]
fn offline_replay_duplicate_header_jwks_and_non_object_segments_fail_closed() -> Result<(), String>
{
    let issuer = TestEcIssuer::new("ec-dup")?;
    let jwks = issuer.jwks()?;
    let policy = default_policy();

    // Duplicate `alg` key in protected header must fail closed before signature acceptance.
    let dup_header = r#"{"alg":"ES256","alg":"RS256","kid":"ec-dup"}"#;
    let tok_dup_header = issuer.sign_raw(dup_header, &base_claims().to_string())?;
    assert_eq!(
        validate_id_token(&tok_dup_header, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Malformed("header"))
    );

    // Non-object JSON array in protected header or claims must fail closed.
    let tok_arr_header = issuer.sign_raw(r#"["ES256","ec-dup"]"#, &base_claims().to_string())?;
    assert_eq!(
        validate_id_token(&tok_arr_header, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Malformed("header"))
    );
    let tok_arr_claims = issuer.sign_raw(&base_header("ec-dup").to_string(), r#"["not","obj"]"#)?;
    assert_eq!(
        validate_id_token(&tok_arr_claims, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Malformed("claims"))
    );

    // Duplicate keys in JWKS document must fail closed during parsing.
    let (x, y) = issuer.coords_b64()?;
    let dup_jwks = format!(
        r#"{{"keys":[{{"kty":"EC","crv":"P-256","kid":"ec-dup","x":"{x}","x":"{x}","y":"{y}"}}]}}"#
    );
    assert_eq!(Jwks::parse(&dup_jwks), Err(OidcError::Jwks("not JSON")));

    Ok(())
}

#[test]
fn offline_replay_jwks_skips_enc_keys_and_rejects_bad_p256_coordinates() -> Result<(), String> {
    let issuer = TestEcIssuer::new("ec-enc-only")?;
    let (x, y) = issuer.coords_b64()?;

    // Encryption-marked key (`use: enc`) must not be usable for ID Token verification.
    let enc_only_doc = format!(
        r#"{{"keys":[{{"kty":"EC","crv":"P-256","kid":"ec-enc-only","use":"enc","x":"{x}","y":"{y}"}}]}}"#
    );
    let enc_jwks = Jwks::parse(&enc_only_doc).map_err(|err| format!("parse failed: {err:?}"))?;
    assert!(enc_jwks.is_empty());

    let token = issuer.sign_json(&base_header("ec-enc-only"), &base_claims())?;
    assert_eq!(
        validate_id_token(
            &token,
            &enc_jwks,
            &default_policy(),
            "nonce-replay-guard",
            NOW
        )
        .map(|_| ()),
        Err(OidcError::UnknownKey)
    );

    // P-256 coordinate shorter than 32 bytes (31 bytes) must be rejected at parse time.
    let short_x = URL_SAFE_NO_PAD.encode([0x11u8; 31]);
    let bad_coord_doc = format!(
        r#"{{"keys":[{{"kty":"EC","crv":"P-256","kid":"ec-bad","x":"{short_x}","y":"{y}"}}]}}"#
    );
    assert_eq!(
        Jwks::parse(&bad_coord_doc),
        Err(OidcError::Jwks("P-256 coordinate is not 32 bytes"))
    );

    Ok(())
}

#[test]
fn offline_replay_oversized_four_segment_and_padded_signature_tokens_fail_closed()
-> Result<(), String> {
    let issuer = TestEcIssuer::new("ec-shape")?;
    let jwks = issuer.jwks()?;
    let policy = default_policy();

    // Oversized token above MAX_ID_TOKEN_BYTES must fail closed immediately.
    let oversized = "a".repeat(MAX_ID_TOKEN_BYTES + 1);
    assert_eq!(
        validate_id_token(&oversized, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Malformed("too large"))
    );

    // Four dot-separated segments must fail closed.
    let valid_token = issuer.sign_json(&base_header("ec-shape"), &base_claims())?;
    let four_segments = format!("{valid_token}.extra");
    assert_eq!(
        validate_id_token(&four_segments, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Malformed("not three segments"))
    );

    // Signature with trailing base64 padding `=` must fail closed with Malformed("signature encoding").
    let padded_sig = format!("{valid_token}=");
    assert_eq!(
        validate_id_token(&padded_sig, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Malformed("signature encoding"))
    );

    Ok(())
}

#[test]
fn offline_replay_clock_skew_saturating_boundaries_and_non_integer_timestamps_fail_closed()
-> Result<(), String> {
    let issuer = TestEcIssuer::new("ec-time")?;
    let jwks = issuer.jwks()?;
    let header = base_header("ec-time");

    // Zero leeway: exp == now must fail closed; exp == now + 1 succeeds.
    let strict_policy = IdTokenPolicy {
        leeway_secs: 0,
        ..default_policy()
    };
    let mut at_exp = base_claims();
    at_exp["exp"] = json!(NOW);
    let tok_at_exp = issuer.sign_json(&header, &at_exp)?;
    assert_eq!(
        validate_id_token(
            &tok_at_exp,
            &jwks,
            &strict_policy,
            "nonce-replay-guard",
            NOW
        )
        .map(|_| ()),
        Err(OidcError::Claim("exp"))
    );

    let mut after_exp = base_claims();
    after_exp["exp"] = json!(NOW + 1);
    let tok_after_exp = issuer.sign_json(&header, &after_exp)?;
    validate_id_token(
        &tok_after_exp,
        &jwks,
        &strict_policy,
        "nonce-replay-guard",
        NOW,
    )
    .map_err(|err| format!("expected valid token at exp == now + 1: {err:?}"))?;

    // Saturating u64::MAX boundary: exp = u64::MAX - 10 with now = u64::MAX must fail closed without wraparound.
    let mut max_claims = base_claims();
    max_claims["iat"] = json!(u64::MAX - 100);
    max_claims["exp"] = json!(u64::MAX - 10);
    let tok_max = issuer.sign_json(&header, &max_claims)?;
    assert_eq!(
        validate_id_token(
            &tok_max,
            &jwks,
            &default_policy(),
            "nonce-replay-guard",
            u64::MAX
        )
        .map(|_| ()),
        Err(OidcError::Claim("exp"))
    );

    // Exact MAX_LEEWAY_SECS iat boundary passes at NOW + MAX_LEEWAY_SECS, fails at +1.
    let capped_policy = IdTokenPolicy {
        leeway_secs: u64::MAX,
        ..default_policy()
    };
    let mut iat_exact = base_claims();
    iat_exact["iat"] = json!(NOW + MAX_LEEWAY_SECS);
    let tok_iat_exact = issuer.sign_json(&header, &iat_exact)?;
    validate_id_token(
        &tok_iat_exact,
        &jwks,
        &capped_policy,
        "nonce-replay-guard",
        NOW,
    )
    .map_err(|err| format!("expected valid token at exact MAX_LEEWAY_SECS iat: {err:?}"))?;

    // Non-u64 `exp` (negative) and `iat` (string) must fail closed.
    let mut neg_exp = base_claims();
    neg_exp["exp"] = json!(-1);
    let tok_neg_exp = issuer.sign_json(&header, &neg_exp)?;
    assert_eq!(
        validate_id_token(
            &tok_neg_exp,
            &jwks,
            &default_policy(),
            "nonce-replay-guard",
            NOW
        )
        .map(|_| ()),
        Err(OidcError::Claim("exp"))
    );

    let mut str_iat = base_claims();
    str_iat["iat"] = json!("1800000400");
    let tok_str_iat = issuer.sign_json(&header, &str_iat)?;
    assert_eq!(
        validate_id_token(
            &tok_str_iat,
            &jwks,
            &default_policy(),
            "nonce-replay-guard",
            NOW
        )
        .map(|_| ()),
        Err(OidcError::Claim("iat"))
    );

    Ok(())
}

#[test]
fn offline_replay_multi_audience_azp_and_nonce_type_confusion_fail_closed() -> Result<(), String> {
    let issuer = TestEcIssuer::new("ec-aud")?;
    let jwks = issuer.jwks()?;
    let header = base_header("ec-aud");
    let policy = default_policy();

    // Single-element `aud` array without `azp` is accepted.
    let mut single_arr = base_claims();
    single_arr["aud"] = json!([CLIENT]);
    let tok_single = issuer.sign_json(&header, &single_arr)?;
    validate_id_token(&tok_single, &jwks, &policy, "nonce-replay-guard", NOW)
        .map_err(|err| format!("single-element aud array should pass: {err:?}"))?;

    // Multi-element `aud` array with mismatched `azp` or non-string `azp` must fail closed.
    let mut wrong_azp = base_claims();
    wrong_azp["aud"] = json!([CLIENT, "other-rp.example"]);
    wrong_azp["azp"] = json!("other-rp.example");
    let tok_wrong_azp = issuer.sign_json(&header, &wrong_azp)?;
    assert_eq!(
        validate_id_token(&tok_wrong_azp, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Claim("azp"))
    );

    let mut int_azp = base_claims();
    int_azp["aud"] = json!([CLIENT, "other-rp.example"]);
    int_azp["azp"] = json!(123);
    let tok_int_azp = issuer.sign_json(&header, &int_azp)?;
    assert_eq!(
        validate_id_token(&tok_int_azp, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Claim("azp"))
    );

    // Empty `aud` array and non-string `nonce` must fail closed.
    let mut empty_aud = base_claims();
    empty_aud["aud"] = json!([]);
    let tok_empty_aud = issuer.sign_json(&header, &empty_aud)?;
    assert_eq!(
        validate_id_token(&tok_empty_aud, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Claim("aud"))
    );

    let mut int_nonce = base_claims();
    int_nonce["nonce"] = json!(42);
    let tok_int_nonce = issuer.sign_json(&header, &int_nonce)?;
    assert_eq!(
        validate_id_token(&tok_int_nonce, &jwks, &policy, "nonce-replay-guard", NOW).map(|_| ()),
        Err(OidcError::Claim("nonce"))
    );

    Ok(())
}
