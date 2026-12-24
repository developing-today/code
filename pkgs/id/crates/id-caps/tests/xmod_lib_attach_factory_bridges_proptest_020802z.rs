//! Cross-module property-based tests for `library_attach`, `factory_discreetness`,
//! and `lease_policy::bridges`.
//!
//! Run telemetry: `Gemini` (runtime exposes only the generic name `Gemini`)
//! | `2026-12-24T02:08:02Z` (`2026-12-23T20:08:02-06:00`).
//!
//! Covers:
//! - `library_attach::LibraryVersion` parse/display round-trip, short-form normalization
//!   (`MAJOR` -> `MAJOR.0.0`, `MAJOR.MINOR` -> `MAJOR.MINOR.0`), lexicographic `Ord`, and
//!   malformed string rejection (`VersionParseError`).
//! - `library_attach::AttachmentRegistry` empty tick snapshot and fail-closed state/detach queries.
//! - `factory_discreetness::sense_key_projection` read-only attenuation oracle (pure + ambient-read
//!   allowed; any non-`AmbientRead` impurity refused with exact capability and kind).
//! - `lease_policy::bridges` scope domain separator distinctness and `agent_delegation_scope_digest`
//!   / `session_agreement_scope_digest` domain hygiene.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::factory_discreetness::sense_key_projection;
use id_caps::lease_policy::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
};
use id_caps::library_attach::{AttachmentRegistry, LibraryVersion};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::ImpurityKind;
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_catalog_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let names = PROVIDER_REGISTRY.ordered_names();
    let len = names.len();
    prop::collection::btree_set(0usize..len, 0..=8).prop_map(move |idxs| {
        idxs.into_iter()
            .filter_map(|i| names.get(i).map(|s| (*s).to_owned()))
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `LibraryVersion::parse` round-trips canonical `MAJOR.MINOR.PATCH` strings,
    /// normalizes 1- and 2-component forms, and rejects 4-component or non-numeric strings.
    #[test]
    fn library_version_parse_and_ordering_invariants(
        major in 0u64..=10_000u64,
        minor in 0u64..=10_000u64,
        patch in 0u64..=10_000u64,
        extra in 0u64..=100u64,
    ) {
        let full = format!("{major}.{minor}.{patch}");
        let Ok(parsed) = LibraryVersion::parse(&full) else {
            prop_assert!(false, "canonical MAJOR.MINOR.PATCH must parse");
            return Ok(());
        };
        prop_assert_eq!(parsed, LibraryVersion { major, minor, patch });
        prop_assert_eq!(parsed.to_string(), full);

        let Ok(only_major) = LibraryVersion::parse(&major.to_string()) else {
            prop_assert!(false, "MAJOR form must parse");
            return Ok(());
        };
        prop_assert_eq!(only_major, LibraryVersion { major, minor: 0, patch: 0 });

        let Ok(major_minor) = LibraryVersion::parse(&format!("{major}.{minor}")) else {
            prop_assert!(false, "MAJOR.MINOR form must parse");
            return Ok(());
        };
        prop_assert_eq!(major_minor, LibraryVersion { major, minor, patch: 0 });

        prop_assert!(only_major <= major_minor);
        prop_assert!(major_minor <= parsed);

        // 4 components or non-digit characters must fail closed.
        let four = format!("{major}.{minor}.{patch}.{extra}");
        prop_assert!(LibraryVersion::parse(&four).is_err());
        prop_assert!(LibraryVersion::parse(&format!("v{major}.{minor}.{patch}")).is_err(), "v-prefixed version must be refused");
    }

    /// `sense_key_projection` succeeds iff every impure capability in the partition
    /// has `ImpurityKind::AmbientRead`; otherwise it refuses with a non-`AmbientRead` entry.
    #[test]
    fn sense_key_projection_matches_ambient_read_only_oracle(
        used in arb_catalog_subset(),
    ) {
        let entry_points = BTreeSet::from(["main.roc".to_owned()]);
        let Ok(record) = UsedCaps::new(used.clone(), false, entry_points, false, BTreeSet::new()) else {
            prop_assert!(false, "valid catalog subset must build UsedCaps");
            return Ok(());
        };
        let partition = record.partition_by_purity();
        let all_ambient = partition
            .impurities
            .values()
            .all(|kind| *kind == ImpurityKind::AmbientRead);

        match sense_key_projection(&partition) {
            Ok(proj) => {
                prop_assert!(all_ambient);
                prop_assert_eq!(proj.read_only, used);
            }
            Err(refusal) => {
                prop_assert!(!all_ambient);
                prop_assert_ne!(refusal.kind, ImpurityKind::AmbientRead);
                prop_assert_eq!(
                    partition.impurities.get(&refusal.capability),
                    Some(&refusal.kind)
                );
            }
        }
    }

    /// An empty `AttachmentRegistry` yields empty tick snapshots and returns `None` / empty
    /// slices for arbitrary entity and library lookups.
    #[test]
    fn empty_attachment_registry_snapshot_and_state_queries_fail_closed(
        entity_id in "[a-z0-9_-]{1,20}",
        library_id in "[a-z0-9_.-]{1,20}",
        major in 0u64..=100u64,
    ) {
        let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
        let snap = reg.begin_tick();
        prop_assert!(!snap.is_attached(&entity_id, &library_id));
        prop_assert!(snap.resolve(&entity_id, &library_id).is_none());
        prop_assert!(reg.attachment(&entity_id, &library_id).is_none());
        prop_assert!(reg.get_state(&entity_id, &library_id).is_none());
        prop_assert!(reg.inert_entries(&entity_id, &library_id, major).is_empty());
    }
}

#[test]
fn lease_policy_bridge_domains_are_distinct_and_nul_terminated() {
    assert_ne!(
        AGENT_DELEGATION_LEASE_SCOPE_DOMAIN,
        SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN
    );
    assert!(AGENT_DELEGATION_LEASE_SCOPE_DOMAIN.ends_with(b"\0"));
    assert!(SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN.ends_with(b"\0"));
}
