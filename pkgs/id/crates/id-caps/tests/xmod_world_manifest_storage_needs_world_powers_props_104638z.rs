//! Cross-module property-based tests for `world_manifest`, `storage_needs`,
//! and `world_powers` in `id-caps`.
//!
//! Run 76 (`104638z`): strictly additive `proptest` coverage for operator power
//! attenuation, legacy scope implication, storage-need declaration contracts,
//! `world.toml` round-trips, plan/apply idempotence, atomicity, schedule
//! horizon bounds, and cross-module boundary isolation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use id_caps::storage_needs::{
    BlobAccess, Durability, JournalOrdering, JournalScope, LOCATION_FIELDS, MAX_NEED_NAME_BYTES,
    NeedKind, NeedSpec, Retention, SharedScope, StorageNeedsError, storage_needs_from_app_toml,
};
use id_caps::world_caps::{
    MAX_NAME_BYTES, MAX_PENDING_SCHEDULES, MAX_SCHEDULE_HORIZON_MS, default_ceiling_names,
};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, parse, plan, round_trip,
};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn valid_power_bits() -> impl Strategy<Value = u16> {
    0u16..=WorldPowers::all_recognized().bits()
}

fn invalid_power_bits() -> impl Strategy<Value = u16> {
    (WorldPowers::all_recognized().bits() + 1)..=u16::MAX
}

fn valid_scope_bits() -> impl Strategy<Value = u8> {
    0u8..=WorldScopes::all_recognized().bits()
}

fn valid_need_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,20}"
}

fn valid_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{1,64}"
}

fn valid_schedule_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._-]{1,24}"
}

fn positive_toml_size() -> impl Strategy<Value = u64> {
    1u64..=(i64::MAX as u64)
}

fn default_ceiling_subset() -> impl Strategy<Value = Vec<String>> {
    let names: Vec<String> = default_ceiling_names().into_iter().collect();
    let len = names.len();
    proptest::collection::vec(any::<bool>(), len..=len).prop_map(move |mask| {
        names
            .iter()
            .zip(mask)
            .filter_map(|(name, keep)| keep.then(|| name.clone()))
            .collect()
    })
}

fn valid_schedules() -> impl Strategy<Value = BTreeMap<String, u64>> {
    proptest::collection::btree_map(valid_schedule_id(), 1u64..=(i64::MAX as u64), 0..=8)
}

