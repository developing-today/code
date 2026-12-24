//! Explicit governance grants (#18842). Every test states its oracle.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use id_caps::governance::GovernanceScopes as G;
use proptest::prelude::*;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<JournalEntry>>>);
impl WorldJournal for Recorded {
    fn append(&mut self, entry: &JournalEntry) -> anyhow::Result<()> {
        self.0.lock().unwrap().push(entry.clone());
        Ok(())
    }
    fn append_transaction(&mut self, entries: &[JournalEntry]) -> anyhow::Result<()> {
        self.0.lock().unwrap().extend_from_slice(entries);
        Ok(())
    }
}

fn core() -> WorldCore {
    WorldCore::new("w", WorldLimits::default()).unwrap()
}
fn participant(core: &mut WorldCore, name: &str) -> (Participant, JoinCapability) {
    core.issue_capability(name, WorldScopes::GUEST, CapabilityBounds::default())
        .unwrap()
}
fn durable(core: WorldCore) -> (WorldHandle, Recorded) {
    let journal = Recorded::default();
    let handle = WorldHandle::spawn_durable(
        core,
        Box::new(EmptyWorldProgram),
        Some(Box::new(journal.clone())),
    );
    (handle, journal)
}
fn assign(core: &mut WorldCore, id: u64, scopes: G, parent: Option<u64>) {
    core.validate_governance_assignment(id, scopes, parent)
        .unwrap();
    core.apply_governance_assignment(id, scopes, parent);
}

#[test]
fn governance_grant_event_is_a_durable_fact() {
    // Oracle: the stable journal wire admits explicit bootstrap SUCCEED.
    let wire = serde_json::json!({
        "entry": "governance_granted", "participant_id": 1,
        "scopes": 128, "delegated_by": null
    });
    let entry: JournalEntry = serde_json::from_value(wire.clone()).expect("grant journal event");
    assert_eq!(
        journal_version_required_by(&entry),
        JOURNAL_VERSION_GOVERNANCE_GRANTS
    );
    assert_eq!(serde_json::to_value(entry).unwrap(), wire);
}

