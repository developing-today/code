#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::chat::{ChatLink, ChatLinkKind};
use id_store::chat_anchor::ObjectRef;
use id_store::thread_resolution::{
    AcceptingEdit, BaseStanding, CHAT_PROPOSAL_KIND, CHAT_RESOLUTION_KIND, ChatProposal,
    ChatResolution, ProposalState, ResolutionKind, ThreadAuthority, ThreadEvent, ThreadEventError,
    ThreadEventRecord, check_thread_event, is_thread_event_kind, project_threads,
};
use p2panda_core::Hash;

struct AllowAll;

impl ThreadAuthority for AllowAll {
    fn may_resolve(&self, _thread: &Hash, _author: &[u8; 32]) -> bool {
        true
    }
    fn may_write(&self, _object: &ObjectRef, _author: &[u8; 32]) -> bool {
        true
    }
}

#[test]
fn thread_event_kind_and_resolution_constructors() {
    assert!(is_thread_event_kind(CHAT_RESOLUTION_KIND));
    assert!(is_thread_event_kind(CHAT_PROPOSAL_KIND));
    assert!(!is_thread_event_kind("note.create"));

    let thread = Hash::digest(b"thread-1");
    let no_act = ThreadEvent::Resolution(ChatResolution::no_action(thread));
    assert_eq!(no_act.kind(), CHAT_RESOLUTION_KIND);
    check_thread_event(CHAT_RESOLUTION_KIND, &no_act).unwrap();
    assert!(matches!(
        check_thread_event(CHAT_PROPOSAL_KIND, &no_act),
        Err(ThreadEventError::KindMismatch { .. })
    ));
}

#[test]
fn project_threads_resolves_thread_and_accepts_proposal() {
    let author = [20u8; 32];
    let thread = Hash::digest(b"thread-2");
    let object = ObjectRef::new(Hash::digest(b"obj-1"), author);
    let base = Hash::digest(b"rev-base");
    let prop_id = Hash::digest(b"prop-1");
    let edit_id = Hash::digest(b"edit-1");
    let res_id = Hash::digest(b"res-1");

    let proposal = ChatProposal {
        object,
        base,
        content: ChatLink {
            kind: ChatLinkKind::Blob,
            hash: Hash::digest(b"patch-bytes"),
            author,
            hint: None,
        },
        thread,
        supersedes: None,
    };
    proposal.check().unwrap();

    let events = vec![
        ThreadEventRecord {
            id: prop_id,
            author,
            after: vec![],
            backlink: None,
            event: ThreadEvent::Proposal(proposal),
        },
        ThreadEventRecord {
            id: res_id,
            author,
            after: vec![prop_id],
            backlink: Some(prop_id),
            event: ThreadEvent::Resolution(ChatResolution::edit(thread, object, edit_id)),
        },
    ];
    let edits = vec![AcceptingEdit {
        id: edit_id,
        author,
        object,
        proposal: prop_id,
    }];

    let proj = project_threads(events, edits, &AllowAll);
    let tres = proj.resolution_of(&thread).unwrap();
    assert!(!tres.is_concurrent());
    assert_eq!(tres.heads[0].resolution.kind, ResolutionKind::Edit);
    assert_eq!(proj.resolutions_producing(&object, &edit_id).len(), 1);

    let reviews = proj.review(&object, &[edit_id]);
    assert_eq!(reviews.len(), 1);
    assert_eq!(reviews[0].record.state, ProposalState::Accepted);
    assert_eq!(reviews[0].base, BaseStanding::Closed);
}

#[test]
fn visible_to_filters_hidden_threads_and_objects() {
    let author = [21u8; 32];
    let thread = Hash::digest(b"thread-hidden");
    let events = vec![ThreadEventRecord {
        id: Hash::digest(b"res-hidden"),
        author,
        after: vec![],
        backlink: None,
        event: ThreadEvent::Resolution(ChatResolution::no_action(thread)),
    }];
    let proj = project_threads(events, vec![], &AllowAll);
    let filtered = proj.visible_to(&|_| false, &|_| false);
    assert!(filtered.resolution_of(&thread).is_none());
}
