//! Contract tests locking the `id.storage-needs/v1` and `id.storage-binding/v1`
//! declarations against `WANTS_PROTOCOL.md` (`pkgs/id/crates/id-caps`).
//!
//! Covers:
//! - Schema & limit parity (`STORAGE_NEEDS_SCHEMA`, `STORAGE_BINDING_SCHEMA`,
//!   `MAX_NEED_NAME_BYTES == MAX_STORE_NAME_BYTES == world_caps::MAX_NAME_BYTES`).
//! - Location/backend field refusal precedence over missing/unknown `kind`.
//! - Need-kind parsing, defaults (`required = true`, optional flags `false`),
//!   retention grammar (`forever`, `days(N)`, `compact_after(N)`), blob
//!   `max_object_bytes <= max_total_bytes`, and ephemeral scratch non-persistence.
//! - Fail-closed operator plane binding (`bind_storage_needs`), multi-shortfall
//!   accumulation, deterministic lexicographical capacity accounting, orphan
//!   binding detection, and launch-readiness gating on required vs optional needs.
//! - `proptest!` property checks for identifier validation, retention parsing,
//!   blob size invariants, and deterministic binding capacity conservation.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::storage_binding::{
    BindingOutcome, MAX_STORE_NAME_BYTES, STORAGE_BINDING_SCHEMA, Shortfall, StorageBindingError,
    StoragePlane, StorageStore, StoreBackend, StoreDurability, bind_storage_needs,
    storage_plane_from_toml,
};
use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, MAX_NEED_NAME_BYTES,
    NeedKind, NeedSpec, Retention, STORAGE_NEEDS_SCHEMA, SharedScope, StorageNeed, StorageNeeds,
    StorageNeedsError, storage_needs_from_app_toml,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use proptest::prelude::*;

#[test]
fn schema_constants_and_name_length_align_with_wants_protocol_limits() {
    assert_eq!(STORAGE_NEEDS_SCHEMA, "id.storage-needs/v1");
    assert_eq!(STORAGE_BINDING_SCHEMA, "id.storage-binding/v1");
    assert_eq!(MAX_NEED_NAME_BYTES, 64);
    assert_eq!(MAX_STORE_NAME_BYTES, 64);
    assert_eq!(MAX_NEED_NAME_BYTES, MAX_NAME_BYTES);
    assert_eq!(MAX_STORE_NAME_BYTES, MAX_NAME_BYTES);
    assert_eq!(LOCATION_FIELDS.len(), 15);
}

#[test]
fn need_kind_ordering_and_backend_tables_round_trip() {
    assert_eq!(NeedKind::ALL.len(), 4);
    for kind in NeedKind::ALL {
        assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        assert_eq!(format!("{kind}"), kind.as_str());
    }
    assert!(NeedKind::DurableJournal.is_durable());
    assert!(NeedKind::BlobQuota.is_durable());
    assert!(NeedKind::KvScoped.is_durable());
    assert!(!NeedKind::EphemeralSessionScratch.is_durable());
    assert_eq!(NeedKind::parse("unknown"), None);

    assert_eq!(JournalOrdering::ALL.len(), 2);
    for ordering in JournalOrdering::ALL {
        assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
    }
    assert_eq!(JournalOrdering::parse("linear"), None);

    assert_eq!(StoreBackend::ALL.len(), 8);
    for backend in StoreBackend::ALL {
        assert_eq!(StoreBackend::parse(backend.as_str()), Some(backend));
        assert_eq!(format!("{backend}"), backend.as_str());
    }
    assert_eq!(StoreBackend::parse("s3"), None);

    assert_eq!(
        StoreDurability::ALL,
        [
            StoreDurability::Ephemeral,
            StoreDurability::SyncLocal,
            StoreDurability::ReplicatedQuorum,
        ]
    );
    assert!(StoreDurability::Ephemeral < StoreDurability::SyncLocal);
    assert!(StoreDurability::SyncLocal < StoreDurability::ReplicatedQuorum);
    for level in StoreDurability::ALL {
        assert_eq!(StoreDurability::parse(level.as_str()), Some(level));
        assert_eq!(format!("{level}"), level.as_str());
    }
}

