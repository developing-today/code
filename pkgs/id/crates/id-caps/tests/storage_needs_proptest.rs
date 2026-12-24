#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, MAX_NEED_NAME_BYTES,
    NeedKind, NeedSpec, Retention, SharedScope, StorageNeedsError, storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn arb_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,20}"
}

fn arb_journal_scope() -> impl Strategy<Value = (&'static str, JournalScope)> {
    prop_oneof![
        Just(("world_run", JournalScope::WorldRun)),
        Just(("user", JournalScope::User)),
        Just(("session", JournalScope::Session)),
        Just(("composite", JournalScope::Composite)),
    ]
}

fn arb_ordering() -> impl Strategy<Value = (&'static str, JournalOrdering)> {
    prop_oneof![
        Just(("strict_chain", JournalOrdering::StrictChain)),
        Just(("causal_dag", JournalOrdering::CausalDag)),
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

fn arb_durability() -> impl Strategy<Value = Option<(&'static str, Durability)>> {
    prop_oneof![
        Just(None),
        Just(Some(("sync_local", Durability::SyncLocal))),
        Just(Some(("replicated_quorum", Durability::ReplicatedQuorum))),
    ]
}

fn arb_retention() -> impl Strategy<Value = (String, Retention)> {
    prop_oneof![
        Just(("forever".to_owned(), Retention::Forever)),
        (1u64..=36_500).prop_map(|n| (format!("days({n})"), Retention::Days(n))),
        (1u64..=1_000_000)
            .prop_map(|n| (format!("compact_after({n})"), Retention::CompactAfter(n))),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn storage_needs_valid_specs_parse_with_exact_fields_and_invariants(
        j_name in arb_need_name(),
        (j_scope_str, j_scope) in arb_journal_scope(),
        (j_ord_str, j_ord) in arb_ordering(),
        j_max_entry in 1u64..=10_000_000,
        (j_ret_str, j_ret) in arb_retention(),
        j_dur in arb_durability(),
        j_req in any::<bool>(),
        (b_scope_str, b_scope) in arb_shared_scope(),
        b_obj in 1u64..=10_000_000,
        b_extra in 0u64..=10_000_000,
        (b_acc_str, b_acc) in arb_blob_access(),
        b_range in any::<bool>(),
        kv_max in 1u64..=10_000_000,
        kv_batch in any::<bool>(),
        scratch_max in 1u64..=10_000_000,
    ) {
        let j_key = format!("j_{j_name}");
        let b_key = format!("b_{j_name}");
        let k_key = format!("k_{j_name}");
        let s_key = format!("s_{j_name}");
        let b_total = b_obj.saturating_add(b_extra);

        let dur_line = match j_dur {
            Some((s, _)) => format!("durability = \"{s}\"\n"),
            None => String::new(),
        };
        let toml_doc = format!(
            "[storage.needs.{j_key}]\n\
             kind = \"durable_journal\"\n\
             required = {j_req}\n\
             scope = \"{j_scope_str}\"\n\
             ordering = \"{j_ord_str}\"\n\
             max_entry_bytes = {j_max_entry}\n\
             retention = \"{j_ret_str}\"\n\
             {dur_line}\n\
             [storage.needs.{b_key}]\n\
             kind = \"blob_quota\"\n\
             scope = \"{b_scope_str}\"\n\
             max_total_bytes = {b_total}\n\
             max_object_bytes = {b_obj}\n\
             access = \"{b_acc_str}\"\n\
             range_read = {b_range}\n\n\
             [storage.needs.{k_key}]\n\
             kind = \"kv_scoped\"\n\
             required = false\n\
             scope = \"world\"\n\
             max_bytes = {kv_max}\n\
             atomic_batch = {kv_batch}\n\n\
             [storage.needs.{s_key}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {scratch_max}\n"
        );

        let parsed = storage_needs_from_app_toml(&toml_doc).unwrap();
        prop_assert!(!parsed.is_empty());
        prop_assert!(!parsed.is_ephemeral_only());
        prop_assert_eq!(parsed.needs.len(), 4);

        let j_need = &parsed.needs[&j_key];
        prop_assert_eq!(j_need.required, j_req);
        prop_assert_eq!(
            j_need.spec.clone(),
            NeedSpec::DurableJournal {
                scope: j_scope,
                ordering: j_ord,
                max_entry_bytes: j_max_entry,
                retention: j_ret,
                durability: j_dur.map(|(_, d)| d),
            }
        );

        let b_need = &parsed.needs[&b_key];
        prop_assert!(b_need.required);
        prop_assert_eq!(
            b_need.spec.clone(),
            NeedSpec::BlobQuota {
                scope: b_scope,
                max_total_bytes: b_total,
                max_object_bytes: b_obj,
                access: b_acc,
                range_read: b_range,
            }
        );

        let k_need = &parsed.needs[&k_key];
        prop_assert!(!k_need.required);
        prop_assert_eq!(
            k_need.spec.clone(),
            NeedSpec::KvScoped {
                scope: SharedScope::World,
                max_bytes: kv_max,
                atomic_batch: kv_batch,
            }
        );

        let s_need = &parsed.needs[&s_key];
        prop_assert_eq!(
            s_need.spec.clone(),
            NeedSpec::EphemeralSessionScratch { max_bytes: scratch_max }
        );

        let required_names: Vec<&str> = parsed.required().collect();
        prop_assert_eq!(required_names.contains(&j_key.as_str()), j_req);
        prop_assert!(required_names.contains(&b_key.as_str()));
        prop_assert!(!required_names.contains(&k_key.as_str()));
        prop_assert!(required_names.contains(&s_key.as_str()));
    }

    #[test]
    fn location_fields_are_always_refused_before_kind_or_schema_checks(
        need_name in arb_need_name(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
        kind in "[a-z_]{1,16}",
    ) {
        let loc_field = LOCATION_FIELDS[loc_idx];
        let toml_doc = format!(
            "[storage.needs.{need_name}]\nkind = \"{kind}\"\n{loc_field} = \"/tmp/state\"\n"
        );
        let err = storage_needs_from_app_toml(&toml_doc).unwrap_err();
        prop_assert_eq!(
            err,
            StorageNeedsError::LocationField {
                need: need_name,
                field: loc_field.to_owned(),
            }
        );
    }

    #[test]
    fn blob_quota_refuses_object_exceeding_total_and_non_positive_sizes(
        need_name in arb_need_name(),
        total in 1u64..=10_000_000,
        excess in 1u64..=1_000_000,
        bad_size in -1_000i64..=0,
    ) {
        let object = total.saturating_add(excess);
        let too_big = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"blob_quota\"\n\
             scope = \"world\"\n\
             max_total_bytes = {total}\n\
             max_object_bytes = {object}\n\
             access = \"private_world\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&too_big),
            Err(StorageNeedsError::ObjectExceedsTotal {
                need: need_name.clone(),
            })
        );

        let non_pos = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {bad_size}\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&non_pos),
            Err(StorageNeedsError::InvalidValue { field: "max_bytes", .. })
        ), "expected Err");
    }

    #[test]
    fn ephemeral_only_detection_and_survives_restart_refusal(
        need_name in arb_need_name(),
        max_bytes in 1u64..=1_000_000,
        survives in any::<bool>(),
    ) {
        let toml_doc = format!(
            "[storage.needs.{need_name}]\n\
             kind = \"ephemeral_session_scratch\"\n\
             max_bytes = {max_bytes}\n\
             survives_restart = {survives}\n"
        );
        let res = storage_needs_from_app_toml(&toml_doc);
        if survives {
            prop_assert_eq!(
                res,
                Err(StorageNeedsError::ScratchSurvivesRestart { need: need_name })
            );
        } else {
            let parsed = res.unwrap();
            prop_assert!(parsed.is_ephemeral_only());
        }
    }

    #[test]
    fn need_name_length_and_retention_zero_boundaries(
        extra_len in 1usize..=32,
        bad_prefix in prop_oneof![Just("days(0)"), Just("compact_after(0)"), Just("days(-1)")],
    ) {
        let too_long = "a".repeat(MAX_NEED_NAME_BYTES.saturating_add(extra_len));
        let long_doc = format!(
            "[storage.needs.{too_long}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&long_doc),
            Err(StorageNeedsError::InvalidName(too_long))
        );

        let bad_ret_doc = format!(
            "[storage.needs.log]\n\
             kind = \"durable_journal\"\n\
             scope = \"world_run\"\n\
             ordering = \"strict_chain\"\n\
             max_entry_bytes = 64\n\
             retention = \"{bad_prefix}\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_ret_doc),
            Err(StorageNeedsError::InvalidValue { field: "retention", .. })
        ), "expected Err");
    }
}

#[test]
fn need_kind_and_journal_ordering_round_trip() {
    for kind in NeedKind::ALL {
        assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        assert_eq!(kind.to_string(), kind.as_str());
        assert_eq!(
            kind.is_durable(),
            kind != NeedKind::EphemeralSessionScratch
        );
    }
    assert_eq!(NeedKind::parse("unknown"), None);

    for ordering in JournalOrdering::ALL {
        assert_eq!(JournalOrdering::parse(ordering.as_str()), Some(ordering));
    }
    assert_eq!(JournalOrdering::parse("unknown"), None);
}
