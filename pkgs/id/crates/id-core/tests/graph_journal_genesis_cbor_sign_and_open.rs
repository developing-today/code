#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::graph::journal::{
    JournalCheckpointPolicy, JournalError, JournalGenesis, JournalMode, JournalScope,
    WriterSetSpec, open_genesis,
};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::HashProfile;
use id_core::signed_envelope::{Body, Envelope, LogicalGraphId, PayloadId, SUITE_ED25519};

fn make_genesis(scope: JournalScope, writer: [u8; 32], witness: [u8; 32]) -> JournalGenesis {
    JournalGenesis {
        scope,
        mode: JournalMode::StrictChain,
        app_module_hash: raw_content_id(b"app-module-v1"),
        initial_writer_set: WriterSetSpec {
            epoch: 0,
            writers: std::iter::once(writer).collect(),
        },
        checkpoint_policy: JournalCheckpointPolicy {
            max_entries: 32,
            quorum_m: 1,
            witness_keys: std::iter::once(witness).collect(),
        },
    }
}

#[test]
fn genesis_roundtrips_all_scope_variants_and_opens_signed_envelope() {
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let witness = SigningKey::from_bytes(&[22u8; 32])
        .verifying_key()
        .to_bytes();
    let writer = key.verifying_key().to_bytes();

    let scopes = [
        JournalScope::WorldRun {
            world_id: "w1".to_owned(),
            run_id: "r1".to_owned(),
        },
        JournalScope::User {
            account_id: "u1".to_owned(),
            app_id: "a1".to_owned(),
        },
        JournalScope::Session {
            session_id: "s1".to_owned(),
        },
        JournalScope::Composite {
            world_id: "w1".to_owned(),
            user_id: "u1".to_owned(),
            session_id: "s1".to_owned(),
        },
    ];

    for scope in scopes {
        let g = make_genesis(scope, writer, witness);
        let bytes = g.payload_bytes().unwrap();
        let decoded = JournalGenesis::from_payload(&bytes).unwrap();
        assert_eq!(decoded, g);

        let opened = g
            .sign(LogicalGraphId::new([1u8; 32]), "ctx", "alice", &key)
            .unwrap();
        assert_eq!(opened.genesis, g);
        let reopened = open_genesis(opened.envelope, &ProfileDispatch::default()).unwrap();
        assert_eq!(reopened.id, opened.id);
    }
}

#[test]
fn open_genesis_rejects_wrong_domain() {
    let key = SigningKey::from_bytes(&[23u8; 32]);
    let pk = key.verifying_key().to_bytes();
    let g = make_genesis(
        JournalScope::Session {
            session_id: "sess".to_owned(),
        },
        pk,
        pk,
    );
    let payload = g.payload_bytes().unwrap();
    let payload_id = PayloadId::of(HashProfile::RawBlake3_256, &payload).unwrap();
    let body = Body {
        domain: "id/wrong-genesis-domain".to_owned(),
        context: "ctx".to_owned(),
        subject: None,
        graph: Some(LogicalGraphId::new([1u8; 32])),
        predecessor: None,
        signer_id: "alice".to_owned(),
        key: pk,
        suite: SUITE_ED25519.to_owned(),
        payload_id,
        payload_length: payload.len() as u64,
    };
    let env = Envelope::sign(body, payload, &key).unwrap();
    assert!(matches!(
        open_genesis(env, &ProfileDispatch::default()),
        Err(JournalError::WrongDomain(d)) if d == "id/wrong-genesis-domain"
    ));
}
