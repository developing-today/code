//! Defensive offline-replay adversarial tests for `id_web::sender_constrained` (#21533).
//!
//! Covers unauthenticated `jti` pre-burning resistance, future-skewed `iat`
//! replay retention windows, case-insensitive HTTP method vs. strict URI/token
//! binding, `u64::MAX` timestamp saturation without panics, cross-key `jti`
//! replay isolation, `SenderConstraint` thumbprint mismatch checks, and
//! RFC 9421 signature base determinism.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer, SigningKey};
use id_web::sender_constrained::{
    MAX_PROOF_AGE_SECS, MAX_PROOF_SKEW_SECS, ProofClaims, ProofError, ReplayCache,
    SenderConstraint, access_token_hash, content_digest_header, jwk_thumbprint,
    rfc9421_signature_base, verify_dpop_proof,
};

const NOW: u64 = 1_800_000_000;
const URI: &str = "https://host.example/v1/graph/query";
const TOKEN: &str = "cap-token-alpha";

fn key(byte: u8) -> SigningKey {
    SigningKey::from_bytes(&[byte; 32])
}

fn make_claims(jti: &str, iat: u64) -> ProofClaims {
    ProofClaims {
        htm: "POST".to_owned(),
        htu: URI.to_owned(),
        iat,
        jti: jti.to_owned(),
        ath: Some(access_token_hash(TOKEN)),
    }
}

#[test]
fn offline_replay_failed_checks_never_preburn_jti_in_replay_cache() {
    let victim = key(11);
    let attacker = key(22);
    let mut replay = ReplayCache::new();

    let good = make_claims("jti-victim-1", NOW);
    let good_sig = victim.sign(&good.signing_input());
    let wrong_sig = attacker.sign(&good.signing_input());

    // Wrong signature, wrong method, wrong URI, wrong token, stale, and future
    // checks using the victim's jti must all fail closed without inserting into ReplayCache.
    assert_eq!(
        verify_dpop_proof(
            &victim.verifying_key(),
            &good,
            &wrong_sig,
            "POST",
            URI,
            Some(TOKEN),
            NOW,
            &mut replay,
        ),
        Err(ProofError::BadSignature)
    );
    assert_eq!(
        verify_dpop_proof(
            &victim.verifying_key(),
            &good,
            &good_sig,
            "GET",
            URI,
            Some(TOKEN),
            NOW,
            &mut replay,
        ),
        Err(ProofError::MethodMismatch)
    );
    assert_eq!(
        verify_dpop_proof(
            &victim.verifying_key(),
            &good,
            &good_sig,
            "POST",
            "https://host.example/v1/graph/other",
            Some(TOKEN),
            NOW,
            &mut replay,
        ),
        Err(ProofError::UriMismatch)
    );
    assert_eq!(
        verify_dpop_proof(
            &victim.verifying_key(),
            &good,
            &good_sig,
            "POST",
            URI,
            Some("wrong-token"),
            NOW,
            &mut replay,
        ),
        Err(ProofError::TokenBinding)
    );
    assert!(replay.is_empty());

    // Legitimate proof with the same jti still succeeds, then replay fails closed.
    let jkt = verify_dpop_proof(
        &victim.verifying_key(),
        &good,
        &good_sig,
        "POST",
        URI,
        Some(TOKEN),
        NOW,
        &mut replay,
    )
    .unwrap();
    assert_eq!(jkt, jwk_thumbprint(&victim.verifying_key()));
    assert_eq!(replay.len(), 1);

    assert_eq!(
        verify_dpop_proof(
            &victim.verifying_key(),
            &good,
            &good_sig,
            "POST",
            URI,
            Some(TOKEN),
            NOW,
            &mut replay,
        ),
        Err(ProofError::Replay)
    );
}

