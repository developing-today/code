//! Property-based tests for `id_caps::storage_needs` (Refs #21498).
//!
//! Covers location/backend field precedence, need name grammar & length bounds,
//! `durable_journal` retention/field parsing, `blob_quota` object<=total invariant,
//! `kv_scoped` and `ephemeral_session_scratch` contracts, cross-kind field
//! isolation, and `StorageNeeds` aggregate helpers.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, MAX_NEED_NAME_BYTES,
    NeedKind, NeedSpec, Retention, SharedScope, StorageNeedsError, storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn arb_valid_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,15}".prop_map(String::from)
}

fn arb_journal_scope() -> impl Strategy<Value = (&'static str, JournalScope)> {
    prop_oneof![
        Just(("world_run", JournalScope::WorldRun)),
        Just(("user", JournalScope::User)),
        Just(("session", JournalScope::Session)),
        Just(("composite", JournalScope::Composite)),
    ]
}

fn arb_journal_ordering() -> impl Strategy<Value = (&'static str, JournalOrdering)> {
    prop_oneof![
        Just(("strict_chain", JournalOrdering::StrictChain)),
        Just(("causal_dag", JournalOrdering::CausalDag)),
    ]
}

fn arb_durability() -> impl Strategy<Value = Option<(&'static str, Durability)>> {
    prop_oneof![
        Just(None),
        Just(Some(("sync_local", Durability::SyncLocal))),
        Just(Some(("replicated_quorum", Durability::ReplicatedQuorum))),
    ]
}

fn arb_shared_scope() -> impl Strategy<Value = (&'static str, SharedScope)> {
    prop_oneof![
        Just(("world", SharedScope::World)),
        Just(("user", SharedScope::User)),
        Just(("world_user", SharedScope::WorldUser)),
    ]
}

fn arb_blob_access() -> impl Strategy<Value = (&'static str, BlobAccess)> {
    prop_oneof![
        Just(("private_world", BlobAccess::PrivateWorld)),
        Just(("shared_authorized", BlobAccess::SharedAuthorized)),
        Just(("public_dedup", BlobAccess::PublicDedup)),
    ]
}

fn arb_retention() -> impl Strategy<Value = (String, Retention)> {
    prop_oneof![
        Just((String::from("forever"), Retention::Forever)),
        (1u64..=u64::MAX).prop_map(|n| (format!("days({n})"), Retention::Days(n))),
        (1u64..=u64::MAX).prop_map(|n| (format!("compact_after({n})"), Retention::CompactAfter(n))),
    ]
}

fn arb_toml_pos_size() -> impl Strategy<Value = u64> {
    1u64..=(i64::MAX as u64)
}

