#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_groups::encryption::{
    DATASCHEME, SCHEME_V1, SchemeError, Session, key_bundle, negotiate, new_keys, registry,
};
use id_groups::groups::{Policy, Scheme};
use p2panda_core::SigningKey;
use p2panda_encryption::crypto::Rng;
use p2panda_encryption::crypto::x25519::SecretKey as IdentitySecret;
use p2panda_encryption::key_bundle::Lifetime;

#[test]
fn negotiate_accepts_datascheme_v1_and_refuses_others() {
    assert_eq!(DATASCHEME, "datascheme");
    assert_eq!(SCHEME_V1, 1);

    assert!(matches!(
        negotiate(&Policy::default()),
        Err(SchemeError::NoScheme)
    ));

    let v0 = Policy {
        scheme: Some(Scheme {
            name: DATASCHEME.to_owned(),
            version: 0,
        }),
        ..Policy::default()
    };
    assert!(matches!(
        negotiate(&v0),
        Err(SchemeError::UnsupportedScheme { ref name, version: 0 }) if name == DATASCHEME
    ));

    let other = Policy {
        scheme: Some(Scheme {
            name: "mls".to_owned(),
            version: 1,
        }),
        ..Policy::default()
    };
    assert!(matches!(
        negotiate(&other),
        Err(SchemeError::UnsupportedScheme { ref name, version: 1 }) if name == "mls"
    ));

    let valid = Policy {
        scheme: Some(Scheme {
            name: DATASCHEME.to_owned(),
            version: SCHEME_V1,
        }),
        ..Policy::default()
    };
    assert_eq!(negotiate(&valid).expect("v1"), SCHEME_V1);
}

#[test]
fn session_init_starts_unwelcomed_with_empty_epochs_and_members() {
    let rng = Rng::default();
    let vk = SigningKey::from_bytes(&[1u8; 32]).verifying_key();
    let id = IdentitySecret::from_rng(&rng).expect("id");
    let km = new_keys(&id, Lifetime::default(), &rng).expect("km");
    let reg = registry(&[(vk, key_bundle(&km).expect("bundle"))]).expect("reg");

    assert!(matches!(
        Session::init(vk, km.clone(), reg.clone(), &Policy::default()),
        Err(SchemeError::NoScheme)
    ));

    let valid = Policy {
        scheme: Some(Scheme {
            name: DATASCHEME.to_owned(),
            version: SCHEME_V1,
        }),
        ..Policy::default()
    };
    let session = Session::init(vk, km, reg, &valid).expect("init");
    assert!(!session.is_welcomed());
    assert_eq!(session.epoch(), None);
    assert_eq!(session.epoch_count(), 0);
    assert!(session.epoch_set().is_empty());
    assert!(session.members().expect("members").is_empty());
    assert!(session.stalled_delivery().is_empty());
    assert!(session.request_history().is_none());
}
