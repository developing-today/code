//! Property-based tests for `world::core::governance_grants`,
//! `world::core::governance_replay`, and `world::core::admission_locks`
//! public journal wire contracts and `WorldHandle` runtime invariants.
//!
//! ABI scope: host-side native Rust property test exercising admission locks,
//! account tags, governance grant journal serialization, and `WorldHandle`
//! lock/governance lifecycles in-process. Does not export or invoke Wasm32
//! guest `plaza_*` (`../../../examples/roc-world/ABI.md`), browser Wasm32
//! `web_*` (`../../../examples/roc-web-wasm/ABI.md`), or native `x64musl`
//! stdio (`../../../examples/roc-stdio/platform.roc`) FFI symbols directly.

use id_caps::admission_lock::{LockExpr, Verb};
use id_caps::governance::GovernanceScopes;
use id_worlds::world::{
    Authority, CapabilityBounds, JOURNAL_VERSION_ADMISSION_LOCKS,
    JOURNAL_VERSION_GOVERNANCE_GRANTS, JournalEntry, MAX_JOURNAL_VERSION, WorldCore, WorldHandle,
    WorldLimits, WorldScopes, journal_version_required_by,
};
use proptest::prelude::*;

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop::sample::select(vec![
        Verb::Enter,
        Verb::Use,
        Verb::Speak,
        Verb::Build,
        Verb::Delegate,
    ])
}

fn tag_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn lock_expr_strategy() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        tag_strategy().prop_map(LockExpr::Tag),
        tag_strategy().prop_map(|t| LockExpr::Not(Box::new(LockExpr::Tag(t)))),
    ]
}

fn governance_subset_strategy() -> impl Strategy<Value = GovernanceScopes> {
    prop::sample::select(vec![
        GovernanceScopes::FLAG,
        GovernanceScopes::DELEGATE,
        GovernanceScopes::FLAG.union(GovernanceScopes::DELEGATE),
        GovernanceScopes::SUCCEED,
    ])
}

