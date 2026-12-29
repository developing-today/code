//! Cross-module property-based tests for `lock_diff`, `storage_needs`, and
//! `storage_binding` invariants (Run 112 / `225731z`).

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use id_caps::storage_binding::{
    BindingOutcome, Shortfall, StoragePlane, StorageStore, StoreBackend, StoreDurability,
    bind_storage_needs, storage_plane_from_toml,
};
use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, NeedKind, NeedSpec,
    Retention, SharedScope, StorageNeed, StorageNeeds, StorageNeedsError,
    storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn verb_strategy() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn lock_expr_strategy() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        prop_oneof![
            Just("admin".to_owned()),
            Just("mod".to_owned()),
            Just("member".to_owned()),
        ]
        .prop_map(LockExpr::Role),
        prop_oneof![Just("muted".to_owned()), Just("verified".to_owned())]
            .prop_map(|t| LockExpr::Not(Box::new(LockExpr::Tag(t)))),
        Just(LockExpr::AnyOf(vec![
            LockExpr::Role("admin".to_owned()),
            LockExpr::Tag("verified".to_owned()),
        ])),
        Just(LockExpr::AllOf(vec![
            LockExpr::Role("member".to_owned()),
            LockExpr::Not(Box::new(LockExpr::Tag("muted".to_owned()))),
        ])),
    ]
}

fn domain_locks_strategy() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(verb_strategy(), lock_expr_strategy(), 0..=5)
}

fn probe_strategy() -> impl Strategy<Value = AdmissionFacts> {
    (
        prop::collection::btree_set(
            prop_oneof![
                Just("admin".to_owned()),
                Just("mod".to_owned()),
                Just("member".to_owned()),
            ],
            0..=3,
        ),
        prop::collection::btree_set(
            prop_oneof![Just("muted".to_owned()), Just("verified".to_owned())],
            0..=2,
        ),
    )
        .prop_map(|(roles, tags)| AdmissionFacts {
            agent: [0u8; 32],
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: None,
        })
}

fn valid_ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,20}"
}

