#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::groups::policy::{
    RemoveMode, RemoveModeKind, RemovePolicy, RemoveSuccessor, SuccessorKind, TransferOpts,
};

#[test]
fn remove_successor_kind_maps_all_variants() {
    let k = [7u8; 32];
    assert_eq!(RemoveSuccessor::Member(k).kind(), SuccessorKind::Member);
    assert_eq!(RemoveSuccessor::Admin.kind(), SuccessorKind::Admin);
    assert_eq!(
        RemoveSuccessor::Designated(k).kind(),
        SuccessorKind::Designated
    );
    assert_eq!(RemoveSuccessor::Actor.kind(), SuccessorKind::Actor);
}

#[test]
fn remove_mode_kind_maps_concrete_modes_and_returns_none_for_server_default() {
    assert_eq!(RemoveMode::Revoke.kind(), Some(RemoveModeKind::Revoke));
    assert_eq!(
        RemoveMode::Transfer(TransferOpts {
            successor: RemoveSuccessor::Admin,
        })
        .kind(),
        Some(RemoveModeKind::Transfer)
    );
    assert_eq!(
        RemoveMode::KeepPrior.kind(),
        Some(RemoveModeKind::KeepPrior)
    );
    assert_eq!(
        RemoveMode::ReassignToGroup.kind(),
        Some(RemoveModeKind::ReassignToGroup)
    );
    assert_eq!(RemoveMode::ServerDefault.kind(), None);
}

#[test]
fn remove_policy_default_allows_all_standard_modes() {
    let policy = RemovePolicy::default();
    assert!(policy.allowed_modes.contains(&RemoveModeKind::Revoke));
    assert!(policy.allowed_modes.contains(&RemoveModeKind::Transfer));
    assert!(policy.allowed_modes.contains(&RemoveModeKind::KeepPrior));
    assert!(
        policy
            .allowed_modes
            .contains(&RemoveModeKind::ReassignToGroup)
    );
}