proptest! {
    #[test]
    fn need_kind_and_ordering_bijections_hold(probe in "[a-z_]{1,28}") {
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            prop_assert_eq!(kind.to_string(), kind.as_str());
            prop_assert_eq!(
                kind.is_durable(),
                kind != NeedKind::EphemeralSessionScratch
            );
        }
        let known_kind = NeedKind::ALL.iter().any(|k| k.as_str() == probe);
        prop_assert_eq!(NeedKind::parse(&probe).is_some(), known_kind);

        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }
        let known_ord = JournalOrdering::ALL.iter().any(|o| o.as_str() == probe);
        prop_assert_eq!(JournalOrdering::parse(&probe).is_some(), known_ord);
    }

    #[test]
    fn location_fields_are_refused_before_kind_or_schema_checks(
        need_name in arb_valid_need_name(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
        include_bad_kind in any::<bool>(),
    ) {
        let loc_field = LOCATION_FIELDS[loc_idx];
        let mut doc = format!("[storage.needs.{need_name}]\n{loc_field} = \"local\"\n");
        if include_bad_kind {
            let _ = writeln!(doc, "kind = \"not_a_real_kind\"");
        }
        let err = storage_needs_from_app_toml(&doc);
        prop_assert_eq!(
            err,
            Err(StorageNeedsError::LocationField {
                need: need_name,
                field: String::from(loc_field),
            })
        );
    }

    #[test]
    fn need_name_grammar_and_max_length_are_strictly_enforced(
        valid_len in 1usize..=MAX_NEED_NAME_BYTES,
        excess in 1usize..16,
        bad_start in prop_oneof![Just("0abc"), Just("_abc"), Just("Abc"), Just("a-b"), Just("aB")],
    ) {
        let valid_name = "a".repeat(valid_len);
        let valid_doc = format!(
            "[storage.needs.{valid_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        let parsed = storage_needs_from_app_toml(&valid_doc)
            .map_err(|e| TestCaseError::fail(format!("valid name rejected: {e}")))?;
        prop_assert!(parsed.needs.contains_key(&valid_name));

        let too_long = "a".repeat(MAX_NEED_NAME_BYTES + excess);
        let too_long_doc = format!(
            "[storage.needs.{too_long}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&too_long_doc),
            Err(StorageNeedsError::InvalidName(too_long))
        );

        let bad_doc = format!(
            "[storage.needs.\"{bad_start}\"]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_doc),
            Err(StorageNeedsError::InvalidName(String::from(bad_start)))
        );
    }

    #[test]
    fn durable_journal_roundtrips_all_valid_fields_and_rejects_bad_retention(
        need_name in arb_valid_need_name(),
        (scope_str, scope_val) in arb_journal_scope(),
        (ord_str, ord_val) in arb_journal_ordering(),
        max_entry_bytes in arb_toml_pos_size(),
        (ret_str, ret_val) in arb_retention(),
        durability in arb_durability(),
        required in prop::option::of(any::<bool>()),
        bad_ret in prop_oneof![
            Just("days(0)"),
            Just("compact_after(0)"),
            Just("days(-1)"),
            Just("days(+5)"),
            Just("days( 5 )"),
            Just("days()"),
            Just("hours(10)"),
            Just("forever()"),
        ],
    ) {
        let mut doc = format!(
            "[storage.needs.{need_name}]\nkind = \"durable_journal\"\nscope = \"{scope_str}\"\nordering = \"{ord_str}\"\nmax_entry_bytes = {max_entry_bytes}\nretention = \"{ret_str}\"\n"
        );
        if let Some((dur_str, _)) = durability {
            let _ = writeln!(doc, "durability = \"{dur_str}\"");
        }
        if let Some(req) = required {
            let _ = writeln!(doc, "required = {req}");
        }

        let parsed = storage_needs_from_app_toml(&doc)
            .map_err(|e| TestCaseError::fail(format!("durable_journal failed: {e}")))?;
        let need = parsed
            .needs
            .get(&need_name)
            .ok_or_else(|| TestCaseError::fail("missing parsed need"))?;
        prop_assert_eq!(need.required, required.unwrap_or(true));
        prop_assert_eq!(need.spec.kind(), NeedKind::DurableJournal);
        prop_assert_eq!(
            &need.spec,
            &NeedSpec::DurableJournal {
                scope: scope_val,
                ordering: ord_val,
                max_entry_bytes,
                retention: ret_val,
                durability: durability.map(|(_, d)| d),
            }
        );

        let bad_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"durable_journal\"\nscope = \"{scope_str}\"\nordering = \"{ord_str}\"\nmax_entry_bytes = {max_entry_bytes}\nretention = \"{bad_ret}\"\n"
        );
        let bad_res = storage_needs_from_app_toml(&bad_doc);
        prop_assert!(matches!(
            bad_res,
            Err(StorageNeedsError::InvalidValue {
                field: "retention",
                ..
            })
        ));
    }

    #[test]
    fn blob_quota_enforces_object_le_total_and_defaults(
        need_name in arb_valid_need_name(),
        (scope_str, scope_val) in arb_shared_scope(),
        (access_str, access_val) in arb_blob_access(),
        a in arb_toml_pos_size(),
        b in arb_toml_pos_size(),
        range_read in prop::option::of(any::<bool>()),
        required in prop::option::of(any::<bool>()),
    ) {
        let mut doc = format!(
            "[storage.needs.{need_name}]\nkind = \"blob_quota\"\nscope = \"{scope_str}\"\nmax_total_bytes = {a}\nmax_object_bytes = {b}\naccess = \"{access_str}\"\n"
        );
        if let Some(rr) = range_read {
            let _ = writeln!(doc, "range_read = {rr}");
        }
        if let Some(req) = required {
            let _ = writeln!(doc, "required = {req}");
        }

        let res = storage_needs_from_app_toml(&doc);
        if b > a {
            prop_assert_eq!(res, Err(StorageNeedsError::ObjectExceedsTotal { need: need_name }));
        } else {
            let parsed = res.map_err(|e| TestCaseError::fail(format!("blob_quota failed: {e}")))?;
            let need = parsed
                .needs
                .get(&need_name)
                .ok_or_else(|| TestCaseError::fail("missing blob need"))?;
            prop_assert_eq!(need.required, required.unwrap_or(true));
            prop_assert_eq!(
                &need.spec,
                &NeedSpec::BlobQuota {
                    scope: scope_val,
                    max_total_bytes: a,
                    max_object_bytes: b,
                    access: access_val,
                    range_read: range_read.unwrap_or(false),
                }
            );
        }
    }

    #[test]
    fn kv_scoped_and_ephemeral_scratch_enforce_size_and_restart_rules(
        need_name in arb_valid_need_name(),
        (scope_str, scope_val) in arb_shared_scope(),
        max_bytes in arb_toml_pos_size(),
        bad_size in -100i64..=0i64,
        atomic_batch in prop::option::of(any::<bool>()),
        survives_restart in prop::option::of(any::<bool>()),
    ) {
        let mut kv_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"kv_scoped\"\nscope = \"{scope_str}\"\nmax_bytes = {max_bytes}\n"
        );
        if let Some(ab) = atomic_batch {
            let _ = writeln!(kv_doc, "atomic_batch = {ab}");
        }
        let kv_parsed = storage_needs_from_app_toml(&kv_doc)
            .map_err(|e| TestCaseError::fail(format!("kv_scoped failed: {e}")))?;
        let kv_need = kv_parsed
            .needs
            .get(&need_name)
            .ok_or_else(|| TestCaseError::fail("missing kv need"))?;
        prop_assert_eq!(
            &kv_need.spec,
            &NeedSpec::KvScoped {
                scope: scope_val,
                max_bytes,
                atomic_batch: atomic_batch.unwrap_or(false),
            }
        );

        let bad_kv = format!(
            "[storage.needs.{need_name}]\nkind = \"kv_scoped\"\nscope = \"{scope_str}\"\nmax_bytes = {bad_size}\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_kv),
            Err(StorageNeedsError::InvalidValue {
                field: "max_bytes",
                ..
            })
        ));

        let mut scratch_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n"
        );
        if let Some(sr) = survives_restart {
            let _ = writeln!(scratch_doc, "survives_restart = {sr}");
        }
        let scratch_res = storage_needs_from_app_toml(&scratch_doc);
        if survives_restart == Some(true) {
            prop_assert_eq!(
                scratch_res,
                Err(StorageNeedsError::ScratchSurvivesRestart { need: need_name })
            );
        } else {
            let parsed = scratch_res
                .map_err(|e| TestCaseError::fail(format!("scratch failed: {e}")))?;
            prop_assert!(parsed.is_ephemeral_only());
            let need = parsed
                .needs
                .get(&need_name)
                .ok_or_else(|| TestCaseError::fail("missing scratch need"))?;
            prop_assert_eq!(
                &need.spec,
                &NeedSpec::EphemeralSessionScratch { max_bytes }
            );
        }
    }

    #[test]
    fn cross_kind_fields_are_rejected_and_aggregates_are_exact(
        entries in prop::collection::btree_map(
            arb_valid_need_name(),
            (any::<bool>(), any::<bool>(), 1u64..1_000_000u64),
            0..=6
        ),
        foreign_field in prop_oneof![
            Just("ordering"),
            Just("retention"),
            Just("range_read"),
            Just("survives_restart"),
            Just("mystery_option"),
        ],
    ) {
        // Cross-kind / unknown field on kv_scoped is always rejected with UnknownField.
        let bad_field_doc = format!(
            "[storage.needs.state]\nkind = \"kv_scoped\"\nscope = \"user\"\nmax_bytes = 1024\n{foreign_field} = true\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_field_doc),
            Err(StorageNeedsError::UnknownField {
                need: String::from("state"),
                field: String::from(foreign_field),
            })
        );

        // Multi-need document with unrelated [app] section.
        let mut doc = String::from("[app]\nname = \"demo\"\n\n");
        let mut expected_required = BTreeSet::new();
        let mut any_durable = false;
        for (name, (is_scratch, req, size)) in &entries {
            if *req {
                expected_required.insert(name.as_str());
            }
            if *is_scratch {
                let _ = write!(
                    doc,
                    "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {size}\nrequired = {req}\n\n"
                );
            } else {
                any_durable = true;
                let _ = write!(
                    doc,
                    "[storage.needs.{name}]\nkind = \"kv_scoped\"\nscope = \"world\"\nmax_bytes = {size}\nrequired = {req}\n\n"
                );
            }
        }
        let parsed = storage_needs_from_app_toml(&doc)
            .map_err(|e| TestCaseError::fail(format!("multi-need doc failed: {e}")))?;
        prop_assert_eq!(parsed.is_empty(), entries.is_empty());
        prop_assert_eq!(parsed.is_ephemeral_only(), !any_durable);
        let actual_required: BTreeSet<&str> = parsed.required().collect();
        prop_assert_eq!(actual_required, expected_required);
    }
}