proptest! {
    #[test]
    fn lock_diff_reflexivity_and_reverse_duality(
        before in domain_locks_strategy(),
        after in domain_locks_strategy(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        // Strict verb ordering.
        for pair in fwd.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            match (f, r) {
                (
                    LockChange::Added { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Removed { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert!(f.is_added());
                    prop_assert!(r.is_removed());
                    prop_assert_eq!(f.kind_name(), "added");
                    prop_assert_eq!(r.kind_name(), "removed");
                    prop_assert_eq!(f.before_nodes(), None);
                    prop_assert_eq!(f.after_nodes(), Some(*fnodes));
                    prop_assert_eq!(r.before_nodes(), Some(*rnodes));
                    prop_assert_eq!(r.after_nodes(), None);
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                }
                (
                    LockChange::Removed { nodes: fnodes, depth: fdepth, .. },
                    LockChange::Added { nodes: rnodes, depth: rdepth, .. },
                ) => {
                    prop_assert!(f.is_removed());
                    prop_assert!(r.is_added());
                    prop_assert_eq!(fnodes, rnodes);
                    prop_assert_eq!(fdepth, rdepth);
                }
                (
                    LockChange::Changed {
                        before_nodes: fbn,
                        after_nodes: fan,
                        before_depth: fbd,
                        after_depth: fad,
                        ..
                    },
                    LockChange::Changed {
                        before_nodes: rbn,
                        after_nodes: ran,
                        before_depth: rbd,
                        after_depth: rad,
                        ..
                    },
                ) => {
                    prop_assert!(f.is_changed());
                    prop_assert_eq!(f.kind_name(), "changed");
                    prop_assert_eq!(fbn, ran);
                    prop_assert_eq!(fan, rbn);
                    prop_assert_eq!(fbd, rad);
                    prop_assert_eq!(fad, rbd);
                }
                _ => prop_assert!(false, "mismatched forward/reverse lock change variants"),
            }
        }
    }

    #[test]
    fn lock_diff_assess_effect_symmetry_and_reordered_any_of_neutrality(
        before in domain_locks_strategy(),
        after in domain_locks_strategy(),
        verb in verb_strategy(),
        probes in prop::collection::vec(probe_strategy(), 0..=8),
    ) {
        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);

        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);
        prop_assert_eq!(fwd.is_neutral(), fwd == LockEffect::Neutral);

        // Missing verb maps to LockExpr::Const(true).
        if !before.contains_key(&verb) {
            prop_assert_eq!(lock_or_pass(&before, verb), LockExpr::Const(true));
        }

        // Reordering AnyOf children is always neutral.
        let mut set_a = DomainLocks::new();
        let mut set_b = DomainLocks::new();
        set_a.insert(
            verb,
            LockExpr::AnyOf(vec![
                LockExpr::Role("admin".to_owned()),
                LockExpr::Tag("verified".to_owned()),
            ]),
        );
        set_b.insert(
            verb,
            LockExpr::AnyOf(vec![
                LockExpr::Tag("verified".to_owned()),
                LockExpr::Role("admin".to_owned()),
            ]),
        );
        prop_assert_eq!(assess_effect(&set_a, &set_b, verb, &probes), LockEffect::Neutral);
    }

    #[test]
    fn lock_diff_adding_lock_never_widens_and_removing_never_narrows(
        lock in lock_expr_strategy(),
        verb in verb_strategy(),
        probes in prop::collection::vec(probe_strategy(), 0..=8),
    ) {
        let empty = DomainLocks::new();
        let mut with_lock = DomainLocks::new();
        with_lock.insert(verb, lock);

        let added_effect = assess_effect(&empty, &with_lock, verb, &probes);
        prop_assert!(!added_effect.is_widening());

        let removed_effect = assess_effect(&with_lock, &empty, verb, &probes);
        prop_assert!(!removed_effect.is_narrowing());
    }

    #[test]
    fn storage_needs_location_fields_always_rejected_first(
        need_name in valid_ident_strategy(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
    ) {
        let loc_field = LOCATION_FIELDS[loc_idx];
        let toml_doc = format!(
            "[storage.needs.{need_name}]\n{loc_field} = \"/tmp/forbidden\"\n"
        );
        let result = storage_needs_from_app_toml(&toml_doc);
        prop_assert_eq!(
            result,
            Err(StorageNeedsError::LocationField {
                need: need_name,
                field: loc_field.to_owned(),
            })
        );
    }

    #[test]
    fn storage_needs_valid_kinds_and_ephemeral_only_predicate(
        journal_name in "[a-z][a-z0-9_]{0,10}",
        scratch_name in "[a-z][a-z0-9_]{0,10}",
        entry_bytes in 1u64..=65536u64,
        scratch_bytes in 1u64..=65536u64,
        include_journal in any::<bool>(),
    ) {
        prop_assume!(journal_name != scratch_name);
        let doc = if include_journal {
            format!(
                "[storage.needs.{scratch_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {scratch_bytes}\n\n[storage.needs.{journal_name}]\nkind = \"durable_journal\"\nscope = \"world_run\"\nordering = \"strict_chain\"\nmax_entry_bytes = {entry_bytes}\nretention = \"forever\"\n"
            )
        } else {
            format!(
                "[storage.needs.{scratch_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {scratch_bytes}\n"
            )
        };

        let parsed = storage_needs_from_app_toml(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(needs) = parsed {
            prop_assert!(!needs.is_empty());
            prop_assert_eq!(needs.is_ephemeral_only(), !include_journal);
            let req_set: BTreeSet<&str> = needs.required().collect();
            prop_assert!(req_set.contains(scratch_name.as_str()));
            if include_journal {
                prop_assert!(req_set.contains(journal_name.as_str()));
            }
        }
    }

    #[test]
    fn storage_needs_blob_object_exceeds_total_and_scratch_restart_refused(
        need_name in valid_ident_strategy(),
        total_bytes in 1u64..=1_000_000u64,
        object_bytes in 1u64..=1_000_000u64,
    ) {
        let blob_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total_bytes}\nmax_object_bytes = {object_bytes}\naccess = \"private_world\"\n"
        );
        let blob_res = storage_needs_from_app_toml(&blob_doc);
        if object_bytes > total_bytes {
            prop_assert_eq!(
                blob_res,
                Err(StorageNeedsError::ObjectExceedsTotal {
                    need: need_name.clone(),
                })
            );
        } else {
            prop_assert!(blob_res.is_ok());
        }

        let scratch_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\nsurvives_restart = true\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&scratch_doc),
            Err(StorageNeedsError::ScratchSurvivesRestart { need: need_name })
        );
    }

    #[test]
    fn storage_needs_retention_parsing_and_zero_rejection(
        need_name in valid_ident_strategy(),
        count in 1u64..=100_000u64,
        use_days in any::<bool>(),
    ) {
        let ret_str = if use_days {
            format!("days({count})")
        } else {
            format!("compact_after({count})")
        };
        let valid_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"durable_journal\"\nscope = \"session\"\nordering = \"causal_dag\"\nmax_entry_bytes = 4096\nretention = \"{ret_str}\"\n"
        );
        let parsed = storage_needs_from_app_toml(&valid_doc);
        prop_assert!(parsed.is_ok());
        if let Ok(needs) = parsed {
            let expected_ret = if use_days {
                Retention::Days(count)
            } else {
                Retention::CompactAfter(count)
            };
            if let Some(need) = needs.needs.get(&need_name) {
                match need.spec {
                    NeedSpec::DurableJournal { retention, .. } => {
                        prop_assert_eq!(retention, expected_ret);
                    }
                    _ => prop_assert!(false, "expected DurableJournal"),
                }
            }
        }

        let zero_str = if use_days { "days(0)" } else { "compact_after(0)" };
        let invalid_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"durable_journal\"\nscope = \"session\"\nordering = \"causal_dag\"\nmax_entry_bytes = 4096\nretention = \"{zero_str}\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&invalid_doc),
            Err(StorageNeedsError::InvalidValue { field: "retention", .. })
        ), "expected InvalidValue retention");
    }

    #[test]
    fn storage_binding_fail_closed_defaults_and_durability_floor(
        store_name in valid_ident_strategy(),
        need_name in valid_ident_strategy(),
        ordering in prop_oneof![Just(JournalOrdering::StrictChain), Just(JournalOrdering::CausalDag)],
        want_quorum in any::<bool>(),
    ) {
        let plane_toml = format!(
            "[storage.stores.{store_name}]\nbackend = \"redb\"\nkinds = [\"durable_journal\"]\ndurability = \"ephemeral\"\n\n[storage.bindings]\n{need_name} = \"{store_name}\"\n"
        );
        let parsed_plane = storage_plane_from_toml(&plane_toml);
        prop_assert!(parsed_plane.is_ok());
        if let Ok(plane) = parsed_plane {
            let mut needs_map = BTreeMap::new();
            let dur_pref = if want_quorum {
                Some(Durability::ReplicatedQuorum)
            } else {
                None
            };
            needs_map.insert(
                need_name.clone(),
                StorageNeed {
                    spec: NeedSpec::DurableJournal {
                        scope: JournalScope::WorldRun,
                        ordering,
                        max_entry_bytes: 1024,
                        retention: Retention::Forever,
                        durability: dur_pref,
                    },
                    required: true,
                },
            );
            let needs = StorageNeeds { needs: needs_map };
            let report = bind_storage_needs(&needs, &plane);
            prop_assert!(!report.is_launch_ready(&needs));
            prop_assert_eq!(report.bound_store(&need_name), None);
            prop_assert_eq!(report.shortfall_count(), 1);
            let expected_floor = if want_quorum {
                StoreDurability::ReplicatedQuorum
            } else {
                StoreDurability::SyncLocal
            };
            if let Some(BindingOutcome::Shortfall(reasons)) = report.outcomes.get(&need_name) {
                prop_assert!(reasons.contains(&Shortfall::DurabilityBelowNeed {
                    store: store_name.clone(),
                    offered: StoreDurability::Ephemeral,
                    floor: expected_floor,
                }), "expected DurabilityBelowNeed shortfall");
                prop_assert!(reasons.contains(&Shortfall::OrderingNotOffered {
                    store: store_name,
                    wanted: ordering,
                }), "expected OrderingNotOffered shortfall");
            } else {
                prop_assert!(false, "expected Shortfall outcome");
            }
        }
    }

    #[test]
    fn storage_binding_shared_capacity_and_shortfall_non_starvation(
        bytes_a in 1u64..=50_000u64,
        bytes_b in 1u64..=50_000u64,
        capacity in 1u64..=100_000u64,
        a_needs_atomic in any::<bool>(),
    ) {
        let mut stores = BTreeMap::new();
        stores.insert(
            "kv_store".to_owned(),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds: BTreeSet::from([NeedKind::KvScoped]),
                max_bytes: Some(capacity),
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let bindings = BTreeMap::from([
            ("a_first".to_owned(), "kv_store".to_owned()),
            ("b_second".to_owned(), "kv_store".to_owned()),
        ]);
        let plane = StoragePlane { stores, bindings };

        let needs = StorageNeeds {
            needs: BTreeMap::from([
                (
                    "a_first".to_owned(),
                    StorageNeed {
                        spec: NeedSpec::KvScoped {
                            scope: SharedScope::World,
                            max_bytes: bytes_a,
                            atomic_batch: a_needs_atomic,
                        },
                        required: true,
                    },
                ),
                (
                    "b_second".to_owned(),
                    StorageNeed {
                        spec: NeedSpec::KvScoped {
                            scope: SharedScope::World,
                            max_bytes: bytes_b,
                            atomic_batch: false,
                        },
                        required: true,
                    },
                ),
            ]),
        };

        let report = bind_storage_needs(&needs, &plane);
        if a_needs_atomic {
            // a_first fails FeatureMissing and must not consume capacity for b_second.
            prop_assert!(matches!(
                report.outcomes.get("a_first"),
                Some(BindingOutcome::Shortfall(_))
            ));
            if bytes_b <= capacity {
                prop_assert_eq!(report.bound_store("b_second"), Some("kv_store"));
            } else {
                prop_assert_eq!(
                    report.outcomes.get("b_second"),
                    Some(&BindingOutcome::Shortfall(vec![Shortfall::CapacityExceeded {
                        store: "kv_store".to_owned(),
                        need_bytes: bytes_b,
                        remaining_bytes: capacity,
                    }]))
                );
            }
        } else if bytes_a <= capacity {
            prop_assert_eq!(report.bound_store("a_first"), Some("kv_store"));
            let remaining = capacity - bytes_a;
            if bytes_b <= remaining {
                prop_assert_eq!(report.bound_store("b_second"), Some("kv_store"));
            } else {
                prop_assert_eq!(
                    report.outcomes.get("b_second"),
                    Some(&BindingOutcome::Shortfall(vec![Shortfall::CapacityExceeded {
                        store: "kv_store".to_owned(),
                        need_bytes: bytes_b,
                        remaining_bytes: remaining,
                    }]))
                );
            }
        }
    }

    #[test]
    fn storage_binding_launch_readiness_and_orphan_bindings(
        req_bound in any::<bool>(),
        opt_bound in any::<bool>(),
        has_orphan in any::<bool>(),
    ) {
        let mut stores = BTreeMap::new();
        stores.insert(
            "blob_store".to_owned(),
            StorageStore {
                backend: StoreBackend::Iroh,
                kinds: BTreeSet::from([NeedKind::BlobQuota]),
                max_bytes: None,
                durability: StoreDurability::SyncLocal,
                range_read: true,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        if req_bound {
            bindings.insert("req_blobs".to_owned(), "blob_store".to_owned());
        }
        if opt_bound {
            bindings.insert("opt_blobs".to_owned(), "blob_store".to_owned());
        }
        if has_orphan {
            bindings.insert("typo_need".to_owned(), "blob_store".to_owned());
        }
        let plane = StoragePlane { stores, bindings };

        let blob_spec = NeedSpec::BlobQuota {
            scope: SharedScope::World,
            max_total_bytes: 4096,
            max_object_bytes: 1024,
            access: BlobAccess::PrivateWorld,
            range_read: true,
        };
        let needs = StorageNeeds {
            needs: BTreeMap::from([
                (
                    "req_blobs".to_owned(),
                    StorageNeed {
                        spec: blob_spec.clone(),
                        required: true,
                    },
                ),
                (
                    "opt_blobs".to_owned(),
                    StorageNeed {
                        spec: blob_spec,
                        required: false,
                    },
                ),
            ]),
        };

        let report = bind_storage_needs(&needs, &plane);
        prop_assert_eq!(report.is_launch_ready(&needs), req_bound);
        let expected_shortfalls = usize::from(!req_bound) + usize::from(!opt_bound);
        prop_assert_eq!(report.shortfall_count(), expected_shortfalls);
        if has_orphan {
            prop_assert_eq!(report.orphan_bindings, vec!["typo_need".to_owned()]);
        } else {
            prop_assert!(report.orphan_bindings.is_empty());
        }
    }
}
