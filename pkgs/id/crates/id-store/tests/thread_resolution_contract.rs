#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chat_anchor::ObjectRef;
use id_store::event_types::AuthorKey;
use id_store::thread_resolution::{
    CHAT_PROPOSAL_KIND, CHAT_PROPOSAL_REJECTION_KIND, CHAT_PROPOSAL_WITHDRAWAL_KIND,
    CHAT_RESOLUTION_KIND, ChatResolution, ResolutionKind, ThreadAuthority, ThreadEvent,
    ThreadEventRecord, check_thread_event, is_thread_event_kind, project_threads,
};
use p2panda_core::Hash;

struct AllowAll;

impl ThreadAuthority for AllowAll {
    fn may_resolve(&self, _author: &AuthorKey, _thread: &Hash) -> bool {
        true
    }

    fn may_propose(&self, _author: &AuthorKey, _object: &ObjectRef, _thread: &Hash) -> bool {
        true
    }

    fn may_write_object(&self, _author: &AuthorKey, _object: &ObjectRef) -> bool {
        true
    }
}

#[test]
fn thread_event_kinds_and_resolution_checks() {
    assert!(is_thread_event_kind(CHAT_RESOLUTION_KIND));
    assert!(is_thread_event_kind(CHAT_PROPOSAL_KIND));
    assert!(is_thread_event_kind(CHAT_PROPOSAL_REJECTION_KIND));
    assert!(is_thread_event_kind(CHAT_PROPOSAL_WITHDRAWAL_KIND));
    assert!(!is_thread_event_kind("chat.other.v1"));

    let thread = Hash::new(b"thread-root");
    let no_action = ChatResolution::no_action(thread);
    assert_eq!(no_action.kind, ResolutionKind::NoAction);
    assert!(no_action.check().is_ok());

    let event = ThreadEvent::Resolution(no_action);
    assert_eq!(event.kind(), CHAT_RESOLUTION_KIND);
    assert!(check_thread_event(CHAT_RESOLUTION_KIND, &event).is_ok());
    assert!(check_thread_event(CHAT_PROPOSAL_KIND, &event).is_err());
}

#[test]
fn project_threads_folds_authorized_edit_resolution() {
    let thread = Hash::new(b"thread-1");
    let target = ObjectRef::new(Hash::new(b"note-1"), [3u8; 32]);
    let edit_id = Hash::new(b"edit-1");
    let res_id = Hash::new(b"res-1");

    let projection = project_threads(
        [ThreadEventRecord {
            id: res_id,
            author: [3u8; 32],
            after: Vec::new(),
            backlink: None,
            event: ThreadEvent::Resolution(ChatResolution::edit(thread, target, edit_id)),
        }],
        [],
        &AllowAll,
    );

    assert!(projection.refused.is_empty());
    let resolved = projection.resolution_of(&thread).unwrap();
    assert!(!resolved.is_concurrent());
    assert_eq!(resolved.heads.len(), 1);
    assert_eq!(projection.resolutions_producing(&target, &edit_id).len(), 1);
}