proptest! {
    /// Property 1: `WorldPowers` attenuation (`intersect`), `union`, `difference`,
    /// wire-name serialization, `Display`, and JSON serde form a consistent
    /// finite boolean algebra over recognized bits.
    #[test]
    fn world_powers_attenuation_boolean_algebra_and_names_roundtrip(
        a_bits in valid_power_bits(),
        b_bits in valid_power_bits(),
        c_bits in valid_power_bits(),
    ) {
        let a = WorldPowers::from_bits(a_bits).unwrap();
        let b = WorldPowers::from_bits(b_bits).unwrap();
        let c = WorldPowers::from_bits(c_bits).unwrap();
        let all = WorldPowers::all_recognized();

        prop_assert_eq!(a.bits(), a_bits);
        prop_assert_eq!(a.count(), a_bits.count_ones());
        prop_assert_eq!(a.is_empty(), a_bits == 0);

        // Attenuation (intersect) is commutative, associative, idempotent, monotone.
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(b.contains(a.intersect(b)));
        prop_assert_eq!(all.intersect(a), a);
        prop_assert_eq!(WorldPowers::EMPTY.intersect(a), WorldPowers::EMPTY);

        // Difference partitions `a` relative to `b`.
        let diff_ab = a.difference(b);
        prop_assert!(diff_ab.intersect(b).is_empty());
        prop_assert_eq!(diff_ab.union(a.intersect(b)), a);

        // Wire names and Display round-trip identically.
        let names: Vec<&'static str> = a.names().collect();
        prop_assert_eq!(names.len() as u32, a.count());
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));

        let rendered = a.to_string();
        if a.is_empty() {
            prop_assert!(rendered.is_empty());
        } else {
            let parsed = WorldPowers::from_names(rendered.split(','));
            prop_assert_eq!(parsed, Some(a));
        }

        // JSON serde round-trip.
        let encoded = serde_json::to_string(&a).unwrap();
        let decoded: WorldPowers = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, a);
    }

    /// Property 2: `WorldPowers` fails closed on unrecognized raw bits and unknown
    /// wire names, and `power_to_change_tag` isolates `MUTED_TAG` strictly to `MUTE`.
    #[test]
    fn world_powers_rejects_unrecognized_bits_and_unknown_names(
        bad_bits in invalid_power_bits(),
        unknown_suffix in "[a-z0-9_]{1,16}",
        tag in "[a-zA-Z0-9 _-]{0,24}",
    ) {
        prop_assert_eq!(WorldPowers::from_bits(bad_bits), None);

        let unknown_name = format!("unknown_power_{unknown_suffix}");
        prop_assert_eq!(WorldPowers::from_name(&unknown_name), None);
        prop_assert_eq!(
            WorldPowers::from_names(["mute", unknown_name.as_str()]),
            None
        );

        let required = power_to_change_tag(&tag);
        if tag == MUTED_TAG {
            prop_assert_eq!(required, WorldPowers::MUTE);
        } else {
            prop_assert_eq!(required, WorldPowers::TAG);
        }
    }

    /// Property 3: Legacy `WorldScopes` implication maps only `BUILDER` -> `INSTALL`
    /// and `MODERATOR` -> `REVOKE | BOOT | MUTE`, and ceiling attenuation
    /// distributes over `WorldPowers::effective`.
    #[test]
    fn world_powers_legacy_scope_implication_and_effective_attenuation(
        scope_bits in valid_scope_bits(),
        granted_bits in valid_power_bits(),
        ceiling_bits in valid_power_bits(),
    ) {
        let scopes = WorldScopes::from_bits(scope_bits).unwrap();
        let granted = WorldPowers::from_bits(granted_bits).unwrap();
        let ceiling = WorldPowers::from_bits(ceiling_bits).unwrap();

        let implied = WorldPowers::implied_by(scopes);
        prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());

        let mod_bundle = WorldPowers::REVOKE
            .union(WorldPowers::BOOT)
            .union(WorldPowers::MUTE);
        prop_assert_eq!(implied.contains(mod_bundle), scopes.is_moderator());

        // Non-legacy admin powers are never implied by legacy scopes.
        let non_legacy = WorldPowers::TAG
            .union(WorldPowers::EDIT_LOCKS)
            .union(WorldPowers::SEE_LOCKS)
            .union(WorldPowers::ZONE)
            .union(WorldPowers::QUOTA);
        prop_assert!(implied.intersect(non_legacy).is_empty());

        if !scopes.is_builder() && !scopes.is_moderator() {
            prop_assert_eq!(implied, WorldPowers::EMPTY);
        }

        let effective = WorldPowers::effective(scopes, granted);
        prop_assert_eq!(effective, implied.union(granted));
        prop_assert_eq!(
            effective.intersect(ceiling),
            implied.intersect(ceiling).union(granted.intersect(ceiling))
        );
    }

    /// Property 4: All four `NeedKind` variants parse cleanly from `[storage.needs]`
    /// TOML and preserve kind, `required` default/explicit semantics, and
    /// `is_ephemeral_only` classification.
    #[test]
    fn storage_needs_all_four_kinds_parse_and_invariants(
        name in valid_need_name(),
        kind_idx in 0usize..4usize,
        size_a in positive_toml_size(),
        size_b in positive_toml_size(),
        required_opt in proptest::option::of(any::<bool>()),
        scope_idx in 0usize..4usize,
        ordering_idx in 0usize..2usize,
        retention_idx in 0usize..3usize,
        retention_n in 1u64..10_000u64,
        durability_idx in 0usize..3usize,
        access_idx in 0usize..3usize,
        flag_bool in any::<bool>(),
    ) {
        let req_line = match required_opt {
            Some(v) => format!("required = {v}\n"),
            None => String::new(),
        };
        let expected_required = required_opt.unwrap_or(true);

        let (expected_kind, body) = match kind_idx {
            0 => {
                let scope_str = ["world_run", "user", "session", "composite"][scope_idx];
                let ordering_str = ["strict_chain", "causal_dag"][ordering_idx];
                let retention_str = match retention_idx {
                    0 => "forever".to_owned(),
                    1 => format!("days({retention_n})"),
                    _ => format!("compact_after({retention_n})"),
                };
                let dur_line = match durability_idx {
                    0 => String::new(),
                    1 => "durability = \"sync_local\"\n".to_owned(),
                    _ => "durability = \"replicated_quorum\"\n".to_owned(),
                };
                (
                    NeedKind::DurableJournal,
                    format!(
                        "kind = \"durable_journal\"\nscope = \"{scope_str}\"\nordering = \"{ordering_str}\"\nmax_entry_bytes = {size_a}\nretention = \"{retention_str}\"\n{dur_line}{req_line}"
                    ),
                )
            }
            1 => {
                let scope_str = ["world", "user", "world_user"][scope_idx % 3];
                let access_str = ["private_world", "shared_authorized", "public_dedup"][access_idx];
                let total = size_a.max(size_b);
                let object = size_a.min(size_b);
                (
                    NeedKind::BlobQuota,
                    format!(
                        "kind = \"blob_quota\"\nscope = \"{scope_str}\"\nmax_total_bytes = {total}\nmax_object_bytes = {object}\naccess = \"{access_str}\"\nrange_read = {flag_bool}\n{req_line}"
                    ),
                )
            }
            2 => {
                let scope_str = ["world", "user", "world_user"][scope_idx % 3];
                (
                    NeedKind::KvScoped,
                    format!(
                        "kind = \"kv_scoped\"\nscope = \"{scope_str}\"\nmax_bytes = {size_a}\natomic_batch = {flag_bool}\n{req_line}"
                    ),
                )
            }
            _ => (
                NeedKind::EphemeralSessionScratch,
                format!(
                    "kind = \"ephemeral_session_scratch\"\nmax_bytes = {size_a}\nsurvives_restart = false\n{req_line}"
                ),
            ),
        };

        let toml_doc = format!("[storage.needs.{name}]\n{body}");
        let parsed = storage_needs_from_app_toml(&toml_doc).unwrap();
        prop_assert!(!parsed.is_empty());
        prop_assert_eq!(parsed.needs.len(), 1);

        let need = parsed.needs.get(&name).unwrap();
        prop_assert_eq!(need.spec.kind(), expected_kind);
        prop_assert_eq!(need.required, expected_required);
        prop_assert_eq!(parsed.is_ephemeral_only(), !expected_kind.is_durable());

        let req_names: Vec<&str> = parsed.required().collect();
        if expected_required {
            prop_assert_eq!(req_names, vec![name.as_str()]);
        } else {
            prop_assert!(req_names.is_empty());
        }

        // Verify parsed enum variants match exact choices for durable journal / blob / kv.
        match &need.spec {
            NeedSpec::DurableJournal {
                scope,
                ordering,
                max_entry_bytes,
                retention,
                durability,
            } => {
                let expected_scope = [
                    JournalScope::WorldRun,
                    JournalScope::User,
                    JournalScope::Session,
                    JournalScope::Composite,
                ][scope_idx];
                let expected_ordering = [JournalOrdering::StrictChain, JournalOrdering::CausalDag]
                    [ordering_idx];
                let expected_retention = match retention_idx {
                    0 => Retention::Forever,
                    1 => Retention::Days(retention_n),
                    _ => Retention::CompactAfter(retention_n),
                };
                let expected_durability = match durability_idx {
                    0 => None,
                    1 => Some(Durability::SyncLocal),
                    _ => Some(Durability::ReplicatedQuorum),
                };
                prop_assert_eq!(*scope, expected_scope);
                prop_assert_eq!(*ordering, expected_ordering);
                prop_assert_eq!(*max_entry_bytes, size_a);
                prop_assert_eq!(*retention, expected_retention);
                prop_assert_eq!(*durability, expected_durability);
            }
            NeedSpec::BlobQuota {
                scope,
                max_total_bytes,
                max_object_bytes,
                access,
                range_read,
            } => {
                let expected_scope = [SharedScope::World, SharedScope::User, SharedScope::WorldUser]
                    [scope_idx % 3];
                let expected_access = [
                    BlobAccess::PrivateWorld,
                    BlobAccess::SharedAuthorized,
                    BlobAccess::PublicDedup,
                ][access_idx];
                prop_assert_eq!(*scope, expected_scope);
                prop_assert!(*max_object_bytes <= *max_total_bytes);
                prop_assert_eq!(*access, expected_access);
                prop_assert_eq!(*range_read, flag_bool);
            }
            NeedSpec::KvScoped {
                scope,
                max_bytes,
                atomic_batch,
            } => {
                let expected_scope = [SharedScope::World, SharedScope::User, SharedScope::WorldUser]
                    [scope_idx % 3];
                prop_assert_eq!(*scope, expected_scope);
                prop_assert_eq!(*max_bytes, size_a);
                prop_assert_eq!(*atomic_batch, flag_bool);
            }
            NeedSpec::EphemeralSessionScratch { max_bytes } => {
                prop_assert_eq!(*max_bytes, size_a);
            }
        }
    }

    /// Property 5: Every field in `LOCATION_FIELDS` is rejected with
    /// `StorageNeedsError::LocationField` before missing/unknown `kind` checks.
    #[test]
    fn storage_needs_refuses_location_fields_before_kind_or_schema_errors(
        name in valid_need_name(),
        loc_idx in 0usize..LOCATION_FIELDS.len(),
        kind_mode in 0usize..3usize,
    ) {
        let field = LOCATION_FIELDS[loc_idx];
        let kind_line = match kind_mode {
            0 => String::new(),
            1 => "kind = \"bogus_kind\"\n".to_owned(),
            _ => "kind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n".to_owned(),
        };
        let toml_doc = format!("[storage.needs.{name}]\n{kind_line}{field} = \"/tmp/leak\"\n");
        let err = storage_needs_from_app_toml(&toml_doc).unwrap_err();
        prop_assert_eq!(
            err,
            StorageNeedsError::LocationField {
                need: name,
                field: field.to_owned(),
            }
        );
    }

    /// Property 6: `storage_needs` rejects over-long/non-lowercase names,
    /// `max_object_bytes > max_total_bytes`, `survives_restart = true` on scratch,
    /// zero/negative sizes, and zero retention counts.
    #[test]
    fn storage_needs_boundary_rejections_names_sizes_blobs_and_scratch(
        name in valid_need_name(),
        base_bytes in 1u64..1_000_000u64,
        excess in 1u64..1_000u64,
        extra_len in 1usize..16usize,
    ) {
        // Over-long name (> MAX_NEED_NAME_BYTES).
        let long_name = "a".repeat(MAX_NEED_NAME_BYTES + extra_len);
        let long_doc = format!(
            "[storage.needs.{long_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&long_doc),
            Err(StorageNeedsError::InvalidName(long_name))
        );

        // Blob object size exceeding total size.
        let total = base_bytes;
        let object = base_bytes.saturating_add(excess);
        let blob_doc = format!(
            "[storage.needs.{name}]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total}\nmax_object_bytes = {object}\naccess = \"private_world\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&blob_doc),
            Err(StorageNeedsError::ObjectExceedsTotal { need: name.clone() })
        );

        // Scratch claiming survives_restart = true.
        let scratch_doc = format!(
            "[storage.needs.{name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {base_bytes}\nsurvives_restart = true\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&scratch_doc),
            Err(StorageNeedsError::ScratchSurvivesRestart { need: name.clone() })
        );

        // Zero size rejected.
        let zero_doc = format!(
            "[storage.needs.{name}]\nkind = \"kv_scoped\"\nscope = \"world\"\nmax_bytes = 0\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&zero_doc),
            Err(StorageNeedsError::InvalidValue { field: "max_bytes", .. })
        ), "expected StorageNeedsError::InvalidValue");

        // Zero retention count rejected.
        let zero_ret_doc = format!(
            "[storage.needs.{name}]\nkind = \"durable_journal\"\nscope = \"world_run\"\nordering = \"strict_chain\"\nmax_entry_bytes = {base_bytes}\nretention = \"days(0)\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&zero_ret_doc),
            Err(StorageNeedsError::InvalidValue { field: "retention", .. })
        ), "expected StorageNeedsError::InvalidValue");
    }

    /// Property 7: Valid `WorldManifest` values survive TOML round-trip identically,
    /// and `apply(&plan(&m, &s), &mut s)` converges to zero drift (`plan` empty,
    /// `diff == "no drift"`).
    #[test]
    fn world_manifest_toml_roundtrip_and_plan_apply_idempotence(
        hash in valid_hex_hash(),
        seed in 0u64..=(i64::MAX as u64),
        grants in default_ceiling_subset(),
        ceiling in default_ceiling_subset(),
        schedules in valid_schedules(),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(hash),
            module_source: None,
            seed: Some(seed),
            grants: Some(grants),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        };

        prop_assert!(manifest.validate().is_ok());
        let rt = round_trip(&manifest).unwrap();
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(!steps.is_empty());
        let changed = apply(&steps, &mut state).unwrap();
        prop_assert!(changed >= 1);

        // Second plan must converge to zero drift.
        let second = plan(&manifest, &state);
        prop_assert!(second.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    /// Property 8: Grant and ceiling lists are order-insensitive in `plan`,
    /// `fold_reported_ceiling` folds any permutation of the default ceiling to
    /// `None`, and an omitted manifest ceiling (`None`) never plans `SetCeiling`.
    #[test]
    fn world_manifest_set_order_invariance_and_default_ceiling_folding(
        subset in default_ceiling_subset(),
        live_ceiling in default_ceiling_subset(),
    ) {
        // Reversing grants/ceiling after apply produces zero drift.
        let mut reversed_subset = subset.clone();
        reversed_subset.reverse();

        let m1 = WorldManifest {
            grants: Some(subset.clone()),
            ceiling: Some(subset.clone()),
            ..WorldManifest::default()
        };
        let m2 = WorldManifest {
            grants: Some(reversed_subset.clone()),
            ceiling: Some(reversed_subset),
            ..WorldManifest::default()
        };

        let mut state = WorldState::default();
        let s1 = plan(&m1, &state);
        apply(&s1, &mut state).unwrap();
        prop_assert!(plan(&m2, &state).is_empty());

        // fold_reported_ceiling folds reversed default ceiling to None.
        let mut defaults_rev: Vec<String> = default_ceiling_names().into_iter().collect();
        defaults_rev.reverse();
        prop_assert_eq!(fold_reported_ceiling(defaults_rev), None);

        // Strict subset of default ceiling does not fold to None.
        let subset_set: BTreeSet<String> = subset.iter().cloned().collect();
        if subset_set != default_ceiling_names() {
            prop_assert_eq!(fold_reported_ceiling(subset.clone()), Some(subset));
        }

        // Omitted ceiling in manifest never plans SetCeiling.
        let omitted_manifest = WorldManifest {
            ceiling: None,
            ..WorldManifest::default()
        };
        let current = WorldState {
            ceiling: Some(live_ceiling),
            ..WorldState::default()
        };
        let steps = plan(&omitted_manifest, &current);
        prop_assert!(steps.iter().all(|s| !matches!(s, ApplyStep::SetCeiling { .. })), "no plan step must be SetCeiling");
    }

    /// Property 9: `apply` is atomic on failing later steps (leaving `WorldState`
    /// untouched), and `check_schedule_horizon` enforces the exact saturating
    /// horizon boundary `now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS)`.
    #[test]
    fn world_manifest_apply_atomicity_and_schedule_horizon_bounds(
        grants in default_ceiling_subset(),
        sched_id in valid_schedule_id(),
        now_ms in 0u64..=(u64::MAX - MAX_SCHEDULE_HORIZON_MS - 1_000),
        delta_ms in 1u64..=1_000u64,
        bad_hash_len in (MAX_NAME_BYTES + 1)..=(MAX_NAME_BYTES + 16),
    ) {
        let initial = WorldState {
            grants: vec!["chat.send".to_owned()],
            ..WorldState::default()
        };
        let mut state = initial.clone();

        // Valid SetGrants followed by invalid ScheduleAt(at_ms = 0).
        let failing_steps = vec![
            ApplyStep::SetGrants { grants: grants.clone() },
            ApplyStep::ScheduleAt {
                id: sched_id.clone(),
                at_ms: 0,
            },
        ];
        prop_assert!(apply(&failing_steps, &mut state).is_err());
        prop_assert_eq!(&state, &initial);

        // Valid SetGrants followed by over-long module hash.
        let bad_hash = "a".repeat(bad_hash_len);
        let failing_hash_steps = vec![
            ApplyStep::SetGrants { grants },
            ApplyStep::InstallModule {
                hash: Some(bad_hash),
                source: None,
                seed: 7,
            },
        ];
        prop_assert!(apply(&failing_hash_steps, &mut state).is_err());
        prop_assert_eq!(&state, &initial);

        // Mutually exclusive hash + source fails atomically.
        let both_steps = vec![ApplyStep::InstallModule {
            hash: Some("deadbeef".to_owned()),
            source: Some(PathBuf::from("world.roc")),
            seed: 1,
        }];
        prop_assert!(apply(&both_steps, &mut state).is_err());
        prop_assert_eq!(&state, &initial);

        // Schedule horizon boundary: at horizon succeeds, past horizon fails.
        let horizon = now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS);
        let ok_step = vec![ApplyStep::ScheduleAt {
            id: sched_id.clone(),
            at_ms: horizon,
        }];
        prop_assert!(check_schedule_horizon(&ok_step, now_ms).is_ok());

        let past_step = vec![ApplyStep::ScheduleAt {
            id: sched_id.clone(),
            at_ms: now_ms.saturating_sub(1).max(1),
        }];
        prop_assert!(check_schedule_horizon(&past_step, now_ms).is_ok());

        let over_step = vec![ApplyStep::ScheduleAt {
            id: sched_id,
            at_ms: horizon + delta_ms,
        }];
        prop_assert!(check_schedule_horizon(&over_step, now_ms).is_err());
    }

    /// Property 10: Cross-module isolation — `world_manifest::parse` rejects
    /// `[storage.needs]` tables via `deny_unknown_fields`, `storage_needs_from_app_toml`
    /// ignores unrelated `world.toml` fields, and `WorldManifest::validate` rejects
    /// `WorldPowers` wire names when mistakenly placed in `grants` or `ceiling`.
    #[test]
    fn xmod_world_manifest_storage_needs_and_powers_isolation(
        need_name in valid_need_name(),
        power_idx in 0usize..WorldPowers::NAMED.len(),
        seed in 0u64..=(i64::MAX as u64),
        max_bytes in positive_toml_size(),
    ) {
        // 1. world.toml rejects [storage.needs] via deny_unknown_fields.
        let mixed_doc = format!(
            "seed = {seed}\n\n[storage.needs.{need_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {max_bytes}\n"
        );
        prop_assert!(parse(&mixed_doc).is_err());

        // 2. storage_needs_from_app_toml ignores pure world.toml fields when [storage] is absent.
        let world_only = format!("seed = {seed}\nmodule_hash = \"deadbeef\"\n");
        let parsed_needs = storage_needs_from_app_toml(&world_only).unwrap();
        prop_assert!(parsed_needs.is_empty());
        prop_assert!(parsed_needs.is_ephemeral_only());

        // 3. WorldPowers wire names are orthogonal to world_caps providers and
        //    are rejected in WorldManifest grants and ceilings.
        let (power_name, power_bit) = WorldPowers::NAMED[power_idx];
        prop_assert_eq!(WorldPowers::from_name(power_name), Some(power_bit));

        let bad_grant_manifest = WorldManifest {
            grants: Some(vec![power_name.to_owned()]),
            ..WorldManifest::default()
        };
        prop_assert!(bad_grant_manifest.validate().is_err());

        let bad_ceiling_manifest = WorldManifest {
            ceiling: Some(vec![power_name.to_owned()]),
            ..WorldManifest::default()
        };
        prop_assert!(bad_ceiling_manifest.validate().is_err());

        // Sanity: MAX_PENDING_SCHEDULES constant is strictly positive.
        prop_assert!(MAX_PENDING_SCHEDULES > 0);
    }
}
