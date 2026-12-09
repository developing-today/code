#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::membership::{AuthId, CausalEvent, Membership, Role};
use p2panda_core::Hash;

#[test]
fn auth_id_display_distinguishes_key_and_group_variants() {
    let key_id = AuthId::Key([0xabu8; 32]);
    let group_hash = Hash::new(b"group-alpha");
    let group_id = AuthId::Group(group_hash);

    assert_ne!(key_id, group_id);
    assert!(!key_id.to_string().is_empty());
    assert!(!group_id.to_string().is_empty());
}

#[test]
fn membership_tracks_non_auth_causal_events_and_dependencies() {
    let mut m = Membership::new();
    let e1 = Hash::new(b"event-1");
    let e2 = Hash::new(b"event-2");

    let r1 = m
        .receive(CausalEvent {
            id: e1,
            after: vec![],
            role: Role::Other,
        })
        .unwrap();
    assert_eq!(r1.len(), 1);
    assert_eq!(m.held_len(), 0);
    assert!(!m.has_group(e1));

    let r2 = m
        .receive(CausalEvent {
            id: e2,
            after: vec![e1],
            role: Role::Other,
        })
        .unwrap();
    assert_eq!(r2.len(), 1);
    assert_eq!(m.dependencies(&e2), Some(&[e1][..]));
}
