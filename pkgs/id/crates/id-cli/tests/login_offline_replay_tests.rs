//! Defensive offline-replay verification tests for `id_cli::commands::login`.
//!
//! Covers `check_challenge`, `check_unlocked`, and `render_verified`:
//! - exact-match acceptance for purpose, account, and audience,
//! - refusal of cross-purpose, cross-account, and cross-audience challenges,
//! - key-substitution rejection and unbound handling in `check_unlocked`,
//! - replay-context fields rendered in JSON output by `render_verified`.

use ed25519_dalek::SigningKey;
use id_cli::commands::login::{check_challenge, check_unlocked, render_verified};
use id_core::login_binding::{
    AuthAccount, BindingStatement, Challenge, ChallengePurpose, CustodyProfile, StoredBinding,
    VerifiedChallenge,
};

fn opaque_account(id: &str) -> AuthAccount {
    AuthAccount::Opaque {
        account_id: id.to_owned(),
    }
}

fn sample_challenge(account: AuthAccount, audience: &str, purpose: ChallengePurpose) -> Challenge {
    Challenge {
        nonce: [7u8; 32],
        audience: audience.to_owned(),
        account,
        purpose,
        issued_at: 1_700_000_000,
        expires_at: 1_700_000_300,
    }
}

fn sample_binding(public_key: [u8; 32], account: AuthAccount) -> StoredBinding {
    StoredBinding {
        statement: BindingStatement {
            id_public_key: public_key,
            account,
            custody: CustodyProfile::UserHeld,
            recovery_commitment: [3u8; 32],
            generation: 1,
            prev: None,
        },
        statement_hash: [1u8; 32],
        self_signature: [2u8; 64],
        authority: None,
    }
}

#[test]
fn check_challenge_accepts_exact_purpose_account_and_audience() {
    let account = opaque_account("acct-alice");
    let purpose = ChallengePurpose::LoginAcceptance;
    let challenge = sample_challenge(account.clone(), "https://rp-a.example", purpose.clone());

    let result = check_challenge(&challenge, &account, "https://rp-a.example", &purpose);
    assert!(result.is_ok());
}

#[test]
fn check_challenge_rejects_mismatched_purpose() {
    let account = opaque_account("acct-alice");
    let challenge = sample_challenge(
        account.clone(),
        "https://rp-a.example",
        ChallengePurpose::PasswordReplacement,
    );

    let err_login = check_challenge(
        &challenge,
        &account,
        "https://rp-a.example",
        &ChallengePurpose::LoginAcceptance,
    );
    assert!(err_login.is_err());

    let enrol_purpose = ChallengePurpose::DeviceEnrolment {
        device_key: [9u8; 32],
        scope: vec!["world-a:read".to_owned()],
    };
    let err_enrol = check_challenge(&challenge, &account, "https://rp-a.example", &enrol_purpose);
    assert!(err_enrol.is_err());

    let enrol_challenge = sample_challenge(
        account.clone(),
        "https://rp-a.example",
        ChallengePurpose::DeviceEnrolment {
            device_key: [9u8; 32],
            scope: vec!["world-a:write".to_owned()],
        },
    );
    let err_scope = check_challenge(
        &enrol_challenge,
        &account,
        "https://rp-a.example",
        &enrol_purpose,
    );
    assert!(err_scope.is_err());
}

#[test]
fn check_challenge_rejects_mismatched_account() {
    let alice = opaque_account("acct-alice");
    let bob = opaque_account("acct-bob");
    let oidc = AuthAccount::Oidc {
        issuer: "https://idp.example".to_owned(),
        subject_hash: [5u8; 32],
    };
    let purpose = ChallengePurpose::LoginAcceptance;
    let challenge = sample_challenge(alice, "https://rp-a.example", purpose.clone());

    assert!(check_challenge(&challenge, &bob, "https://rp-a.example", &purpose).is_err());
    assert!(check_challenge(&challenge, &oidc, "https://rp-a.example", &purpose).is_err());
}

#[test]
fn check_challenge_rejects_mismatched_audience() {
    let account = opaque_account("acct-alice");
    let purpose = ChallengePurpose::LoginAcceptance;
    let challenge = sample_challenge(account.clone(), "https://rp-a.example", purpose.clone());

    let result = check_challenge(&challenge, &account, "https://rp-b.example", &purpose);
    assert!(result.is_err());
}

#[test]
fn check_unlocked_matches_bound_key_and_rejects_substitution()
-> Result<(), Box<dyn std::error::Error>> {
    let key_a = SigningKey::from_bytes(&[11u8; 32]);
    let key_b = SigningKey::from_bytes(&[22u8; 32]);
    let binding = sample_binding(
        key_a.verifying_key().to_bytes(),
        opaque_account("acct-alice"),
    );

    assert!(!check_unlocked(None, &key_a)?);
    assert!(check_unlocked(Some(&binding), &key_a)?);
    assert!(check_unlocked(Some(&binding), &key_b).is_err());
    Ok(())
}

#[test]
fn render_verified_json_includes_replay_context_fields() -> Result<(), Box<dyn std::error::Error>> {
    let account = opaque_account("acct-alice");
    let purpose = ChallengePurpose::DeviceEnrolment {
        device_key: [4u8; 32],
        scope: vec!["world-a:read".to_owned()],
    };
    let verified = VerifiedChallenge {
        challenge: sample_challenge(account, "https://rp-a.example", purpose),
        signer: [8u8; 32],
    };

    let rendered = render_verified(&verified, true);
    let parsed: serde_json::Value = serde_json::from_str(&rendered)?;
    assert_eq!(parsed["audience"], "https://rp-a.example");
    assert_eq!(parsed["issued_at"], 1_700_000_000u64);
    assert_eq!(parsed["expires_at"], 1_700_000_300u64);
    assert_eq!(parsed["scope"], serde_json::json!(["world-a:read"]));
    assert!(parsed["device_key"].is_string());
    assert!(parsed["signer"].is_string());
    assert!(parsed["account"].is_string());
    assert!(parsed["purpose"].is_string());
    Ok(())
}
