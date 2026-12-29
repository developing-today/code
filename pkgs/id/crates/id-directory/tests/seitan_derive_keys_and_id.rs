#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_directory::seitan::derive::{InviteId, invite_id, signing_key, stretch};
use id_directory::seitan::token::Token;

#[test]
fn stretch_and_derive_are_deterministic_and_distinct() {
    let t1 = Token::parse("aaaaaa+bbbbbbbbbbb").unwrap();
    let t2 = Token::parse("aaaaaa+ccccccccccc").unwrap();

    let k1a = stretch(&t1).unwrap();
    let k1b = stretch(&t1).unwrap();
    let k2 = stretch(&t2).unwrap();

    assert_eq!(k1a.as_bytes(), k1b.as_bytes());
    assert_ne!(k1a.as_bytes(), k2.as_bytes());

    let dbg = format!("{k1a:?}");
    assert!(dbg.contains("redacted"));

    let id1 = invite_id(&k1a).unwrap();
    let id1_again = invite_id(&k1b).unwrap();
    let id2 = invite_id(&k2).unwrap();
    assert_eq!(id1, id1_again);
    assert_ne!(id1, id2);

    let sk1 = signing_key(&k1a).unwrap();
    let sk2 = signing_key(&k2).unwrap();
    assert_ne!(
        sk1.verifying_key().to_bytes(),
        sk2.verifying_key().to_bytes()
    );
}

#[test]
fn invite_id_hex_roundtrip_and_invalid_hex() {
    let tok = Token::parse("234567+abcdefghjkm").unwrap();
    let key = stretch(&tok).unwrap();
    let id = invite_id(&key).unwrap();
    let hex = id.to_hex();
    assert_eq!(hex.len(), 32);
    assert_eq!(format!("{id}"), hex);
    assert_eq!(InviteId::from_hex(&hex), Some(id));
    assert_eq!(InviteId::from_hex("not-hex"), None);
    assert_eq!(InviteId::from_hex("abcd"), None);
}
