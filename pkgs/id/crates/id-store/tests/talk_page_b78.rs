//! Integration contract tests for `id_store::talk_page` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_store::talk_page::{
    CHANGELOG_ENTRY_DOMAIN, ChangeKind, EntryDraft, MAX_BODY_BYTES, MAX_OBJECT_ID_BYTES, MAX_REFS,
    MAX_SUMMARY_BYTES, PostDraft, RECORD_VERSION, SignedEntry, TALK_POST_DOMAIN, TALK_POST_KIND,
    TalkPost, verify_chain,
};

#[test]
fn constants_and_change_kind_tokens() {
    assert_eq!(TALK_POST_DOMAIN, "id.talk-post/v1");
    assert_eq!(TALK_POST_KIND, "talk.post.v1");
    assert_eq!(CHANGELOG_ENTRY_DOMAIN, "id.changelog-entry/v1");
    assert_eq!(RECORD_VERSION, 2);
    assert_eq!(MAX_OBJECT_ID_BYTES, 128);
    assert_eq!(MAX_BODY_BYTES, 64 * 1024);
    assert_eq!(MAX_SUMMARY_BYTES, 1024);
    assert_eq!(MAX_REFS, 64);

    assert_eq!(ChangeKind::ALL.len(), 9);
    for kind in ChangeKind::ALL {
        assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
    }
    assert_eq!(ChangeKind::from_token("unknown-kind"), None);
}

#[test]
fn talk_post_and_changelog_chain_verify() {
    let key = SigningKey::from_bytes(&[0x21u8; 32]);
    let post = TalkPost::sign(
        PostDraft {
            object_id: b"doc-b78".to_vec(),
            parent_post_id: None,
            supersedes: None,
            authored_at: 1_700_000_000,
            body: String::from("first talk post"),
        },
        &key,
    )
    .unwrap();
    post.verify().unwrap();
    assert_eq!(post.object_id(), b"doc-b78");
    assert_eq!(post.body(), Some("first talk post"));

    let bytes = post.canonical_bytes().unwrap();
    let decoded = TalkPost::from_canonical_bytes(&bytes).unwrap();
    assert_eq!(decoded, post);
    assert_eq!(decoded.post_id().unwrap(), post.post_id().unwrap());

    let e0 = SignedEntry::sign(
        EntryDraft::genesis(b"doc-b78".to_vec(), ChangeKind::Edit, 10),
        &key,
    )
    .unwrap()
    .receive(11);
    let e1 = SignedEntry::sign(
        EntryDraft::after(&e0, ChangeKind::Approval, 12).unwrap(),
        &key,
    )
    .unwrap()
    .receive(13);
    verify_chain(b"doc-b78", None, &[e0, e1]).unwrap();
}
