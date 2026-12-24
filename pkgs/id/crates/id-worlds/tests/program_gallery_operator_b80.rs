#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_operator::{
    OperatorData, OperatorError, OperatorOverlay, SignedCollection, check_author_key,
};
use id_worlds::world_session::encode_hex;

#[test]
fn signs_verifies_and_persists_operator_collection_and_overlay() {
    let op = SigningKey::from_bytes(&[25_u8; 32]);
    let author_hex = encode_hex(&op.verifying_key().to_bytes());
    assert!(check_author_key(&author_hex).is_ok());
    assert!(matches!(
        check_author_key("bad-key"),
        Err(OperatorError::AuthorKey)
    ));

    let item = ProgramIdentity {
        author: author_hex.clone(),
        name: "featured-app".to_owned(),
        version: 1,
        content_hash: "ef".repeat(32),
    };
    let signed = SignedCollection::sign("staff-picks", "Staff Picks", 1, vec![item], &op).unwrap();
    let verified = signed.verify().unwrap();
    assert_eq!(verified.name, "staff-picks");
    assert_eq!(verified.revision, 1);

    let dir = tempfile::tempdir().unwrap();
    let mut data = OperatorData::load(dir.path()).unwrap();
    assert!(data.insert_collection(signed.clone()).unwrap());
    OperatorData::save_collection(dir.path(), &signed).unwrap();

    let mut programs = BTreeMap::new();
    programs.insert("ef".repeat(32), vec!["curated".to_owned()]);
    let overlay = OperatorOverlay {
        programs,
        authors: BTreeMap::new(),
    };
    overlay.check().unwrap();
    OperatorData::save_overlay(dir.path(), &overlay).unwrap();

    let reloaded = OperatorData::load(dir.path()).unwrap();
    assert_eq!(reloaded.collections.len(), 1);
    assert_eq!(reloaded.overlay.programs.len(), 1);
}
