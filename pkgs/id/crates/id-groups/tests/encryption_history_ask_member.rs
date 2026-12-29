#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_groups::encryption::history::{HistoryError, HistoryMode, ask_member};
use p2panda_encryption::data_scheme::group_secret::{GroupSecret, SecretBundle};

#[test]
fn welcome_bundle_keeps_all_for_full_and_newest_n_for_recent() {
    let s1 = GroupSecret::new([1u8; 32], 100);
    let s2 = GroupSecret::new([2u8; 32], 200);
    let s3 = GroupSecret::new([3u8; 32], 300);
    let bundle = SecretBundle::from_secrets(vec![s1.clone(), s2.clone(), s3.clone()]);

    let full = HistoryMode::Full.welcome_bundle(&bundle);
    assert_eq!(full.len(), 3);
    assert!(full.contains(&s1.id()));
    assert!(full.contains(&s2.id()));
    assert!(full.contains(&s3.id()));

    let recent = HistoryMode::Recent(2).welcome_bundle(&bundle);
    assert_eq!(recent.len(), 2);
    assert!(!recent.contains(&s1.id()));
    assert!(recent.contains(&s2.id()));
    assert!(recent.contains(&s3.id()));
}

#[tokio::test]
async fn ask_member_reports_refused_and_timeout_errors() {
    use id_groups::encryption::{
        DATASCHEME, DeviceSets, SCHEME_V1, Session, key_bundle, key_of, new_keys, registry,
    };
    use id_groups::groups::{GroupView, Policy, Role, Scheme};
    use p2panda_core::SigningKey;
    use p2panda_encryption::crypto::Rng;
    use p2panda_encryption::crypto::x25519::SecretKey as IdentitySecret;
    use p2panda_encryption::key_bundle::Lifetime;
    use std::collections::BTreeSet;

    let rng = Rng::default();
    let alice_vk = SigningKey::from_bytes(&[1u8; 32]).verifying_key();
    let bob_vk = SigningKey::from_bytes(&[2u8; 32]).verifying_key();
    let alice_id = IdentitySecret::from_rng(&rng).expect("alice id");
    let bob_id = IdentitySecret::from_rng(&rng).expect("bob id");
    let alice_km = new_keys(&alice_id, Lifetime::default(), &rng).expect("alice km");
    let bob_km = new_keys(&bob_id, Lifetime::default(), &rng).expect("bob km");
    let reg = registry(&[
        (alice_vk, key_bundle(&alice_km).expect("b1")),
        (bob_vk, key_bundle(&bob_km).expect("b2")),
    ])
    .expect("reg");
    let policy = Policy {
        scheme: Some(Scheme {
            name: DATASCHEME.to_owned(),
            version: SCHEME_V1,
        }),
        ..Policy::default()
    };
    let mut alice = Session::init(alice_vk, alice_km, reg.clone(), &policy).expect("alice");
    let mut bob = Session::init(bob_vk, bob_km, reg, &policy).expect("bob");

    let devices = DeviceSets::new();
    let v1 = GroupView {
        policy: policy.clone(),
        members: [(key_of(alice_vk), Role::Admin)].into_iter().collect(),
        friendship: None,
        present: BTreeSet::new(),
        dissolved_by: None,
    };
    let create_env = alice.create(&v1, &devices, &rng).expect("create");
    let early = alice.send(b"early", &rng).expect("early");
    bob.process(&create_env).expect("bob create");
    bob.process(&early[0]).expect("bob withhold");

    let req = bob.request_history().expect("history request");
    let refused = ask_member(req.clone(), |_| async { None }, Duration::from_millis(50)).await;
    assert_eq!(refused, Err(HistoryError::Refused));

    let timed_out = ask_member(
        req,
        |_| async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            None
        },
        Duration::from_millis(10),
    )
    .await;
    assert_eq!(
        timed_out,
        Err(HistoryError::Timeout(Duration::from_millis(10)))
    );
}
