#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::seitan::accept::{Proof, ProofError, message, parse, sign, verify};
use id_directory::seitan::derive::{invite_id, signing_key, stretch};
use id_directory::seitan::token::Token;

#[test]
fn sign_parse_and_verify_roundtrip() {
    let token = Token::parse("aaaaaa+23456789abc").unwrap();
    let sikey = stretch(&token).unwrap();
    let expected_id = invite_id(&sikey).unwrap();
    let pubkey = signing_key(&sikey).unwrap().verifying_key().to_bytes();

    let proof = sign(&token, "alice-uid", 7, 1_700_000_000_000).unwrap();
    verify(&pubkey, &proof).unwrap();

    let fields = parse(&proof.message).unwrap();
    assert_eq!(fields.uid, "alice-uid");
    assert_eq!(fields.eldest_seqno, 7);
    assert_eq!(fields.ctime_ms, 1_700_000_000_000);
    assert_eq!(fields.invite_id, expected_id);

    let rebuilt = message("alice-uid", 7, 1_700_000_000_000, &expected_id).unwrap();
    assert_eq!(rebuilt, proof.message);
}

#[test]
fn verify_rejects_tampered_message_and_wrong_key() {
    let t1 = Token::parse("aaaaaa+23456789abc").unwrap();
    let t2 = Token::parse("bbbbbb+23456789abc").unwrap();
    let pk1 = signing_key(&stretch(&t1).unwrap())
        .unwrap()
        .verifying_key()
        .to_bytes();
    let pk2 = signing_key(&stretch(&t2).unwrap())
        .unwrap()
        .verifying_key()
        .to_bytes();

    let proof = sign(&t1, "bob", 1, 5000).unwrap();
    assert_eq!(verify(&pk2, &proof), Err(ProofError::BadSignature));

    let mut tampered = Proof {
        message: proof.message.clone(),
        signature: proof.signature,
    };
    tampered.signature[0] ^= 0xff;
    assert_eq!(verify(&pk1, &tampered), Err(ProofError::BadSignature));

    assert_eq!(parse(b"not-valid-msgpack"), Err(ProofError::Malformed));
}