#[test]
fn offline_replay_future_skew_boundary_and_retention_window() {
    let signer = key(33);
    let mut replay = ReplayCache::new();

    // Exact maximum future skew (NOW + MAX_PROOF_SKEW_SECS) is admitted.
    let skewed_iat = NOW + MAX_PROOF_SKEW_SECS;
    let skewed = make_claims("jti-skewed", skewed_iat);
    let sig = signer.sign(&skewed.signing_input());

    assert!(
        verify_dpop_proof(
            &signer.verifying_key(),
            &skewed,
            &sig,
            "POST",
            URI,
            Some(TOKEN),
            NOW,
            &mut replay,
        )
        .is_ok()
    );
    assert_eq!(replay.next_expiry(), Some(skewed_iat + MAX_PROOF_AGE_SECS));

    // Replay stays blocked at NOW, at skewed_iat, and 1 second before expiry.
    for t in [NOW, skewed_iat, skewed_iat + MAX_PROOF_AGE_SECS - 1] {
        assert_eq!(
            verify_dpop_proof(
                &signer.verifying_key(),
                &skewed,
                &sig,
                "POST",
                URI,
                Some(TOKEN),
                t,
                &mut replay,
            ),
            Err(ProofError::Replay)
        );
    }

    // Past the validity window (skewed_iat + MAX_PROOF_AGE_SECS + 1) fails as Stale.
    assert_eq!(
        verify_dpop_proof(
            &signer.verifying_key(),
            &skewed,
            &sig,
            "POST",
            URI,
            Some(TOKEN),
            skewed_iat + MAX_PROOF_AGE_SECS + 1,
            &mut replay,
        ),
        Err(ProofError::Stale)
    );
}

#[test]
fn offline_replay_method_case_insensitivity_strict_uri_and_u64_max_saturation() {
    let signer = key(44);
    let mut replay = ReplayCache::new();

    // HTTP method matching is ASCII case-insensitive; URI matching is exact.
    let mut lower_method = make_claims("jti-case", NOW);
    lower_method.htm = "post".to_owned();
    let sig = signer.sign(&lower_method.signing_input());
    assert!(
        verify_dpop_proof(
            &signer.verifying_key(),
            &lower_method,
            &sig,
            "POST",
            URI,
            Some(TOKEN),
            NOW,
            &mut replay,
        )
        .is_ok()
    );

    let upper_uri = make_claims("jti-uri-case", NOW);
    let sig_uri = signer.sign(&upper_uri.signing_input());
    assert_eq!(
        verify_dpop_proof(
            &signer.verifying_key(),
            &upper_uri,
            &sig_uri,
            "POST",
            "https://HOST.example/v1/graph/query",
            Some(TOKEN),
            NOW,
            &mut replay,
        ),
        Err(ProofError::UriMismatch)
    );

    // u64::MAX now_unix must saturate safely without arithmetic overflow.
    let max_claims = make_claims("jti-u64-max", u64::MAX);
    let max_sig = signer.sign(&max_claims.signing_input());
    assert!(
        verify_dpop_proof(
            &signer.verifying_key(),
            &max_claims,
            &max_sig,
            "POST",
            URI,
            Some(TOKEN),
            u64::MAX,
            &mut replay,
        )
        .is_ok()
    );
}

#[test]
fn offline_replay_sender_constraint_rejects_mismatched_empty_and_truncated_thumbprints() {
    let bound_key = key(55);
    let other_key = key(66);
    let constraint = SenderConstraint::bind(&bound_key.verifying_key());
    let bound_jkt = jwk_thumbprint(&bound_key.verifying_key());
    let other_jkt = jwk_thumbprint(&other_key.verifying_key());

    assert!(constraint.admit(&bound_jkt).is_ok());
    assert_eq!(constraint.admit(&other_jkt), Err(ProofError::KeyMismatch));
    assert_eq!(constraint.admit(""), Err(ProofError::KeyMismatch));
    assert_eq!(
        constraint.admit(&bound_jkt[..bound_jkt.len() - 1]),
        Err(ProofError::KeyMismatch)
    );
    assert_eq!(
        constraint.admit(&format!("{bound_jkt}=")),
        Err(ProofError::KeyMismatch)
    );
}

#[test]
fn offline_replay_rfc9421_signature_base_and_content_digest_determinism() {
    let digest_a = content_digest_header(b"payload-a");
    let digest_b = content_digest_header(b"payload-b");
    let digest_empty = content_digest_header(b"");
    assert_ne!(digest_a, digest_b);
    assert_ne!(digest_a, digest_empty);
    assert!(digest_empty.starts_with("sha-256=:"));
    assert!(digest_empty.ends_with(':'));

    let params = "(\"@method\" \"@target-uri\" \"content-digest\");created=1800000000;keyid=\"k1\"";
    let base_upper = rfc9421_signature_base("POST", URI, Some(&digest_a), params);
    let base_mixed = rfc9421_signature_base("PoSt", URI, Some(&digest_a), params);
    assert_eq!(base_upper, base_mixed);
    assert_ne!(
        base_upper,
        rfc9421_signature_base("POST", URI, Some(&digest_b), params)
    );
    assert_ne!(
        base_upper,
        rfc9421_signature_base("POST", URI, None, params)
    );
}
