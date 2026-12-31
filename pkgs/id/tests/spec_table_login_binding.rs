#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `login_binding` account pointers, custody tokens,
//! binding registry lifecycle, history replay, and challenge issuance (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/login_binding.rs`:
//! - Constants: `BINDING_DOMAIN = "id/login-binding/v1"`,
//!   `CHALLENGE_DOMAIN = "id/login-challenge/v1"`, `STATEMENT_VERSION = 1`,
//!   `MAX_TEXT_BYTES = 256`, `MAX_SCOPE_ENTRIES = 32`, `MAX_OUTSTANDING_CHALLENGES = 4096`,
//!   `MAX_BINDING_HISTORY_RECORDS = 100_000`, `NONCE_LEN = 32`.
//! - `AuthAccount::oidc` length-prefixes issuer before hashing `(issuer, subject)` so
//!   `("a", "bc")` and `("ab", "c")` never collide; empty or >256-byte fields are rejected.
//! - `BindingRegistry::enrol` requires matching `AuthenticatedAccount`, generation `1`,
//!   `prev: None`, and `authority: None`; `update` requires `generation == current + 1`,
//!   `prev == Some(current.statement_hash)`, and either `CurrentKey` or an accepted
//!   `RecoveryThreshold` proof.
//! - `ChallengeIssuer` rejects unbound accounts and zero TTL, consumes nonces on first
//!   `verify` attempt (one-shot), and enforces `issued_at <= now < expires_at`.

