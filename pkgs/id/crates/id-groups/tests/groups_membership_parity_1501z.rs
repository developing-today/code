//! Group membership lifecycle, reopen persistence parity, non-admin refusal,
//! and delegation grant/revocation tests for `id-groups` (Refs #4407, #3447).

use std::error::Error;

use id_groups::groups::actions::NewGroup;
use id_groups::groups::log::{FILE_NAME, GroupLog};
use id_groups::groups::{Delegate, Delegation, Outcome, Refusal, RemoveMode, Role};

#[test]
fn membership_role_transitions_and_reopen_persistence_parity() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let log_path = dir.path().join(FILE_NAME);

    let alice = [11u8; 32];
    let bob = [22u8; 32];
    let carol = [33u8; 32];

    let group_id = {
        let mut log = GroupLog::open(&log_path)?;
        let created = log.create(
            alice,
            NewGroup::Normal {
                max: None,
                admins_on_create: false,
            },
        )?;
        assert_eq!(created.outcome, Outcome::Applied);

        let add_bob = log.add(alice, created.group, bob, Role::Read)?;
        assert_eq!(add_bob.outcome, Outcome::Applied);

        let add_carol = log.add(alice, created.group, carol, Role::Write)?;
        assert_eq!(add_carol.outcome, Outcome::Applied);

        let promote_bob = log.set_role(alice, created.group, bob, Role::Write)?;
        assert_eq!(promote_bob.outcome, Outcome::Applied);

        let demote_carol = log.set_role(alice, created.group, carol, Role::Read)?;
        assert_eq!(demote_carol.outcome, Outcome::Applied);

        let remove_carol = log.remove(alice, created.group, carol, RemoveMode::ServerDefault)?;
        assert_eq!(remove_carol.outcome, Outcome::Applied);

        created.group
    };

    let reopened = GroupLog::open(&log_path)?;
    let view = reopened.view(group_id)?;
    assert_eq!(view.members.get(&alice), Some(&Role::Admin));
    assert_eq!(view.members.get(&bob), Some(&Role::Write));
    assert!(!view.members.contains_key(&carol));
    assert_eq!(reopened.events().len(), 6);

    Ok(())
}

#[test]
fn non_admin_membership_and_role_mutations_are_refused() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME))?;

    let alice = [41u8; 32];
    let bob = [42u8; 32];
    let carol = [43u8; 32];

    let created = log.create(
        alice,
        NewGroup::Normal {
            max: None,
            admins_on_create: false,
        },
    )?;
    assert_eq!(
        log.add(alice, created.group, bob, Role::Write)?.outcome,
        Outcome::Applied
    );

    // On current main a member add is grant-mediated (fold.rs Effect::Grant
    // judged by the delegation layer, design §7.2): a non-admin member holds
    // no chain of grants to the scope, so the refusal is NoChain. SetRole
    // below is still refused NotAdmin directly by the fold.
    let refused_add = log.add(bob, created.group, carol, Role::Read)?;
    assert_eq!(refused_add.outcome, Outcome::Refused(Refusal::NoChain));

    let refused_promote = log.set_role(bob, created.group, bob, Role::Admin)?;
    assert_eq!(refused_promote.outcome, Outcome::Refused(Refusal::NotAdmin));

    let view = log.view(created.group)?;
    assert_eq!(view.members.get(&bob), Some(&Role::Write));
    assert!(!view.members.contains_key(&carol));

    Ok(())
}

#[test]
fn delegation_keep_prior_grant_and_revocation_parity() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let mut log = GroupLog::open(&dir.path().join(FILE_NAME))?;

    let alice = [51u8; 32];
    let bob = [52u8; 32];

    let created = log.create(
        alice,
        NewGroup::Normal {
            max: None,
            admins_on_create: false,
        },
    )?;

    let delegated = log.delegate(
        alice,
        created.group,
        Delegate {
            grantee: bob,
            scope: Role::Write,
            can_redelegate: false,
            expires_at: None,
        },
        Some(Delegation::KeepPrior),
    )?;
    assert!(delegated.mode_change.is_some());
    let Some(grant) = delegated.grant else {
        return Err("expected delegation grant action".into());
    };
    assert_eq!(grant.outcome, Outcome::Applied);
    assert_eq!(
        log.view(created.group)?.policy.delegation,
        Some(Delegation::KeepPrior)
    );

    let revoked = log.revoke(alice, created.group, grant.event)?;
    assert_eq!(revoked.outcome, Outcome::Applied);

    Ok(())
}