#[tokio::test]
async fn root_bootstrap_is_explicit_and_admin_only() {
    // Oracle: Admin mapping excludes SUCCEED; only deliberate trusted bootstrap
    // assigns it. Signed authority cannot bootstrap, nor can ordinary bearers.
    let mut core = core();
    let (p, token) = participant(&mut core, "a");
    let (_, other) = participant(&mut core, "b");
    assert!(
        !Authority::Admin
            .governance_scopes(core.directory())
            .is_successor()
    );
    let (handle, journal) = durable(core);
    assert!(
        handle
            .authorize_governance(token.clone(), G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .trusted_bootstrap_governance(
                Authority::Signed("key".into()),
                token.clone(),
                G::SUCCEED
            )
            .await
            .is_err()
    );
    assert_eq!(
        handle
            .trusted_bootstrap_governance(Authority::Admin, token.clone(), G::SUCCEED)
            .await
            .unwrap(),
        p.id
    );
    assert_eq!(
        handle
            .authorize_governance(token.clone(), G::SUCCEED)
            .await
            .unwrap(),
        p.id
    );
    assert!(
        handle
            .authorize_governance(other, G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .trusted_bootstrap_governance(Authority::Admin, token, G::all_recognized())
            .await
            .is_err()
    );
    let facts = journal.0.lock().unwrap();
    assert_eq!(
        facts
            .iter()
            .filter(|e| matches!(e, JournalEntry::GovernanceGranted { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn delegation_requires_delegate_and_subset_and_authenticates_both_bearers() {
    // Oracle: DELEGATE + bit-subset admits; all other combinations refuse.
    let mut core = core();
    let (_, root) = participant(&mut core, "root");
    let (_, target) = participant(&mut core, "target");
    let (_, nondelegating) = participant(&mut core, "nondelegating");
    let mut alien = WorldCore::new("alien", WorldLimits::default()).unwrap();
    let (_, alien_token) = participant(&mut alien, "alien");
    let (handle, journal) = durable(core);
    handle
        .trusted_bootstrap_governance(Authority::Admin, root.clone(), G::FLAG.union(G::DELEGATE))
        .await
        .unwrap();
    handle
        .trusted_bootstrap_governance(Authority::Admin, nondelegating.clone(), G::FLAG)
        .await
        .unwrap();
    assert!(
        handle
            .delegate_governance(nondelegating, target.clone(), G::FLAG)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(root.clone(), target.clone(), G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(alien_token.clone(), target.clone(), G::FLAG)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(root.clone(), alien_token, G::FLAG)
            .await
            .is_err()
    );
    let id = handle
        .delegate_governance(root, target.clone(), G::FLAG)
        .await
        .unwrap();
    assert_eq!(
        handle
            .authorize_governance(target.clone(), G::FLAG)
            .await
            .unwrap(),
        id
    );
    assert!(handle.authorize_governance(target, G::HIDE).await.is_err());
    assert_eq!(
        journal
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|e| matches!(e, JournalEntry::GovernanceGranted { .. }))
            .count(),
        3
    );
}

#[tokio::test]
async fn revoking_governance_parent_disables_independent_participant_tree() {
    // Oracle: revoking a governance ancestor disables descendant use and
    // redelegation even when the ordinary participant trees are independent.
    let mut core = core();
    let (p, root) = participant(&mut core, "root");
    let (_, target) = participant(&mut core, "target");
    let (_, third) = participant(&mut core, "third");
    let (handle, _) = durable(core);
    let scopes = G::SUCCEED.union(G::DELEGATE);
    handle
        .trusted_bootstrap_governance(Authority::Admin, root.clone(), scopes)
        .await
        .unwrap();
    handle
        .delegate_governance(root.clone(), target.clone(), scopes)
        .await
        .unwrap();
    handle.revoke(p.id).await.unwrap();
    assert!(
        handle
            .authorize_governance(target.clone(), G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(target, third.clone(), G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(root.clone(), third, G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .trusted_bootstrap_governance(Authority::Admin, root, G::SUCCEED)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn expiry_of_governance_ancestor_disables_use_and_delegation() {
    // Oracle: at exactly expires_at the root and descendants stop working.
    let clock = Arc::new(ManualClock::new(10));
    let mut core = WorldCore::new_with_clock("w", WorldLimits::default(), clock.clone()).unwrap();
    let (_, root) = core
        .issue_capability(
            "root",
            WorldScopes::GUEST,
            CapabilityBounds {
                expires_at: Some(20),
                uses: None,
            },
        )
        .unwrap();
    let (_, target) = participant(&mut core, "target");
    let (_, third) = participant(&mut core, "third");
    let (handle, _) = durable(core);
    let scopes = G::SUCCEED.union(G::DELEGATE);
    handle
        .trusted_bootstrap_governance(Authority::Admin, root.clone(), scopes)
        .await
        .unwrap();
    handle
        .delegate_governance(root.clone(), target.clone(), scopes)
        .await
        .unwrap();
    handle
        .authorize_governance(target.clone(), G::SUCCEED)
        .await
        .unwrap();
    clock.advance(10);
    assert!(handle.authorize_governance(root, G::SUCCEED).await.is_err());
    assert!(
        handle
            .authorize_governance(target.clone(), G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(target, third, G::SUCCEED)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn append_failure_does_not_install_a_root_or_delegated_grant() {
    // Oracle: failed durable append never widens in-memory authority.
    struct Fail;
    impl WorldJournal for Fail {
        fn append(&mut self, _: &JournalEntry) -> anyhow::Result<()> {
            anyhow::bail!("injected append failure")
        }
        fn append_transaction(&mut self, _: &[JournalEntry]) -> anyhow::Result<()> {
            anyhow::bail!("injected append failure")
        }
    }
    let mut core = core();
    let (p, root) = participant(&mut core, "root");
    let (_, target) = participant(&mut core, "target");
    let (_, unassigned) = participant(&mut core, "unassigned");
    assign(&mut core, p.id, G::FLAG.union(G::DELEGATE), None);
    let handle =
        WorldHandle::spawn_durable(core, Box::new(EmptyWorldProgram), Some(Box::new(Fail)));
    assert!(
        handle
            .trusted_bootstrap_governance(Authority::Admin, unassigned.clone(), G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .authorize_governance(unassigned, G::SUCCEED)
            .await
            .is_err()
    );
    assert!(
        handle
            .delegate_governance(root, target.clone(), G::FLAG)
            .await
            .is_err()
    );
    assert!(handle.authorize_governance(target, G::FLAG).await.is_err());
}

#[test]
fn replay_and_checkpoint_preserve_grants_ancestry_and_revocation() {
    // Oracle: journal replay and compaction yield the same scope authorization;
    // parents must precede children even when participant IDs run backwards.
    let mut core = core();
    let (child, child_token) = participant(&mut core, "child");
    let (root, root_token) = participant(&mut core, "root");
    let mut entries = vec![JournalEntry::Created {
        world_id: "w".into(),
        version: JOURNAL_VERSION_GOVERNANCE_GRANTS,
    }];
    entries.extend(core.issued_entry(child.id));
    entries.extend(core.issued_entry(root.id));
    assign(&mut core, root.id, G::SUCCEED.union(G::DELEGATE), None);
    assign(&mut core, child.id, G::SUCCEED, Some(root.id));
    entries.extend(core.governance_grant_entries());
    let replay = WorldCore::restore("w", WorldLimits::default(), entries.clone()).unwrap();
    assert_eq!(
        replay
            .core
            .authorize_governance(&child_token, G::SUCCEED)
            .unwrap(),
        child.id
    );
    core.active_module_hash = Some("module".into());
    let compacted = core.checkpoint_entries("state".into()).unwrap();
    let restored = WorldCore::restore("w", WorldLimits::default(), compacted.clone()).unwrap();
    assert_eq!(
        restored
            .core
            .authorize_governance(&child_token, G::SUCCEED)
            .unwrap(),
        child.id
    );
    assert_eq!(
        restored
            .core
            .authorize_governance(&root_token, G::DELEGATE)
            .unwrap(),
        root.id
    );
    core.revoke_tree_at(root.id, None, None);
    let restored = WorldCore::restore(
        "w",
        WorldLimits::default(),
        core.checkpoint_entries("state".into()).unwrap(),
    )
    .unwrap();
    assert!(
        restored
            .core
            .authorize_governance(&child_token, G::SUCCEED)
            .is_err()
    );

    // Oracle: each malformed fact must refuse whole restore, not widen access.
    for bad in [
        JournalEntry::GovernanceGranted {
            participant_id: child.id,
            scopes: G::FLAG,
            delegated_by: None,
        },
        JournalEntry::GovernanceGranted {
            participant_id: 999,
            scopes: G::FLAG,
            delegated_by: None,
        },
    ] {
        let mut bad_entries = entries.clone();
        bad_entries.push(bad);
        assert!(WorldCore::restore("w", WorldLimits::default(), bad_entries).is_err());
    }
    let mut old_header = compacted;
    if let JournalEntry::Created { version, .. } = &mut old_header[0] {
        *version = JOURNAL_VERSION_MEMBERSHIP;
    }
    assert!(WorldCore::restore("w", WorldLimits::default(), old_header).is_err());
}

#[test]
fn legacy_journals_default_empty_and_malformed_grants_are_refused() {
    // Oracle: absence is EMPTY; structural replay rejects unknown bits,
    // missing parent, self-parent, lack of DELEGATE, or widening.
    let mut core = core();
    let (p, token) = participant(&mut core, "p");
    let (q, _) = participant(&mut core, "q");
    let mut legacy = vec![JournalEntry::Created {
        world_id: "w".into(),
        version: JOURNAL_VERSION,
    }];
    legacy.extend(core.issued_entry(p.id));
    // Issued entries may themselves require a newer version; use the format
    // admission helper just as a durable writer does.
    let version = legacy
        .iter()
        .map(journal_version_required_by)
        .max()
        .unwrap();
    if let JournalEntry::Created { version: v, .. } = &mut legacy[0] {
        *v = version;
    }
    let restored = WorldCore::restore("w", WorldLimits::default(), legacy).unwrap();
    assert!(
        restored
            .core
            .authorize_governance(&token, G::SUCCEED)
            .is_err()
    );
    let unknown: G = serde_json::from_str("65535").unwrap();
    assert!(
        core.validate_governance_assignment(p.id, unknown, None)
            .is_err()
    );
    assert!(
        core.validate_governance_assignment(p.id, G::FLAG, Some(p.id))
            .is_err()
    );
    assert!(
        core.validate_governance_assignment(p.id, G::FLAG, Some(q.id))
            .is_err()
    );
    assign(&mut core, p.id, G::FLAG, None);
    assert!(
        core.validate_governance_assignment(q.id, G::FLAG, Some(p.id))
            .is_err()
    );
}

#[test]
fn cyclic_governance_grants_fail_closed_and_terminate_during_serialization() {
    let mut core = core();
    let (a, _) = participant(&mut core, "a");
    let (b, _) = participant(&mut core, "b");
    core.apply_governance_assignment(a.id, G::DELEGATE.union(G::FLAG), Some(b.id));
    core.apply_governance_assignment(b.id, G::DELEGATE.union(G::FLAG), Some(a.id));

    assert!(core.effective_governance_scopes(a.id).is_err());
    let entries = core.governance_grant_entries();
    assert_eq!(entries.len(), 2);
}

proptest! {
    #[test]
    fn model_oracle_assignment_is_delegate_and_bit_subset(holder in 0u16..512, requested in 0u16..512) {
        // Oracle: raw bit algebra, independently of GovernanceScopes::attenuate.
        let mut core = core();
        let (p, _) = participant(&mut core, "p");
        let (q, _) = participant(&mut core, "q");
        assign(&mut core, p.id, G::from_bits(holder).unwrap(), None);
        let scopes = G::from_bits(requested).unwrap();
        let expected = holder & G::DELEGATE.bits() != 0 && requested & !holder == 0;
        prop_assert_eq!(core.validate_governance_assignment(q.id, scopes, Some(p.id)).is_ok(), expected);
        if expected {
            core.apply_governance_assignment(q.id, scopes, Some(p.id));
            prop_assert_eq!(core.effective_governance_scopes(q.id).unwrap().bits(), holder & requested);
        }
    }
}