use ed25519_dalek::SigningKey;
use id_core::login_binding::{
    AuthAccount, AuthenticatedAccount, BINDING_DOMAIN, BindingAuthority, BindingError,
    BindingRegistry, BindingStatement, CHALLENGE_DOMAIN, Challenge, ChallengeIssuer,
    ChallengePurpose, ChallengeResponse, CustodyProfile, MAX_BINDING_HISTORY_RECORDS,
    MAX_OUTSTANDING_CHALLENGES, MAX_SCOPE_ENTRIES, MAX_TEXT_BYTES, NONCE_LEN, NoRecoveryThreshold,
    RecoveryThreshold, STATEMENT_VERSION, SignedBinding, StoredBinding, VerifiedChallenge,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

struct AcceptTagProof(&'static [u8]);

impl RecoveryThreshold for AcceptTagProof {
    fn authorises(&self, _: &AuthAccount, _: &[u8; 32], proof: &[u8]) -> bool {
        proof == self.0
    }
}

#[test]
fn spec_table_login_binding_constants_accounts_and_custody_tokens() {
    assert_eq!(BINDING_DOMAIN, "id/login-binding/v1");
    assert_eq!(CHALLENGE_DOMAIN, "id/login-challenge/v1");
    assert_eq!(STATEMENT_VERSION, 1);
    assert_eq!(MAX_TEXT_BYTES, 256);
    assert_eq!(MAX_SCOPE_ENTRIES, 32);
    assert_eq!(MAX_OUTSTANDING_CHALLENGES, 4096);
    assert_eq!(MAX_BINDING_HISTORY_RECORDS, 100_000);
    assert_eq!(NONCE_LEN, 32);

    assert_eq!(CustodyProfile::ServiceHeld.token(), "a-service-held");
    assert_eq!(CustodyProfile::UserHeld.token(), "b-user-held");
    assert_eq!(CustodyProfile::SecurityCode.token(), "c-security-code");
    assert_eq!(CustodyProfile::PseudoLogin.token(), "d-pseudo-login");

    // OIDC length-prefixed subject hash prevents boundary collisions
    let a = AuthAccount::oidc("https://idp.a", "bc").unwrap();
    let b = AuthAccount::oidc("https://idp.ab", "c").unwrap();
    assert_ne!(a, b);
    assert_eq!(AuthAccount::from_wire(&a.to_wire()).unwrap(), a);

    let opq = AuthAccount::opaque("acct-001").unwrap();
    assert_eq!(AuthAccount::from_wire(&opq.to_wire()).unwrap(), opq);

    // Empty and over-long text fields rejected
    let long = "x".repeat(MAX_TEXT_BYTES + 1);
    assert!(matches!(
        AuthAccount::oidc("", "sub"),
        Err(BindingError::Field {
            field: "issuer",
            ..
        })
    ));
    assert!(matches!(
        AuthAccount::oidc("https://idp", ""),
        Err(BindingError::Field {
            field: "subject",
            ..
        })
    ));
    assert!(matches!(
        AuthAccount::opaque(""),
        Err(BindingError::Field {
            field: "account_id",
            ..
        })
    ));
    assert!(matches!(
        AuthAccount::opaque(&long),
        Err(BindingError::Field {
            field: "account_id",
            ..
        })
    ));
}

#[test]
fn spec_table_login_binding_registry_enrol_update_and_history_roundtrip() {
    let k1 = signing_key(1);
    let k2 = signing_key(2);
    let k3 = signing_key(3);
    let acct = AuthAccount::opaque("user-alice").unwrap();
    let other_acct = AuthAccount::opaque("user-bob").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());
    let wrong_session = AuthenticatedAccount::from_verified_login(other_acct);

    let stmt1 = BindingStatement {
        id_public_key: k1.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x11; 32],
        generation: 1,
        prev: None,
    };
    let cbor1 = stmt1.canonical_bytes().unwrap();
    assert_eq!(BindingStatement::decode(&cbor1).unwrap(), stmt1);

    // Mismatched signing key rejected on enrol
    assert!(matches!(
        SignedBinding::enrol(stmt1.clone(), &k2),
        Err(BindingError::Field {
            field: "id_public_key",
            ..
        })
    ));

    let signed1 = SignedBinding::enrol(stmt1.clone(), &k1).unwrap();
    assert_eq!(
        SignedBinding::from_wire(&signed1.to_wire()).unwrap(),
        signed1
    );

    let mut reg = BindingRegistry::new();

    // Account mismatch rejected
    assert_eq!(
        reg.enrol(&wrong_session, signed1.clone()),
        Err(BindingError::AccountMismatch)
    );

    // Valid enrol succeeds and stores binding
    let stored1 = reg.enrol(&session, signed1.clone()).unwrap().clone();
    assert_eq!(reg.bound_key(&acct), Some(k1.verifying_key().to_bytes()));
    assert_eq!(
        StoredBinding::from_wire(&stored1.to_wire()).unwrap(),
        stored1
    );

    // Duplicate enrol rejected
    assert_eq!(
        reg.enrol(&session, signed1),
        Err(BindingError::AlreadyBound)
    );

    // Update via CurrentKey (k1 -> k2)
    let stmt2 = BindingStatement {
        id_public_key: k2.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x22; 32],
        generation: 2,
        prev: Some(stored1.statement_hash),
    };

    // Wrong authority key (k3 instead of k1) rejected
    let bad_auth = SignedBinding::update(stmt2.clone(), &k2, &k3).unwrap();
    assert_eq!(
        reg.update(bad_auth, &NoRecoveryThreshold),
        Err(BindingError::WrongAuthorityKey)
    );

    // Out-of-sequence generation rejected
    let mut bad_seq_stmt = stmt2.clone();
    bad_seq_stmt.generation = 3;
    let bad_seq = SignedBinding::update(bad_seq_stmt, &k2, &k1).unwrap();
    assert_eq!(
        reg.update(bad_seq, &NoRecoveryThreshold),
        Err(BindingError::OutOfSequence)
    );

    // Valid CurrentKey update succeeds
    let signed2 = SignedBinding::update(stmt2, &k2, &k1).unwrap();
    let stored2 = reg.update(signed2, &NoRecoveryThreshold).unwrap().clone();
    assert_eq!(reg.bound_key(&acct), Some(k2.verifying_key().to_bytes()));

    // Update via RecoveryThreshold (k2 -> k3)
    let stmt3 = BindingStatement {
        id_public_key: k3.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::SecurityCode,
        recovery_commitment: [0x33; 32],
        generation: 3,
        prev: Some(stored2.statement_hash),
    };
    let mut signed3 = SignedBinding::enrol(stmt3, &k3).unwrap();
    signed3.authority = Some(BindingAuthority::Recovery(b"valid-quorum-proof".to_vec()));

    // Rejected by NoRecoveryThreshold
    assert_eq!(
        reg.update(signed3.clone(), &NoRecoveryThreshold),
        Err(BindingError::RecoveryRejected)
    );

    // Accepted by matching RecoveryThreshold
    let verifier = AcceptTagProof(b"valid-quorum-proof");
    reg.update(signed3, &verifier).unwrap();
    assert_eq!(reg.bound_key(&acct), Some(k3.verifying_key().to_bytes()));

    // Persisted history bytes replay to identical state
    let history = reg.history_bytes().unwrap();
    let replayed = BindingRegistry::from_history_bytes(&history, &verifier).unwrap();
    assert_eq!(
        replayed.bound_key(&acct),
        Some(k3.verifying_key().to_bytes())
    );
    assert_eq!(replayed.binding(&acct).unwrap().statement.generation, 3);
}

