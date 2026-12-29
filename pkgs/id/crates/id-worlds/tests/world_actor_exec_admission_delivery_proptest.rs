//! Property-based integration tests for `world::actor::execution::admission`
//! and `world::actor::execution::delivery` through the public `WorldHandle`
//! actor API (Refs #20785).
//!
//! Verifies:
//! - Admission lock version monotonicity, list reflection, idempotent clear,
//!   and rejection of unregistered signed authorities.
//! - Account tag add/remove idempotency and live `test_world_lock` evaluation
//!   against `LockExpr::Tag`.
//! - Caller-account restoration in `delivery::update_for_caller` across both
//!   successful and failing `WorldProgram::update` calls.

use std::sync::{Arc, Mutex};

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{
    Authority, WorldCore, WorldEvent, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use proptest::prelude::*;

fn build_runtime() -> Result<tokio::runtime::Runtime, TestCaseError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))
}

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop::sample::select(vec![
        Verb::Enter,
        Verb::Use,
        Verb::Speak,
        Verb::Build,
        Verb::Delegate,
    ])
}

struct CallerTrackingProgram {
    current_account: Arc<Mutex<Option<String>>>,
    fail_update: bool,
}

impl WorldProgram for CallerTrackingProgram {
    fn replace_caller_account(&mut self, account: Option<&str>) -> Option<String> {
        match self.current_account.lock() {
            Ok(mut guard) => std::mem::replace(&mut *guard, account.map(str::to_owned)),
            Err(_) => None,
        }
    }