#[test]
fn location_fields_take_precedence_over_missing_or_unknown_kind() {
    for field in LOCATION_FIELDS {
        let missing_kind = format!("[storage.needs.log]\n{field} = \"/var/data\"\n");
        assert_eq!(
            storage_needs_from_app_toml(&missing_kind),
            Err(StorageNeedsError::LocationField {
                need: String::from("log"),
                field: String::from(*field),
            })
        );

        let unknown_kind = format!(
            "[storage.needs.log]\nkind = \"bogus_kind\"\n{field} = \"redb://local\"\n"
        );
        assert_eq!(
            storage_needs_from_app_toml(&unknown_kind),
            Err(StorageNeedsError::LocationField {
                need: String::from("log"),
                field: String::from(*field),
            })
        );
    }
}

#[test]
fn unknown_fields_and_invalid_structures_fail_closed() {
    let cross_kind = "\
[storage.needs.kv]
kind = \"kv_scoped\"
scope = \"world\"
max_bytes = 1024
range_read = true
";
    assert_eq!(
        storage_needs_from_app_toml(cross_kind),
        Err(StorageNeedsError::UnknownField {
            need: String::from("kv"),
            field: String::from("range_read"),
        })
    );

    assert_eq!(
        storage_needs_from_app_toml("storage = \"inline\"\n"),
        Err(StorageNeedsError::NotATable("storage"))
    );
    assert_eq!(
        storage_needs_from_app_toml("[storage]\nneeds = 42\n"),
        Err(StorageNeedsError::NotATable("storage.needs"))
    );
    assert_eq!(
        storage_needs_from_app_toml("[storage.needs]\ncache = true\n"),
        Err(StorageNeedsError::NeedNotATable(String::from("cache")))
    );
    assert!(matches!(
        storage_needs_from_app_toml("[storage.needs.broken\n"),
        Err(StorageNeedsError::Toml(_))
    ));
}

#[test]
fn blob_object_limit_and_scratch_restart_rules_are_enforced() {
    let blob_bad = "\
[storage.needs.assets]
kind = \"blob_quota\"
scope = \"world_user\"
max_total_bytes = 4096
max_object_bytes = 4097
access = \"shared_authorized\"
";
    assert_eq!(
        storage_needs_from_app_toml(blob_bad),
        Err(StorageNeedsError::ObjectExceedsTotal {
            need: String::from("assets"),
        })
    );

    let scratch_bad = "\
[storage.needs.tmp]
kind = \"ephemeral_session_scratch\"
max_bytes = 1024
survives_restart = true
";
    assert_eq!(
        storage_needs_from_app_toml(scratch_bad),
        Err(StorageNeedsError::ScratchSurvivesRestart {
            need: String::from("tmp"),
        })
    );
}

#[test]
fn journal_omitted_and_explicit_durability_parse_cleanly() -> Result<(), String> {
    let doc = "\
[storage.needs.events]
kind = \"durable_journal\"
scope = \"composite\"
ordering = \"causal_dag\"
max_entry_bytes = 2048
retention = \"compact_after(512)\"

[storage.needs.audit]
kind = \"durable_journal\"
scope = \"world_run\"
ordering = \"strict_chain\"
max_entry_bytes = 4096
retention = \"forever\"
durability = \"sync_local\"
";
    let parsed = storage_needs_from_app_toml(doc).map_err(|err| format!("{err}"))?;
    assert!(!parsed.is_empty());
    assert!(!parsed.is_ephemeral_only());
    let Some(events) = parsed.needs.get("events") else {
        return Err(String::from("missing events need"));
    };
    assert!(events.required);
    assert_eq!(events.spec.kind(), NeedKind::DurableJournal);
    assert_eq!(
        events.spec,
        NeedSpec::DurableJournal {
            scope: JournalScope::Composite,
            ordering: JournalOrdering::CausalDag,
            max_entry_bytes: 2048,
            retention: Retention::CompactAfter(512),
            durability: None,
        }
    );
    let Some(audit) = parsed.needs.get("audit") else {
        return Err(String::from("missing audit need"));
    };
    assert_eq!(
        audit.spec,
        NeedSpec::DurableJournal {
            scope: JournalScope::WorldRun,
            ordering: JournalOrdering::StrictChain,
            max_entry_bytes: 4096,
            retention: Retention::Forever,
            durability: Some(Durability::SyncLocal),
        }
    );
    Ok(())
}

