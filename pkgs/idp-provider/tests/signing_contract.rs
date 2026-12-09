#![allow(clippy::unwrap_used, clippy::expect_used)]

use idp_provider::signing::TokenSigner;
use rand_core::OsRng;
use rsa::RsaPrivateKey;
use serde_json::json;

#[test]
fn token_signer_signs_verifies_and_validates_key_sets() {
    let key1 = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
    let key2 = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();

    assert!(TokenSigner::from_keys(vec![], "k1").is_err());
    assert!(TokenSigner::from_keys(vec![("k1".to_owned(), key1.clone())], "missing").is_err());
    assert!(
        TokenSigner::from_keys(
            vec![("k1".to_owned(), key1.clone()), ("k1".to_owned(), key2.clone())],
            "k1"
        )
        .is_err()
    );

    let signer = TokenSigner::from_keys(
        vec![("k1".to_owned(), key1.clone()), ("k2".to_owned(), key2)],
        "k2",
    )
    .unwrap();
    assert_eq!(signer.kid(), "k2");
    assert_eq!(signer.kids(), vec!["k1", "k2"]);

    let (n, e) = signer.public_components();
    assert!(!n.is_empty());
    assert!(!e.is_empty());
    assert!(signer.public_components_for("k1").is_some());
    assert!(signer.public_components_for("missing").is_none());

    let claims = json!({
        "sub": "acct-1",
        "iss": "https://idp.example",
        "exp": 4_102_444_800u64,
    });
    let jwt = signer.sign_jwt(&claims).unwrap();
    let verified = signer.verify_jwt(&jwt).unwrap();
    assert_eq!(verified["sub"], "acct-1");

    // A single-key signer with the old key cannot verify a token signed by k2.
    let old_only = TokenSigner::new(key1, "k1");
    assert!(old_only.verify_jwt(&jwt).is_err());
}