    fn update(&mut self, _event: &WorldEvent) -> anyhow::Result<()> {
        if self.fail_update {
            anyhow::bail!("simulated update failure")
        }
        Ok(())
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn world_lock_set_version_monotonicity_and_clear_idempotency_via_handle(
        verb in verb_strategy(),
        repeats in 1u8..=4u8,
        const_val in any::<bool>(),
        unregistered_key in "[0-9a-f]{16,32}",
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let mut core = WorldCore::new("admission-locks-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            // Lock dry-runs now require a registered account: sign
            // "alice" up in the directory before spawning the handle.
            let (credential, _) = core
                .directory_mut()
                .sign_up("alice")
                .map_err(|err| TestCaseError::fail(format!("sign_up alice failed: {err}")))?;
            let alice = core
                .directory()
                .account_for(&credential)
                .ok_or_else(|| TestCaseError::fail("missing account id for alice"))?;
            let world = WorldHandle::spawn(core);

            // Unregistered signed keys are forbidden from all admission-lock operations.
            let signed = Authority::Signed(unregistered_key);
            prop_assert!(
                world
                    .set_world_lock(signed.clone(), verb, LockExpr::Const(const_val))
                    .await
                    .is_err()
            );
            prop_assert!(world.clear_world_lock(signed.clone(), verb).await.is_err());
            prop_assert!(world.world_locks(signed.clone()).await.is_err());
            prop_assert!(
                world
                    .test_world_lock(signed, verb, alice.clone(), None)
                    .await
                    .is_err()
            );

            // Setting the same verb lock repeatedly increments version monotonically from 1.
            for expected_version in 1..=u64::from(repeats) {
                let ver = world
                    .set_world_lock(Authority::Admin, verb, LockExpr::Const(const_val))
                    .await
                    .map_err(|err| TestCaseError::fail(format!("set_world_lock failed: {err}")))?;
                prop_assert_eq!(ver, expected_version);
            }

            let locks = world
                .world_locks(Authority::Admin)
                .await
                .map_err(|err| TestCaseError::fail(format!("world_locks failed: {err}")))?;
            prop_assert_eq!(locks.len(), 1);

            let eval = world
                .test_world_lock(Authority::Admin, verb, alice.clone(), None)
                .await
                .map_err(|err| TestCaseError::fail(format!("test_world_lock failed: {err}")))?;
            prop_assert!(eval.locked);
            prop_assert_eq!(eval.admitted, const_val);

            // First clear removes the lock; second clear is an idempotent no-op.
            let first_clear = world
                .clear_world_lock(Authority::Admin, verb)
                .await
                .map_err(|err| TestCaseError::fail(format!("clear_world_lock failed: {err}")))?;
            prop_assert!(first_clear);
            let second_clear = world
                .clear_world_lock(Authority::Admin, verb)
                .await
                .map_err(|err| TestCaseError::fail(format!("second clear failed: {err}")))?;
            prop_assert!(!second_clear);

            let after_clear = world
                .world_locks(Authority::Admin)
                .await
                .map_err(|err| TestCaseError::fail(format!("world_locks after clear failed: {err}")))?;
            prop_assert!(after_clear.is_empty());
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn account_tag_add_remove_and_lock_evaluation_via_handle(
        subject in "[a-z][a-z0-9_-]{1,15}",
        tag in "[a-z][a-z0-9_-]{1,15}",
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let mut core = WorldCore::new("admission-tags-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            // Tag mutations and lock dry-runs now require a registered
            // account: sign the subject up in the directory before
            // spawning the handle and operate on its account id.
            let (credential, _) = core
                .directory_mut()
                .sign_up(&subject)
                .map_err(|err| TestCaseError::fail(format!("sign_up subject failed: {err}")))?;
            let subject = core
                .directory()
                .account_for(&credential)
                .ok_or_else(|| TestCaseError::fail("missing account id for subject"))?;
            let world = WorldHandle::spawn(core);

            world
                .set_world_lock(Authority::Admin, Verb::Enter, LockExpr::Tag(tag.clone()))
                .await
                .map_err(|err| TestCaseError::fail(format!("set_world_lock failed: {err}")))?;

            // Before tagging, subject is denied by the tag lock.
            let before = world
                .test_world_lock(Authority::Admin, Verb::Enter, subject.clone(), None)
                .await
                .map_err(|err| TestCaseError::fail(format!("test_world_lock failed: {err}")))?;
            prop_assert!(before.locked);
            prop_assert!(!before.admitted);

            // Adding the tag succeeds once; duplicate add is a no-op returning false.
            let added = world
                .add_tag(Authority::Admin, subject.clone(), tag.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("add_tag failed: {err}")))?;
            prop_assert!(added);
            let dup_add = world
                .add_tag(Authority::Admin, subject.clone(), tag.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("dup add_tag failed: {err}")))?;
            prop_assert!(!dup_add);

            // Tagged subject is now admitted.
            let while_tagged = world
                .test_world_lock(Authority::Admin, Verb::Enter, subject.clone(), None)
                .await
                .map_err(|err| TestCaseError::fail(format!("test_world_lock failed: {err}")))?;
            prop_assert!(while_tagged.admitted);

            // Removing the tag succeeds once; second remove is a no-op returning false.
            let removed = world
                .remove_tag(Authority::Admin, subject.clone(), tag.clone())
                .await
                .map_err(|err| TestCaseError::fail(format!("remove_tag failed: {err}")))?;
            prop_assert!(removed);
            let dup_remove = world
                .remove_tag(Authority::Admin, subject.clone(), tag)
                .await
                .map_err(|err| TestCaseError::fail(format!("dup remove_tag failed: {err}")))?;
            prop_assert!(!dup_remove);

            // After tag removal, subject is denied again.
            let after_remove = world
                .test_world_lock(Authority::Admin, Verb::Enter, subject, None)
                .await
                .map_err(|err| TestCaseError::fail(format!("test_world_lock failed: {err}")))?;
            prop_assert!(!after_remove.admitted);
            Ok(())
        });
        outcome?;
    }

    #[test]
    fn delivery_restores_caller_account_context_on_ok_and_err_updates(
        initial_account in prop::option::of("[a-z0-9_-]{1,16}"),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        fail_update in any::<bool>(),
    ) {
        let rt = build_runtime()?;
        let outcome: Result<(), TestCaseError> = rt.block_on(async move {
            let slot = Arc::new(Mutex::new(initial_account.clone()));
            let program = CallerTrackingProgram {
                current_account: Arc::clone(&slot),
                fail_update,
            };
            let core = WorldCore::new("delivery-caller-world", WorldLimits::default())
                .map_err(|err| TestCaseError::fail(format!("WorldCore::new failed: {err}")))?;
            let world = WorldHandle::spawn_with_program(core, Box::new(program));

            let (_, token) = world
                .issue("player", WorldScopes::ALL)
                .await
                .map_err(|err| TestCaseError::fail(format!("issue failed: {err}")))?;

            let res = world.input(token, payload).await;
            if fail_update {
                prop_assert!(res.is_err());
            } else {
                prop_assert!(res.is_ok());
            }

            // Regardless of update success or failure, the previous caller account must be restored.
            let restored = slot
                .lock()
                .map_err(|_| TestCaseError::fail("caller account mutex poisoned"))?
                .clone();
            prop_assert_eq!(restored, initial_account);
            Ok(())
        });
        outcome?;
    }
}