#[test]
fn binding_fail_closed_accumulates_shortfalls_and_respects_required_flag() -> Result<(), String> {
    let app_toml = "\
[storage.needs.journal_req]
kind = \"durable_journal\"
scope = \"world_run\"
ordering = \"strict_chain\"
max_entry_bytes = 4096
retention = \"forever\"
durability = \"replicated_quorum\"
required = true

[storage.needs.kv_opt]
kind = \"kv_scoped\"
scope = \"user\"
max_bytes = 2048
atomic_batch = true
required = false

[storage.needs.scratch_req]
kind = \"ephemeral_session_scratch\"
max_bytes = 1024
required = true
";
    let plane_toml = "\
[storage.stores.weak_store]
backend = \"redb\"
kinds = [\"durable_journal\", \"ephemeral_session_scratch\"]
durability = \"ephemeral\"
session_wipe = false

[storage.bindings]
journal_req = \"weak_store\"
kv_opt = \"weak_store\"
scratch_req = \"weak_store\"
dangling_need = \"weak_store\"
";
    let needs = storage_needs_from_app_toml(app_toml).map_err(|err| format!("{err}"))?;
    assert!(matches!(
        needs.needs.get("journal_req").map(|n| &n.spec),
        Some(NeedSpec::DurableJournal {
            durability: Some(Durability::ReplicatedQuorum),
            ..
        })
    ));
    let plane = storage_plane_from_toml(plane_toml).map_err(|err| format!("{err}"))?;
    let report = bind_storage_needs(&needs, &plane);

    assert!(!report.is_launch_ready(&needs));
    assert_eq!(report.shortfall_count(), 3);
    assert_eq!(report.bound_store("journal_req"), None);
    assert_eq!(report.orphan_bindings, vec![String::from("dangling_need")]);

    // journal_req fails both durability and omitted orderings (fail-closed).
    assert_eq!(
        report.outcomes.get("journal_req"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::DurabilityBelowNeed {
                store: String::from("weak_store"),
                offered: StoreDurability::Ephemeral,
                floor: StoreDurability::ReplicatedQuorum,
            },
            Shortfall::OrderingNotOffered {
                store: String::from("weak_store"),
                wanted: JournalOrdering::StrictChain,
            },
        ]))
    );

    // kv_opt fails kind, durability (sync_local floor), and atomic_batch.
    assert_eq!(
        report.outcomes.get("kv_opt"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::KindNotServed {
                store: String::from("weak_store"),
            },
            Shortfall::DurabilityBelowNeed {
                store: String::from("weak_store"),
                offered: StoreDurability::Ephemeral,
                floor: StoreDurability::SyncLocal,
            },
            Shortfall::FeatureMissing {
                store: String::from("weak_store"),
                feature: "atomic_batch",
            },
        ]))
    );

    // scratch_req fails session_wipe only (no durability floor on scratch).
    assert_eq!(
        report.outcomes.get("scratch_req"),
        Some(&BindingOutcome::Shortfall(vec![
            Shortfall::ScratchNotWipable {
                store: String::from("weak_store"),
            },
        ]))
    );
    Ok(())
}

