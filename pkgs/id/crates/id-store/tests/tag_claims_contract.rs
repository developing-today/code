#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::tag_claims::{
    CLEAR_KIND, LocalClaim, MAX_CLEAR_CLAIMS, MAX_NAME_BYTES, MAX_VALUE_BYTES, SET_KIND, TagOp,
    TagScope, check_op, check_text, is_tag_kind,
};
use p2panda_core::Hash;

#[test]
fn tag_scope_and_kind_helpers() {
    assert_eq!(SET_KIND, "tag.set");
    assert_eq!(CLEAR_KIND, "tag.clear");
    assert_eq!(MAX_NAME_BYTES, 128);
    assert_eq!(MAX_VALUE_BYTES, 512);
    assert_eq!(MAX_CLEAR_CLAIMS, 256);
    assert!(is_tag_kind(SET_KIND));
    assert!(is_tag_kind(CLEAR_KIND));
    assert!(!is_tag_kind("tag.other"));

    assert_eq!(TagScope::Shared.as_str(), "shared");
    assert_eq!(TagScope::Local.as_str(), "local");
    assert_eq!(TagScope::parse("SHARED").unwrap(), TagScope::Shared);
    assert_eq!(TagScope::parse("local").unwrap(), TagScope::Local);
    assert!(TagScope::parse("global").is_err());
}

#[test]
fn check_op_and_local_claim_id_determinism() {
    let subject = Hash::digest(b"subj");
    let set_op = TagOp::Set {
        subject,
        name: "topic".to_owned(),
        value: Some("rust".to_owned()),
    };
    assert!(check_op(SET_KIND, &set_op).is_ok());
    assert!(check_op(CLEAR_KIND, &set_op).is_err());
    assert!(check_text("name", "", 1, MAX_NAME_BYTES).is_err());

    let author = [5u8; 32];
    let id1 = LocalClaim::id_for(&author, &subject, "topic", Some("rust"));
    let id2 = LocalClaim::id_for(&author, &subject, "topic", Some("rust"));
    let id3 = LocalClaim::id_for(&author, &subject, "topic", None);
    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
}
