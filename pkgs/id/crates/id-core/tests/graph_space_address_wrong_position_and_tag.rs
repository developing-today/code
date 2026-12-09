#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::space_binding::{SpaceAddress, SpaceError};
use id_core::graph::term::Term;
use id_core::id_shape::ArrayId;

#[test]
fn wrong_slot_positions_and_unsupported_key_type_tags_are_rejected() {
    let pub_bytes = SigningKey::from_bytes(&[0x22; 32])
        .verifying_key()
        .to_bytes();
    let valid_term = Term::typed(237, pub_bytes.to_vec()).to_bytes().unwrap();

    for bad_slots in [
        vec![],
        vec![Some(valid_term.clone())],
        vec![Some(vec![]), Some(valid_term.clone())],
        vec![None, None],
        vec![None, Some(valid_term), None],
    ] {
        let arr = ArrayId::new(bad_slots).unwrap();
        assert_eq!(
            SpaceAddress::from_array_id(&arr),
            Err(SpaceError::WrongPosition)
        );
    }

    let wrong_tag = Term::typed(999, pub_bytes.to_vec()).to_bytes().unwrap();
    let arr = ArrayId::new(vec![None, Some(wrong_tag)]).unwrap();
    assert_eq!(
        SpaceAddress::from_array_id(&arr),
        Err(SpaceError::UnsupportedKeyType(999))
    );
}