proptest! {
    #[test]
    fn prop_lock_set_and_clear_journal_roundtrip_and_version(
        verb in verb_strategy(),
        lock in lock_expr_strategy(),
        version in 1u64..=10_000u64,
        at_ms in prop::option::of(any::<u64>()),
    ) {
        let set_entry = JournalEntry::LockSet {
            domain: "world".to_owned(),
            verb,
            lock,
            version,
            by: None,
            at_ms,
        };
        let set_ver = journal_version_required_by(&set_entry);
        prop_assert_eq!(set_ver, JOURNAL_VERSION_ADMISSION_LOCKS);
        prop_assert!(set_ver <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_value(&set_entry);
        prop_assert!(encoded.is_ok());
        if let Ok(val) = encoded {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, set_entry);
            }
        }

        let clear_entry = JournalEntry::LockCleared {
            domain: "world".to_owned(),
            verb,
            by: None,
            at_ms,
        };
        let clear_ver = journal_version_required_by(&clear_entry);
        prop_assert_eq!(clear_ver, JOURNAL_VERSION_ADMISSION_LOCKS);
        prop_assert!(clear_ver <= MAX_JOURNAL_VERSION);

        let clear_enc = serde_json::to_value(&clear_entry);
        prop_assert!(clear_enc.is_ok());
        if let Ok(val) = clear_enc {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, clear_entry);
            }
        }
    }

    #[test]
    fn prop_tag_added_and_removed_journal_roundtrip_and_version(
        subject in "[a-z0-9]{4,16}",
        tag in tag_strategy(),
        at_ms in prop::option::of(any::<u64>()),
    ) {
        let add_entry = JournalEntry::TagAdded {
            subject: subject.clone(),
            tag: tag.clone(),
            by: None,
            at_ms,
        };
        let add_ver = journal_version_required_by(&add_entry);
        prop_assert_eq!(add_ver, JOURNAL_VERSION_ADMISSION_LOCKS);
        prop_assert!(add_ver <= MAX_JOURNAL_VERSION);

        let add_enc = serde_json::to_value(&add_entry);
        prop_assert!(add_enc.is_ok());
        if let Ok(val) = add_enc {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, add_entry);
            }
        }

        let rm_entry = JournalEntry::TagRemoved {
            subject,
            tag,
            by: None,
            at_ms,
        };
        let rm_ver = journal_version_required_by(&rm_entry);
        prop_assert_eq!(rm_ver, JOURNAL_VERSION_ADMISSION_LOCKS);
        prop_assert!(rm_ver <= MAX_JOURNAL_VERSION);

        let rm_enc = serde_json::to_value(&rm_entry);
        prop_assert!(rm_enc.is_ok());
        if let Ok(val) = rm_enc {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, rm_entry);
            }
        }
    }

    #[test]
    fn prop_governance_granted_journal_roundtrip_and_version(
        participant_id in 1u64..=100_000u64,
        scopes in governance_subset_strategy(),
        delegated_by in prop::option::of(1u64..=100_000u64),
    ) {
        let entry = JournalEntry::GovernanceGranted {
            participant_id,
            scopes,
            delegated_by,
        };
        let req_ver = journal_version_required_by(&entry);
        prop_assert_eq!(req_ver, JOURNAL_VERSION_GOVERNANCE_GRANTS);
        prop_assert!(req_ver <= MAX_JOURNAL_VERSION);

        let encoded = serde_json::to_value(&entry);
        prop_assert!(encoded.is_ok());
        if let Ok(val) = encoded {
            let decoded: Result<JournalEntry, _> = serde_json::from_value(val);
            prop_assert!(decoded.is_ok());
            if let Ok(back) = decoded {
                prop_assert_eq!(back, entry);
            }
        }
    }

    #[test]
    fn prop_world_handle_lock_lifecycle_and_dry_run_test(
        verb in verb_strategy(),
        tag in tag_strategy(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let mut core = WorldCore::new("gov-lock-prop-world", WorldLimits::default())?;
            let (credential, _) = core.directory_mut().sign_up("Alice")?;
            let Some(account_id) = core.directory().account_for(&credential) else {
                anyhow::bail!("missing account id after sign_up");
            };
            let handle = WorldHandle::spawn(core);

            let lock_expr = LockExpr::Not(Box::new(LockExpr::Tag(tag.clone())));
            let v1 = handle
                .set_world_lock(Authority::Admin, verb, lock_expr.clone())
                .await?;
            anyhow::ensure!(v1 == 1, "first lock version must be 1");

            let v2 = handle
                .set_world_lock(Authority::Admin, verb, lock_expr)
                .await?;
            anyhow::ensure!(v2 == 2, "second lock version must increment monotonically");

            let locks = handle.world_locks(Authority::Admin).await?;
            anyhow::ensure!(
                locks.iter().any(|info| info.verb == verb && info.version == 2),
                "world_locks must reflect latest lock version"
            );

            let before_tag = handle
                .test_world_lock(Authority::Admin, verb, account_id.clone(), None)
                .await?;
            anyhow::ensure!(before_tag.locked && before_tag.admitted);

            let added = handle
                .add_tag(Authority::Admin, account_id.clone(), tag.clone())
                .await?;
            anyhow::ensure!(added, "first add_tag must return true");
            let added_again = handle
                .add_tag(Authority::Admin, account_id.clone(), tag.clone())
                .await?;
            anyhow::ensure!(!added_again, "duplicate add_tag must return false");

            let while_tagged = handle
                .test_world_lock(Authority::Admin, verb, account_id.clone(), None)
                .await?;
            anyhow::ensure!(while_tagged.locked && !while_tagged.admitted);

            let removed = handle
                .remove_tag(Authority::Admin, account_id.clone(), tag.clone())
                .await?;
            anyhow::ensure!(removed, "first remove_tag must return true");
            let removed_again = handle
                .remove_tag(Authority::Admin, account_id.clone(), tag)
                .await?;
            anyhow::ensure!(!removed_again, "duplicate remove_tag must return false");

            let after_untag = handle
                .test_world_lock(Authority::Admin, verb, account_id, None)
                .await?;
            anyhow::ensure!(after_untag.locked && after_untag.admitted);

            let cleared = handle.clear_world_lock(Authority::Admin, verb).await?;
            anyhow::ensure!(cleared, "first clear_world_lock must return true");
            let cleared_again = handle.clear_world_lock(Authority::Admin, verb).await?;
            anyhow::ensure!(!cleared_again, "second clear_world_lock must return false");

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }

    #[test]
    fn prop_world_handle_governance_bootstrap_and_attenuating_delegation(
        root_name in "[a-z]{3,10}",
        child_name in "[a-z]{3,10}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        let Ok(rt) = rt else {
            return Ok(());
        };

        let result: anyhow::Result<()> = rt.block_on(async {
            let mut core = WorldCore::new("gov-deleg-prop-world", WorldLimits::default())?;
            let (root_p, root_token) = core.issue_capability(
                &root_name,
                WorldScopes::GUEST,
                CapabilityBounds::default(),
            )?;
            let (child_p, child_token) = core.issue_capability(
                &child_name,
                WorldScopes::GUEST,
                CapabilityBounds::default(),
            )?;
            let (_, grand_token) = core.issue_capability(
                "grandchild",
                WorldScopes::GUEST,
                CapabilityBounds::default(),
            )?;
            let handle = WorldHandle::spawn(core);

            let root_scopes = GovernanceScopes::FLAG.union(GovernanceScopes::DELEGATE);
            let granted_id = handle
                .trusted_bootstrap_governance(Authority::Admin, root_token.clone(), root_scopes)
                .await?;
            anyhow::ensure!(granted_id == root_p.id);

            let auth_id = handle
                .authorize_governance(root_token.clone(), GovernanceScopes::FLAG)
                .await?;
            anyhow::ensure!(auth_id == root_p.id);

            // Escalating beyond root_scopes (e.g., SUCCEED) must fail.
            anyhow::ensure!(
                handle
                    .delegate_governance(
                        root_token.clone(),
                        child_token.clone(),
                        GovernanceScopes::SUCCEED
                    )
                    .await
                    .is_err()
            );

            // Attenuating delegation to FLAG (without DELEGATE) must succeed.
            let child_id = handle
                .delegate_governance(root_token, child_token.clone(), GovernanceScopes::FLAG)
                .await?;
            anyhow::ensure!(child_id == child_p.id);

            let child_auth = handle
                .authorize_governance(child_token.clone(), GovernanceScopes::FLAG)
                .await?;
            anyhow::ensure!(child_auth == child_p.id);

            // Child lacks DELEGATE, so further delegation must fail.
            anyhow::ensure!(
                handle
                    .delegate_governance(child_token, grand_token, GovernanceScopes::FLAG)
                    .await
                    .is_err()
            );

            handle.shutdown().await?;
            Ok(())
        });
        prop_assert!(result.is_ok());
    }
}
