#![cfg(feature = "id")]

use fleet::id_key::{KeyError, KeySource, NODE_ID_ENV, SECRET_ENV, STAMP_FIELD, SessionKey};

#[test]
fn id_key_constants_and_deterministic_hex_import() {
    assert_eq!(NODE_ID_ENV, "FLEET_ID_NODE_ID");
    assert_eq!(SECRET_ENV, "FLEET_ID_SECRET");
    assert_eq!(STAMP_FIELD, "fleet_node_id");

    let hex_secret = "11".repeat(32);
    let k1 = SessionKey::from_secret_hex(&hex_secret).expect("valid 64-char hex secret");
    let k2 = SessionKey::from_secret_hex(&hex_secret).expect("same secret");
    assert_eq!(k1.source(), KeySource::CallerSupplied);
    assert_eq!(k1.node_id_hex(), k2.node_id_hex());
    assert_eq!(k1.node_id_hex().len(), 64);

    let stamp = k1.stamp_json();
    assert_eq!(stamp[STAMP_FIELD].as_str(), Some(k1.node_id_hex().as_str()));
    assert!(!stamp.to_string().contains(&hex_secret));
}

#[test]
fn ephemeral_generation_is_unique_and_bad_hex_fails() {
    let a = SessionKey::generate().expect("ephemeral key a");
    let b = SessionKey::generate().expect("ephemeral key b");
    assert_eq!(a.source(), KeySource::Ephemeral);
    assert_ne!(a.node_id_hex(), b.node_id_hex());

    assert!(matches!(
        SessionKey::from_secret_hex("abcd"),
        Err(KeyError::BadSecretForm)
    ));
    assert!(matches!(
        SessionKey::from_secret_hex(&"zz".repeat(32)),
        Err(KeyError::BadSecretForm)
    ));
}