#[test]
fn optional_shortfall_still_allows_launch_ready() -> Result<(), String> {
    let app_toml = "\
[storage.needs.core_kv]
kind = \"kv_scoped\"
scope = \"world\"
max_bytes = 512
required = true

[storage.needs.optional_blob]
kind = \"blob_quota\"
scope = \"world\"
max_total_bytes = 4096
max_object_bytes = 1024
access = \"private_world\"
range_read = true
required = false
";
    let plane_toml = "\
[storage.stores.local_kv]
backend = \"redb\"
kinds = [\"kv_scoped\"]
durability = \"sync_local\"
max_bytes = 1024

[storage.bindings]
core_kv = \"local_kv\"
";
    let needs = storage_needs_from_app_toml(app_toml).map_err(|err| format!("{err}"))?;
    let plane = storage_plane_from_toml(plane_toml).map_err(|err| format!("{err}"))?;
    let report = bind_storage_needs(&needs, &plane);

    assert!(report.is_launch_ready(&needs));
    assert_eq!(report.bound_store("core_kv"), Some("local_kv"));
    assert_eq!(
        report.outcomes.get("optional_blob"),
        Some(&BindingOutcome::Shortfall(vec![Shortfall::NoBinding]))
    );
    assert_eq!(report.shortfall_count(), 1);
    Ok(())
}

#[test]
fn plane_parser_rejects_empty_duplicate_kinds_and_unknown_store_bindings() {
    let empty_kinds = "\
[storage.stores.s1]
backend = \"redb\"
kinds = []
durability = \"sync_local\"
";
    assert_eq!(
        storage_plane_from_toml(empty_kinds),
        Err(StorageBindingError::EmptyKinds {
            store: String::from("s1"),
        })
    );

    let dup_kinds = "\
[storage.stores.s1]
backend = \"redb\"
kinds = [\"kv_scoped\", \"kv_scoped\"]
durability = \"sync_local\"
";
    assert_eq!(
        storage_plane_from_toml(dup_kinds),
        Err(StorageBindingError::DuplicateKind {
            store: String::from("s1"),
            kind: String::from("kv_scoped"),
        })
    );

    let unknown_store = "\
[storage.bindings]
my_need = \"ghost_store\"
";
    assert_eq!(
        storage_plane_from_toml(unknown_store),
        Err(StorageBindingError::UnknownStore {
            need: String::from("my_need"),
            store: String::from("ghost_store"),
        })
    );
}

#[test]
fn hand_built_plane_with_missing_store_reports_kind_not_served_without_panicking() {
    let mut needs_map = BTreeMap::new();
    needs_map.insert(
        String::from("prefs"),
        StorageNeed {
            spec: NeedSpec::KvScoped {
                scope: SharedScope::User,
                max_bytes: 64,
                atomic_batch: false,
            },
            required: true,
        },
    );
    let needs = StorageNeeds { needs: needs_map };

    let mut bindings = BTreeMap::new();
    bindings.insert(String::from("prefs"), String::from("missing_store"));
    let plane = StoragePlane {
        stores: BTreeMap::new(),
        bindings,
    };

    let report = bind_storage_needs(&needs, &plane);
    assert!(!report.is_launch_ready(&needs));
    assert_eq!(
        report.outcomes.get("prefs"),
        Some(&BindingOutcome::Shortfall(vec![Shortfall::KindNotServed {
            store: String::from("missing_store"),
        }]))
    );
}

proptest! {
    #[test]
    fn valid_lowercase_need_names_within_limit_parse(
        name in "[a-z][a-z0-9_]{0,63}",
        max_bytes in 1u64..=10_000_000u64,
    ) {
        let doc = format!(
            "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n"
        );
        let parsed = storage_needs_from_app_toml(&doc);
        prop_assert!(parsed.is_ok());
        if let Ok(needs) = parsed {
            prop_assert!(needs.is_ephemeral_only());
            prop_assert_eq!(needs.needs.len(), 1);
            prop_assert!(needs.needs.contains_key(&name));
        }
    }

    #[test]
    fn need_names_exceeding_max_bytes_are_rejected(extra in 1usize..=32usize) {
        let name = "a".repeat(MAX_NEED_NAME_BYTES + extra);
        let doc = format!(
            "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        let res = storage_needs_from_app_toml(&doc);
        prop_assert_eq!(res, Err(StorageNeedsError::InvalidName(name)));
    }

    #[test]
    fn retention_days_and_compact_after_parse_positive_counts(
        days in 1u64..=1_000_000u64,
        entries in 1u64..=1_000_000u64,
    ) {
        let doc_days = format!(
            "[storage.needs.j]\nkind = \"durable_journal\"\nscope = \"user\"\nordering = \"strict_chain\"\nmax_entry_bytes = 64\nretention = \"days({days})\"\n"
        );
        let parsed_days = storage_needs_from_app_toml(&doc_days);
        prop_assert!(matches!(
            parsed_days.as_ref().ok().and_then(|n| n.needs.get("j")).map(|n| &n.spec),
            Some(NeedSpec::DurableJournal { retention: Retention::Days(d), .. }) if *d == days
        ), "expected Some");

        let doc_compact = format!(
            "[storage.needs.j]\nkind = \"durable_journal\"\nscope = \"session\"\nordering = \"causal_dag\"\nmax_entry_bytes = 64\nretention = \"compact_after({entries})\"\n"
        );
        let parsed_compact = storage_needs_from_app_toml(&doc_compact);
        prop_assert!(matches!(
            parsed_compact.as_ref().ok().and_then(|n| n.needs.get("j")).map(|n| &n.spec),
            Some(NeedSpec::DurableJournal { retention: Retention::CompactAfter(e), .. }) if *e == entries
        ), "expected Some");
    }

    #[test]
    fn blob_quota_accepts_object_le_total_and_rejects_object_gt_total(
        total in 1u64..=10_000_000u64,
        object in 1u64..=10_000_000u64,
        access in prop::sample::select(&["private_world", "shared_authorized", "public_dedup"][..]),
    ) {
        let doc = format!(
            "[storage.needs.blobs]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {object}\naccess = \"{access}\"\n"
        );
        let res = storage_needs_from_app_toml(&doc);
        if object <= total {
            prop_assert!(res.is_ok());
            if let Ok(parsed) = res {
                let expected_access = match access {
                    "private_world" => BlobAccess::PrivateWorld,
                    "shared_authorized" => BlobAccess::SharedAuthorized,
                    _ => BlobAccess::PublicDedup,
                };
                prop_assert!(matches!(
                    parsed.needs.get("blobs").map(|n| &n.spec),
                    Some(NeedSpec::BlobQuota { access: a, .. }) if *a == expected_access
                ), "expected Some");
            }
        } else {
            prop_assert_eq!(
                res,
                Err(StorageNeedsError::ObjectExceedsTotal {
                    need: String::from("blobs"),
                })
            );
        }
    }

    #[test]
    fn lexicographical_capacity_accounting_conserves_store_budget(
        cap in 1u64..=100_000u64,
        a_bytes in 1u64..=60_000u64,
        b_bytes in 1u64..=60_000u64,
    ) {
        let mut needs_map = BTreeMap::new();
        needs_map.insert(
            String::from("a_kv"),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: a_bytes,
                    atomic_batch: false,
                },
                required: true,
            },
        );
        needs_map.insert(
            String::from("b_kv"),
            StorageNeed {
                spec: NeedSpec::KvScoped {
                    scope: SharedScope::World,
                    max_bytes: b_bytes,
                    atomic_batch: false,
                },
                required: true,
            },
        );
        let needs = StorageNeeds { needs: needs_map };

        let mut kinds = BTreeSet::new();
        kinds.insert(NeedKind::KvScoped);
        let mut stores = BTreeMap::new();
        stores.insert(
            String::from("s"),
            StorageStore {
                backend: StoreBackend::Redb,
                kinds,
                max_bytes: Some(cap),
                durability: StoreDurability::SyncLocal,
                range_read: false,
                atomic_batch: false,
                session_wipe: false,
                orderings: BTreeSet::new(),
            },
        );
        let mut bindings = BTreeMap::new();
        bindings.insert(String::from("a_kv"), String::from("s"));
        bindings.insert(String::from("b_kv"), String::from("s"));
        let plane = StoragePlane { stores, bindings };

        let report = bind_storage_needs(&needs, &plane);
        let a_bound = report.bound_store("a_kv").is_some();
        let b_bound = report.bound_store("b_kv").is_some();

        prop_assert_eq!(a_bound, a_bytes <= cap);
        let rem_after_a = if a_bound { cap - a_bytes } else { cap };
        prop_assert_eq!(b_bound, b_bytes <= rem_after_a);
        prop_assert_eq!(report.is_launch_ready(&needs), a_bound && b_bound);
    }
}
