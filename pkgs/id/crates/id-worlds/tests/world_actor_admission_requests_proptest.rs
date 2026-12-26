//! Property-based tests for `world::actor::execution::{admission, requests}`
//! via `WorldHandle` public admission lock, tag, and program-wants contracts
//! (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{
    Authority, WorldCore, WorldEvent, WorldHandle, WorldLimits, WorldProgram, WorldScopes,
};
use proptest::prelude::*;

struct MalformedWantsProgram;

impl WorldProgram for MalformedWantsProgram {
    fn update(&mut self, _event: &WorldEvent) -> anyhow::Result<()> {
        Ok(())
    }

    fn wants(&mut self) -> anyhow::Result<Option<String>> {
        Ok(Some("{not valid json".to_owned()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn world_handle_admission_lock_version_monotonic_and_dry_run_invariants(
        verb_idx in 0usize..Verb::ALL.len(),
        allow_all in any::<bool>(),
        repeats in 1usize..=4,
        subject in "[a-z0-9_-]{3,20}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let mut core = WorldCore::new("admit-lock-prop", WorldLimits::default()).unwrap();
            // Lock dry-runs now require a registered account: sign the
            // subject up in the directory before spawning the handle and
            // evaluate locks against its account id.
            let (credential, _) = core.directory_mut().sign_up(&subject).unwrap();
            let subject = core.directory().account_for(&credential).unwrap();
            let handle = WorldHandle::spawn(core);
            let verb = Verb::ALL[verb_idx];
            let lock = if allow_all {
                LockExpr::AllOf(Vec::new())
            } else {
                LockExpr::AnyOf(Vec::new())
            };

            let before = handle
                .test_world_lock(Authority::Admin, verb, &subject, None)
                .await
                .unwrap();
            assert!(!before.locked);
            assert!(before.admitted);

            let mut prev_version = 0u64;
            for _ in 0..repeats {
                let version = handle
                    .set_world_lock(Authority::Admin, verb, lock.clone())
                    .await
                    .unwrap();
                assert!(version > prev_version);
                prev_version = version;
            }

            let locks = handle.world_locks(Authority::Admin).await.unwrap();
            assert_eq!(locks.len(), 1);
            assert_eq!(locks[0].verb, verb);
            assert_eq!(locks[0].version, prev_version);

            let tested = handle
                .test_world_lock(Authority::Admin, verb, &subject, None)
                .await
                .unwrap();
            assert!(tested.locked);
            assert_eq!(tested.admitted, allow_all);

            assert!(handle.clear_world_lock(Authority::Admin, verb).await.unwrap());
            assert!(!handle.clear_world_lock(Authority::Admin, verb).await.unwrap());

            let after = handle
                .test_world_lock(Authority::Admin, verb, &subject, None)
                .await
                .unwrap();
            assert!(!after.locked);
            assert!(after.admitted);
        });
    }

    #[test]
    fn world_handle_tag_mutation_idempotency_and_unprivileged_rejection(
        subject in "[a-z0-9_-]{3,20}",
        tag in "[a-z][a-z0-9_-]{1,16}",
        unpriv_key in "[0-9a-f]{64}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let mut core = WorldCore::new("admit-tag-prop", WorldLimits::default()).unwrap();
            // Tag mutations now require a registered account: sign the
            // subject up in the directory before spawning the handle and
            // tag its account id.
            let (credential, _) = core.directory_mut().sign_up(&subject).unwrap();
            let subject = core.directory().account_for(&credential).unwrap();
            let handle = WorldHandle::spawn(core);

            // Admin tag additions and removals are idempotent.
            assert!(handle.add_tag(Authority::Admin, &subject, &tag).await.unwrap());
            assert!(!handle.add_tag(Authority::Admin, &subject, &tag).await.unwrap());
            assert!(handle.remove_tag(Authority::Admin, &subject, &tag).await.unwrap());
            assert!(!handle.remove_tag(Authority::Admin, &subject, &tag).await.unwrap());

            // An unprivileged signed caller without world powers is refused.
            let unpriv = Authority::Signed(unpriv_key);
            assert!(handle.add_tag(unpriv.clone(), &subject, &tag).await.is_err());
            assert!(handle.remove_tag(unpriv.clone(), &subject, &tag).await.is_err());
            assert!(handle.world_locks(unpriv.clone()).await.is_err());
            assert!(
                handle
                    .set_world_lock(unpriv, Verb::ALL[0], LockExpr::AllOf(Vec::new()))
                    .await
                    .is_err()
            );
        });
    }

    #[test]
    fn world_handle_invalid_program_wants_marks_program_unhealthy(
        payload in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async move {
            let core = WorldCore::new("req-wants-prop", WorldLimits::default()).unwrap();
            let handle = WorldHandle::spawn_with_program(core, Box::new(MalformedWantsProgram));

            // The actor now runs an `after_change` pass at open, so the
            // malformed `wants` is fenced before any input arrives; the
            // property is that the program ends up marked unhealthy
            // rather than panicking or silently serving the bad wants.
            let (_participant, token) = handle
                .issue("tester", WorldScopes::JOIN.union(WorldScopes::INPUT))
                .await
                .unwrap();
            let _ = handle.input(token, payload).await;

            assert!(!handle.program_healthy().await.unwrap());
        });
    }
}
