#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;

use id_store::tag_claims::{
    Applied, CLEAR_KIND, LocalClaim, SET_KIND, TagError, TagOp, TagScope, causal_past, check_op,
    check_text, compacted_claims, is_tag_kind, live_claims,
};
use p2panda_core::Hash;

#[test]
fn tag_scope_and_op_validation() {
    assert!(is_tag_kind(SET_KIND));
    assert!(is_tag_kind(CLEAR_KIND));
    assert_eq!(TagScope::parse("shared").unwrap(), TagScope::Shared);
    assert_eq!(TagScope::parse("local").unwrap(), TagScope::Local);
    assert_eq!(TagScope::Shared.as_str(), "shared");
    assert!(TagScope::parse("bogus").is_err());

    let set = TagOp::Set {
        subject: Hash::digest(b"subj"),
        name: "topic".to_owned(),
        value: Some("rust".to_owned()),
    };
    check_op(SET_KIND, &set).unwrap();
    assert!(matches!(
        check_op(CLEAR_KIND, &set),
        Err(TagError::KindMismatch { .. })
    ));
    assert!(check_text("name", "", 1, 10).is_err());
    check_text("name", "ok", 1, 10).unwrap();
}

#[test]
fn local_claim_id_is_deterministic_and_converts_to_local_scope() {
    let author = [7u8; 32];
    let subject = Hash::digest(b"subj-local");
    let id1 = LocalClaim::id_for(&author, &subject, "pin", Some("top"));
    let id2 = LocalClaim::id_for(&author, &subject, "pin", Some("top"));
    assert_eq!(id1, id2);

    let lc = LocalClaim {
        id: id1,
        author,
        subject,
        name: "pin".to_owned(),
        value: Some("top".to_owned()),
    };
    let claim = lc.as_claim();
    assert_eq!(claim.scope, TagScope::Local);
    assert_eq!(claim.name, "pin");
}

#[test]
fn causal_clear_removes_claim_from_live_and_compacted_views() {
    let author = [8u8; 32];
    let subject = Hash::digest(b"subj-live");
    let set_id = Hash::digest(b"ev-set");
    let clear_id = Hash::digest(b"ev-clear");

    let applied = vec![
        Applied {
            id: set_id,
            author,
            op: TagOp::Set {
                subject,
                name: "status".to_owned(),
                value: Some("draft".to_owned()),
            },
        },
        Applied {
            id: clear_id,
            author,
            op: TagOp::Clear {
                claims: vec![set_id],
            },
        },
    ];

    let mut parents = HashMap::new();
    parents.insert(clear_id, vec![set_id]);

    let past = causal_past(&[clear_id], &parents);
    assert!(past.contains(&set_id));
    assert!(live_claims(&applied, &parents).is_empty());
    assert!(compacted_claims(&applied, &parents).is_empty());
}
