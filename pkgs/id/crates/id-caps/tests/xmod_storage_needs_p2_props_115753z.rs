//! Property-based tests for `id_caps::storage_needs`.
//!
//! Covers `NeedKind`/`JournalOrdering` parse round-trips, need-name syntax and
//! length enforcement, location-field precedence over missing/unknown kind,
//! `DurableJournal` retention and size boundaries, `BlobQuota` object-vs-total
//! invariant, `KvScoped` and `EphemeralSessionScratch` rules, and `StorageNeeds`
//! summary queries (`is_empty`, `required`, `is_ephemeral_only`).

use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, MAX_NEED_NAME_BYTES,
    NeedKind, NeedSpec, Retention, SharedScope, StorageNeedsError, storage_needs_from_app_toml,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn need_kind_and_journal_ordering_parse_roundtrip(
        kind_idx in 0_usize..NeedKind::ALL.len(),
        ord_idx in 0_usize..JournalOrdering::ALL.len(),
        bad in "[A-Z][A-Z0-9_-]{0,16}",
    ) {
        let kind = NeedKind::ALL[kind_idx];
        prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        prop_assert_eq!(format!("{kind}"), kind.as_str());
        prop_assert_eq!(kind.is_durable(), kind != NeedKind::EphemeralSessionScratch);
        prop_assert_eq!(NeedKind::parse(&bad), None);

        let ordering = JournalOrdering::ALL[ord_idx];
        prop_assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
        prop_assert_eq!(JournalOrdering::parse(&bad), None);
    }

    #[test]
    fn need_name_validation_enforces_lowercase_snake_case_and_max_len(
        name in "[a-z0-9_A-Z-]{0,80}",
    ) {
        let mut bytes = name.bytes();
        let starts_lower = bytes.next().is_some_and(|b| b.is_ascii_lowercase());
        let rest_valid = bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        let valid_name = starts_lower && rest_valid && name.len() <= MAX_NEED_NAME_BYTES;

        let toml_doc = format!(
            "[storage.needs.\"{name}\"]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1\n"
        );
        let parsed = storage_needs_from_app_toml(&toml_doc);
        if valid_name {
            let needs = match parsed {
                Ok(n) => n,
                Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err}"))),
            };
            prop_assert!(needs.needs.contains_key(&name));
            prop_assert!(!needs.is_empty());
            prop_assert!(needs.is_ephemeral_only());
        } else {
            prop_assert_eq!(parsed, Err(StorageNeedsError::InvalidName(name)));
        }
    }

    #[test]
    fn location_fields_refused_before_missing_or_unknown_kind(
        loc_idx in 0_usize..LOCATION_FIELDS.len(),
        include_bad_kind in any::<bool>(),
        val in "[a-z0-9_/-]{1,24}",
    ) {
        let field = LOCATION_FIELDS[loc_idx];
        let kind_line = if include_bad_kind {
            "kind = \"no_such_kind\"\n"
        } else {
            ""
        };
        let doc = format!("[storage.needs.app_data]\n{kind_line}{field} = \"{val}\"\n");
        let parsed = storage_needs_from_app_toml(&doc);
        prop_assert_eq!(
            parsed,
            Err(StorageNeedsError::LocationField {
                need: "app_data".to_owned(),
                field: field.to_owned(),
            })
        );
    }

    #[test]
    fn durable_journal_retention_and_size_boundaries(
        entry_bytes in 0_i64..=65_536,
        retention_mode in 0_u8..4,
        retention_n in 0_u64..=10_000,
        ord_idx in 0_usize..2,
        dur_opt in prop::option::of(0_u8..2),
    ) {
        let ordering = JournalOrdering::ALL[ord_idx];
        let (retention_str, expected_retention) = match retention_mode {
            0 => ("forever".to_owned(), Some(Retention::Forever)),
            1 => (
                format!("days({retention_n})"),
                (retention_n >= 1).then_some(Retention::Days(retention_n)),
            ),
            2 => (
                format!("compact_after({retention_n})"),
                (retention_n >= 1).then_some(Retention::CompactAfter(retention_n)),
            ),
            _ => ("days(-1)".to_owned(), None),
        };
        let durability_line = match dur_opt {
            None => String::new(),
            Some(0) => "durability = \"sync_local\"\n".to_owned(),
            Some(_) => "durability = \"replicated_quorum\"\n".to_owned(),
        };
        let expected_durability = match dur_opt {
            None => None,
            Some(0) => Some(Durability::SyncLocal),
            Some(_) => Some(Durability::ReplicatedQuorum),
        };
        let doc = format!(
            "[storage.needs.log]\nkind = \"durable_journal\"\nscope = \"world_run\"\nordering = \"{}\"\nmax_entry_bytes = {entry_bytes}\nretention = \"{retention_str}\"\n{durability_line}",
            ordering.as_str()
        );
        let parsed = storage_needs_from_app_toml(&doc);
        if entry_bytes <= 0 {
            prop_assert_eq!(
                parsed,
                Err(StorageNeedsError::InvalidValue {
                    need: "log".to_owned(),
                    field: "max_entry_bytes",
                    expected: "a positive integer",
                })
            );
        } else if let Some(ret) = expected_retention {
            let needs = match parsed {
                Ok(n) => n,
                Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err}"))),
            };
            let need = match needs.needs.get("log") {
                Some(n) => n,
                None => return Err(TestCaseError::fail("missing parsed need 'log'")),
            };
            prop_assert!(need.required);
            prop_assert!(!needs.is_ephemeral_only());
            prop_assert_eq!(
                &need.spec,
                &NeedSpec::DurableJournal {
                    scope: JournalScope::WorldRun,
                    ordering,
                    max_entry_bytes: entry_bytes as u64,
                    retention: ret,
                    durability: expected_durability,
                }
            );
        } else {
            prop_assert!(matches!(
                parsed,
                Err(StorageNeedsError::InvalidValue {
                    field: "retention",
                    ..
                })
            ));
        }
    }

    #[test]
    fn blob_quota_enforces_object_le_total_and_defaults(
        total in 1_u64..=100_000,
        object in 1_u64..=120_000,
        range_read in prop::option::of(any::<bool>()),
        required in prop::option::of(any::<bool>()),
    ) {
        let range_line = range_read
            .map(|b| format!("range_read = {b}\n"))
            .unwrap_or_default();
        let req_line = required
            .map(|b| format!("required = {b}\n"))
            .unwrap_or_default();
        let doc = format!(
            "[storage.needs.blobs]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {object}\naccess = \"private_world\"\n{range_line}{req_line}"
        );
        let parsed = storage_needs_from_app_toml(&doc);
        if object > total {
            prop_assert_eq!(
                parsed,
                Err(StorageNeedsError::ObjectExceedsTotal {
                    need: "blobs".to_owned(),
                })
            );
        } else {
            let needs = match parsed {
                Ok(n) => n,
                Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err}"))),
            };
            let need = match needs.needs.get("blobs") {
                Some(n) => n,
                None => return Err(TestCaseError::fail("missing parsed need 'blobs'")),
            };
            prop_assert_eq!(need.required, required.unwrap_or(true));
            prop_assert_eq!(
                &need.spec,
                &NeedSpec::BlobQuota {
                    scope: SharedScope::World,
                    max_total_bytes: total,
                    max_object_bytes: object,
                    access: BlobAccess::PrivateWorld,
                    range_read: range_read.unwrap_or(false),
                }
            );
        }
    }

    #[test]
    fn kv_scoped_and_scratch_invariants_and_queries(
        kv_bytes in 1_u64..=1_000_000,
        scratch_bytes in 1_u64..=1_000_000,
        atomic_batch in any::<bool>(),
        kv_required in any::<bool>(),
        survives_restart in prop::option::of(any::<bool>()),
    ) {
        let survive_line = survives_restart
            .map(|b| format!("survives_restart = {b}\n"))
            .unwrap_or_default();
        let doc = format!(
            "[storage.needs.kv]\nkind = \"kv_scoped\"\nscope = \"world_user\"\nmax_bytes = {kv_bytes}\natomic_batch = {atomic_batch}\nrequired = {kv_required}\n\n[storage.needs.tmp]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {scratch_bytes}\n{survive_line}"
        );
        let parsed = storage_needs_from_app_toml(&doc);
        if survives_restart == Some(true) {
            prop_assert_eq!(
                parsed,
                Err(StorageNeedsError::ScratchSurvivesRestart {
                    need: "tmp".to_owned(),
                })
            );
        } else {
            let needs = match parsed {
                Ok(n) => n,
                Err(err) => return Err(TestCaseError::fail(format!("expected Ok, got {err}"))),
            };
            prop_assert!(!needs.is_ephemeral_only());
            let req_names: Vec<&str> = needs.required().collect();
            let expected_req = if kv_required {
                vec!["kv", "tmp"]
            } else {
                vec!["tmp"]
            };
            prop_assert_eq!(req_names, expected_req);
            let kv = match needs.needs.get("kv") {
                Some(n) => n,
                None => return Err(TestCaseError::fail("missing 'kv'")),
            };
            prop_assert_eq!(
                &kv.spec,
                &NeedSpec::KvScoped {
                    scope: SharedScope::WorldUser,
                    max_bytes: kv_bytes,
                    atomic_batch,
                }
            );
            let tmp = match needs.needs.get("tmp") {
                Some(n) => n,
                None => return Err(TestCaseError::fail("missing 'tmp'")),
            };
            prop_assert_eq!(
                &tmp.spec,
                &NeedSpec::EphemeralSessionScratch {
                    max_bytes: scratch_bytes,
                }
            );
        }
    }
}