#[test]
fn spec_table_login_binding_challenge_issuer_lifecycle_and_wire() {
    assert!(matches!(
        ChallengeIssuer::new("", 60),
        Err(BindingError::Field {
            field: "audience",
            ..
        })
    ));
    assert!(matches!(
        ChallengeIssuer::new("https://auth.example", 0),
        Err(BindingError::Field {
            field: "ttl_secs",
            ..
        })
    ));

    let k1 = signing_key(7);
    let k_wrong = signing_key(8);
    let acct = AuthAccount::oidc("https://idp.example", "sub-7").unwrap();
    let unbound = AuthAccount::opaque("unbound-user").unwrap();
    let session = AuthenticatedAccount::from_verified_login(acct.clone());

    let mut reg = BindingRegistry::new();
    let stmt = BindingStatement {
        id_public_key: k1.verifying_key().to_bytes(),
        account: acct.clone(),
        custody: CustodyProfile::UserHeld,
        recovery_commitment: [0x55; 32],
        generation: 1,
        prev: None,
    };
    reg.enrol(&session, SignedBinding::enrol(stmt, &k1).unwrap())
        .unwrap();

    let mut issuer = ChallengeIssuer::new("https://auth.example", 30).unwrap();
    assert_eq!(issuer.outstanding(), 0);

    // Unbound account cannot be issued a challenge
    assert_eq!(
        issuer.issue(&reg, &unbound, ChallengePurpose::LoginAcceptance, 1_000),
        Err(BindingError::NotBound)
    );

    // Valid issue, wire roundtrip, and verify
    let purpose = ChallengePurpose::DeviceEnrolment {
        device_key: k_wrong.verifying_key().to_bytes(),
        scope: vec!["world:alpha:read".to_owned()],
    };
    assert_eq!(
        ChallengePurpose::from_wire(&purpose.to_wire()).unwrap(),
        purpose
    );

    let challenge = issuer.issue(&reg, &acct, purpose, 1_000).unwrap();
    assert_eq!(issuer.outstanding(), 1);
    assert_eq!(
        Challenge::from_wire(&challenge.to_wire()).unwrap(),
        challenge
    );

    let resp = challenge.sign(&k1).unwrap();
    assert_eq!(ChallengeResponse::from_wire(&resp.to_wire()).unwrap(), resp);

    let verified = issuer.verify(&reg, &resp, 1_010).unwrap();
    assert_eq!(verified.signer, k1.verifying_key().to_bytes());
    assert_eq!(
        VerifiedChallenge::from_wire(&verified.to_wire()).unwrap(),
        verified
    );
    assert_eq!(issuer.outstanding(), 0);

    // Replay of consumed nonce rejected as UnknownChallenge
    assert_eq!(
        issuer.verify(&reg, &resp, 1_011),
        Err(BindingError::UnknownChallenge)
    );

    // Expired at exact expires_at boundary (1_000 + 30 = 1_030)
    let ch_exp = issuer
        .issue(&reg, &acct, ChallengePurpose::PasswordReplacement, 1_000)
        .unwrap();
    let resp_exp = ch_exp.sign(&k1).unwrap();
    assert_eq!(
        issuer.verify(&reg, &resp_exp, 1_030),
        Err(BindingError::Expired)
    );

    // Wrong signer rejected as BadSignature and consumes nonce
    let ch_bad = issuer
        .issue(&reg, &acct, ChallengePurpose::LoginAcceptance, 2_000)
        .unwrap();
    let resp_bad = ch_bad.sign(&k_wrong).unwrap();
    assert_eq!(
        issuer.verify(&reg, &resp_bad, 2_005),
        Err(BindingError::BadSignature { which: "challenge" })
    );
    assert_eq!(issuer.outstanding(), 0);
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}
fn statement(
    id_key: &SigningKey,
    account: AuthAccount,
    custody: CustodyProfile,
    generation: u64,
    prev: Option<[u8; 32]>,
) -> BindingStatement {
    BindingStatement {
        id_public_key: id_key.verifying_key().to_bytes(),
        account,
        custody,
        recovery_commitment: [0xaa; 32],
        generation,
        prev,
    }
}
#[test]
fn table_constants_auth_account_and_custody_tokens() {
    assert_eq!(BINDING_DOMAIN, "id/login-binding/v1");
    assert_eq!(CHALLENGE_DOMAIN, "id/login-challenge/v1");
    assert_eq!(STATEMENT_VERSION, 1);
    assert_eq!(MAX_TEXT_BYTES, 256);
    assert_eq!(MAX_SCOPE_ENTRIES, 32);
    assert_eq!(MAX_OUTSTANDING_CHALLENGES, 4096);
    assert_eq!(NONCE_LEN, 32);

    assert_eq!(CustodyProfile::ServiceHeld.token(), "a-service-held");
    assert_eq!(CustodyProfile::UserHeld.token(), "b-user-held");
    assert_eq!(CustodyProfile::SecurityCode.token(), "c-security-code");
    assert_eq!(CustodyProfile::PseudoLogin.token(), "d-pseudo-login");

    // Empty issuer/subject/account_id are rejected.
    assert!(AuthAccount::oidc("", "sub-1").is_err());
    assert!(AuthAccount::oidc("https://idp.example", "").is_err());
    assert!(AuthAccount::opaque("").is_err());

    // OIDC subject hashing is deterministic and domain-separated across issuers.
    let a1 = AuthAccount::oidc("https://idp1.example", "alice").unwrap();
    let a2 = AuthAccount::oidc("https://idp1.example", "alice").unwrap();
    let a3 = AuthAccount::oidc("https://idp2.example", "alice").unwrap();
    assert_eq!(a1, a2);
    assert_ne!(a1, a3);
}
#[test]
fn table_binding_statement_canonical_roundtrip_and_registry_lifecycle() {
    let k1 = key(1);
    let k2 = key(2);
    let account = AuthAccount::opaque("alice@example.org").unwrap();
    let other_account = AuthAccount::opaque("bob@example.org").unwrap();

    let stmt1 = statement(&k1, account.clone(), CustodyProfile::UserHeld, 1, None);
    let bytes1 = stmt1.canonical_bytes().unwrap();
    let decoded1 = BindingStatement::decode(&bytes1).unwrap();
    assert_eq!(decoded1, stmt1);
    let hash1 = stmt1.hash().unwrap();

    let mut registry = BindingRegistry::new();
    let signed1 = SignedBinding::enrol(stmt1, &k1).unwrap();

    // Enrolment with mismatched authenticated session fails with AccountMismatch.
    let wrong_session = AuthenticatedAccount::from_verified_login(other_account);
    assert_eq!(
        registry.enrol(&wrong_session, signed1.clone()),
        Err(BindingError::AccountMismatch)
    );

    // Matching session enrols successfully.
    let session = AuthenticatedAccount::from_verified_login(account.clone());
    let stored = registry.enrol(&session, signed1.clone()).unwrap();
    assert_eq!(stored.statement_hash, hash1);
    assert_eq!(
        registry.bound_key(&account),
        Some(k1.verifying_key().to_bytes())
    );

    // Re-enrolling an already bound account fails with AlreadyBound.
    assert_eq!(
        registry.enrol(&session, signed1),
        Err(BindingError::AlreadyBound)
    );

    // Key rotation authorized by current bound key updates generation to 2.
    let stmt2 = statement(
        &k2,
        account.clone(),
        CustodyProfile::UserHeld,
        2,
        Some(hash1),
    );
    let signed2 = SignedBinding::update(stmt2, &k2, &k1).unwrap();
    registry.update(signed2, &NoRecoveryThreshold).unwrap();
    assert_eq!(
        registry.bound_key(&account),
        Some(k2.verifying_key().to_bytes())
    );

    // History round-trip replays into an identical bound key.
    let history = registry.history_bytes().unwrap();
    let replayed = BindingRegistry::from_history_bytes(&history, &NoRecoveryThreshold).unwrap();
    assert_eq!(
        replayed.bound_key(&account),
        Some(k2.verifying_key().to_bytes())
    );
}
#[test]
fn table_challenge_issuer_verify_expiry_wrong_key_and_replay() {
    let k1 = key(11);
    let wrong_key = key(12);
    let account = AuthAccount::oidc("https://idp.example", "user-42").unwrap();
    let unbound = AuthAccount::opaque("nobody").unwrap();

    let mut registry = BindingRegistry::new();
    let stmt = statement(&k1, account.clone(), CustodyProfile::UserHeld, 1, None);
    let session = AuthenticatedAccount::from_verified_login(account.clone());
    registry
        .enrol(&session, SignedBinding::enrol(stmt, &k1).unwrap())
        .unwrap();

    let mut issuer = ChallengeIssuer::new("https://app.example", 60).unwrap();

    // Issuing for an unbound account fails with NotBound.
    assert_eq!(
        issuer.issue(
            &registry,
            &unbound,
            ChallengePurpose::LoginAcceptance,
            1_000
        ),
        Err(BindingError::NotBound)
    );

    // Valid challenge verifies once, then replay fails with UnknownChallenge.
    let ch1 = issuer
        .issue(
            &registry,
            &account,
            ChallengePurpose::LoginAcceptance,
            1_000,
        )
        .unwrap();
    assert_eq!(issuer.outstanding(), 1);
    let resp1 = ch1.sign(&k1).unwrap();
    let verified = issuer.verify(&registry, &resp1, 1_010).unwrap();
    assert_eq!(verified.signer, k1.verifying_key().to_bytes());
    assert_eq!(issuer.outstanding(), 0);
    assert_eq!(
        issuer.verify(&registry, &resp1, 1_011),
        Err(BindingError::UnknownChallenge)
    );

    // Expired challenge is rejected (now >= expires_at).
    let ch2 = issuer
        .issue(
            &registry,
            &account,
            ChallengePurpose::PasswordReplacement,
            2_000,
        )
        .unwrap();
    let resp2 = ch2.sign(&k1).unwrap();
    assert_eq!(
        issuer.verify(&registry, &resp2, 2_060),
        Err(BindingError::Expired)
    );

    // Wrong signing key is rejected and consumes the nonce.
    let ch3 = issuer
        .issue(
            &registry,
            &account,
            ChallengePurpose::LoginAcceptance,
            3_000,
        )
        .unwrap();
    let bad_resp = ch3.sign(&wrong_key).unwrap();
    assert!(matches!(
        issuer.verify(&registry, &bad_resp, 3_005),
        Err(BindingError::BadSignature { .. })
    ));
    assert_eq!(issuer.outstanding(), 0);
}
