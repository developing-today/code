#![allow(missing_docs)]

use id_caps::admission_lock::{LockExpr, Verb};
use id_worlds::world::{Authority, WorldCore, WorldHandle, WorldLimits};
use proptest::prelude::*;

fn tag_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}"
}

proptest! {
    #[test]
    fn admin_set_list_and_clear_world_lock_roundtrips_version_monotonically(
        verb_idx in 0_usize..5_usize,
        tag_a in tag_name(),
        tag_b in tag_name(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-lock-prop", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);
                    let verb = Verb::ALL[verb_idx];

                    let initial = handle.world_locks(Authority::Admin).await;
                    assert!(initial.is_ok());
                    if let Ok(locks) = initial {
                        assert!(locks.is_empty());
                    }

                    // Clearing an unlocked verb returns false.
                    let cleared_empty = handle.clear_world_lock(Authority::Admin, verb).await;
                    assert_eq!(cleared_empty.ok(), Some(false));

                    // First set yields version 1; second set bumps version monotonically.
                    let v1 = handle
                        .set_world_lock(Authority::Admin, verb, LockExpr::Tag(tag_a))
                        .await;
                    let v2 = handle
                        .set_world_lock(
                            Authority::Admin,
                            verb,
                            LockExpr::Not(Box::new(LockExpr::Tag(tag_b))),
                        )
                        .await;
                    assert!(matches!((v1, v2), (Ok(1), Ok(2))));

                    let listed = handle.world_locks(Authority::Admin).await;
                    if let Ok(locks) = listed {
                        assert_eq!(locks.len(), 1);
                        assert_eq!(locks[0].verb, verb);
                        assert_eq!(locks[0].version, 2);
                    }

                    // Clearing an existing lock returns true, and subsequent clear returns false.
                    assert_eq!(
                        handle.clear_world_lock(Authority::Admin, verb).await.ok(),
                        Some(true)
                    );
                    assert_eq!(
                        handle.clear_world_lock(Authority::Admin, verb).await.ok(),
                        Some(false)
                    );

                    let _ = handle.shutdown().await;
                }
            });
        }
    }

    #[test]
    fn unsigned_non_moderator_cannot_edit_or_list_world_locks(
        verb_idx in 0_usize..5_usize,
        tag in tag_name(),
        key_byte in any::<u8>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-lock-auth", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);
                    let verb = Verb::ALL[verb_idx];
                    let stranger = Authority::Signed(format!("{key_byte:02x}").repeat(32));

                    assert!(
                        handle
                            .set_world_lock(stranger.clone(), verb, LockExpr::Tag(tag))
                            .await
                            .is_err()
                    );
                    assert!(handle.clear_world_lock(stranger.clone(), verb).await.is_err());
                    assert!(handle.world_locks(stranger).await.is_err());

                    let _ = handle.shutdown().await;
                }
            });
        }
    }
}
