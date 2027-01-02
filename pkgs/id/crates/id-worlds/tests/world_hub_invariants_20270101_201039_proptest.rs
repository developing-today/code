//! Property-based invariants for [`id_worlds::world_hub`].
//!
//! Covers world name validation, cross-world access truth tables,
//! `ResolveError::message` distinctness, `directory_json` serialization
//! invariants, admin token constant-time matching, partition/jurisdiction
//! gating, per-account storage quota charge/release semantics, and pinned
//! hub confinement.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use id_worlds::world::Isolation;
use id_worlds::world_hub::{
    CrossAccess, DEFAULT_WORLD_NAME, HubLimits, MAX_WORLD_NAME_BYTES, OpenFuture, ResolveError,
    WorldHub, WorldInfo, WorldOpener, cross_world_allowed, directory_json, validate_world_name,
};
use proptest::prelude::*;

#[derive(Debug)]
struct StubOpener {
    known: Vec<String>,
    partition: Option<String>,
    opens: AtomicUsize,
}

impl StubOpener {
    fn new(known: Vec<String>, partition: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            known,
            partition,
            opens: AtomicUsize::new(0),
        })
    }

    fn open_calls(&self) -> usize {
        self.opens.load(Ordering::SeqCst)
    }
}

impl WorldOpener for StubOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, name: &str) -> bool {
        self.known.iter().any(|known| known == name)
    }

    fn list(&self) -> Vec<String> {
        self.known.clone()
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }

    fn durable(&self) -> bool {
        false
    }
}

fn valid_world_name() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,64}"
}

fn arb_isolation() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn arb_cross_access() -> impl Strategy<Value = CrossAccess> {
    prop_oneof![Just(CrossAccess::Read), Just(CrossAccess::Write)]
}

fn arb_world_info() -> impl Strategy<Value = WorldInfo> {
    (valid_world_name(), any::<bool>(), 0usize..10_000usize).prop_map(|(name, open, presence)| {
        WorldInfo {
            name,
            open,
            presence,
        }
    })
}

proptest! {
    #[test]
    fn validate_world_name_accepts_all_valid_names(name in valid_world_name()) {
        prop_assert!(validate_world_name(&name).is_ok());
        prop_assert!(validate_world_name(DEFAULT_WORLD_NAME).is_ok());
    }

    #[test]
    fn validate_world_name_rejects_oversized_names(
        extra in 1usize..64usize,
        ch in prop_oneof![Just('a'), Just('0'), Just('-'), Just('_')],
    ) {
        let oversized: String = std::iter::repeat_n(ch, MAX_WORLD_NAME_BYTES + extra).collect();
        prop_assert!(validate_world_name(&oversized).is_err());
        prop_assert!(validate_world_name("").is_err());
        prop_assert!(validate_world_name(".").is_err());
        prop_assert!(validate_world_name("..").is_err());
    }

    #[test]
    fn validate_world_name_rejects_disallowed_characters(
        prefix in "[a-z0-9_-]{0,16}",
        bad in prop_oneof![
            Just('A'),
            Just('Z'),
            Just('/'),
            Just('\\'),
            Just(' '),
            Just('.'),
            Just(':'),
            Just('\u{00e9}'),
        ],
        suffix in "[a-z0-9_-]{0,16}",
    ) {
        let mut candidate = prefix;
        candidate.push(bad);
        candidate.push_str(&suffix);
        prop_assert!(validate_world_name(&candidate).is_err());
    }

    #[test]
    fn cross_world_allowed_matches_isolation_and_write_policy(
        access in arb_cross_access(),
        reader in arb_isolation(),
        owner in arb_isolation(),
        owner_write in any::<bool>(),
    ) {
        let expected = match (access, reader, owner) {
            (CrossAccess::Read, Isolation::Unisolated, Isolation::Unisolated) => true,
            (CrossAccess::Write, Isolation::Unisolated, Isolation::Unisolated) => owner_write,
            _ => false,
        };
        prop_assert_eq!(
            cross_world_allowed(access, reader, owner, owner_write),
            expected
        );
    }

    #[test]
    fn directory_json_preserves_shape_loaded_flag_default_and_presence(
        worlds in prop::collection::vec(arb_world_info(), 0..24),
        default_name in valid_world_name(),
    ) {
        let value = directory_json(&worlds, &default_name);
        prop_assert_eq!(value["default"].as_str(), Some(default_name.as_str()));
        let entries = value["worlds"].as_array();
        prop_assert!(entries.is_some());
        if let Some(entries) = entries {
            prop_assert_eq!(entries.len(), worlds.len());
            for (entry, info) in entries.iter().zip(worlds.iter()) {
                prop_assert_eq!(entry["name"].as_str(), Some(info.name.as_str()));
                prop_assert_eq!(entry["loaded"].as_bool(), Some(info.open));
                prop_assert_eq!(
                    entry["default"].as_bool(),
                    Some(info.name == default_name)
                );
                prop_assert_eq!(
                    entry["presence"].as_u64(),
                    u64::try_from(info.presence).ok()
                );
            }
        }
    }

    #[test]
    fn hub_admin_ok_enforces_non_empty_exact_secret_match(
        secret in "[a-zA-Z0-9_-]{1,32}",
        probe in "[a-zA-Z0-9_-]{0,32}",
    ) {
        let opener = StubOpener::new(Vec::new(), None);
        let hub_with_secret = WorldHub::new(
            opener.clone(),
            Some(secret.clone()),
            DEFAULT_WORLD_NAME,
            HubLimits::default(),
        );
        prop_assert_eq!(hub_with_secret.admin_ok(&probe), probe == secret);

        let hub_empty_secret = WorldHub::new(
            opener.clone(),
            Some(String::new()),
            DEFAULT_WORLD_NAME,
            HubLimits::default(),
        );
        prop_assert!(!hub_empty_secret.admin_ok(""));
        prop_assert!(!hub_empty_secret.admin_ok(&probe));

        let hub_no_secret = WorldHub::new(
            opener,
            None,
            DEFAULT_WORLD_NAME,
            HubLimits::default(),
        );
        prop_assert!(!hub_no_secret.admin_ok(&probe));
    }

    #[test]
    fn hub_partition_and_caller_jurisdiction_invariants(
        partition in prop::option::of("[a-z]{2,8}"),
        caller in prop::option::of("[a-z]{2,8}"),
    ) {
        let opener = StubOpener::new(Vec::new(), partition.clone());
        let hub = WorldHub::new(opener, None, DEFAULT_WORLD_NAME, HubLimits::default());
        prop_assert_eq!(hub.partition(), partition.as_deref());
        let expected = match partition.as_deref() {
            None => true,
            Some(expected_part) => caller.as_deref() == Some(expected_part),
        };
        prop_assert_eq!(hub.admits_caller_jurisdiction(caller.as_deref()), expected);
    }

    #[test]
    fn hub_storage_quota_whole_charge_refusal_and_saturating_release(
        account in "[a-z]{3,12}",
        limit in 1u64..100_000u64,
        first_charge in 0u64..100_000u64,
        second_charge in 0u64..100_000u64,
        release_amount in 0u64..200_000u64,
    ) {
        let limits = HubLimits {
            max_storage_bytes_per_account: limit,
            ..HubLimits::default()
        };
        let hub = WorldHub::new(
            StubOpener::new(Vec::new(), None),
            None,
            DEFAULT_WORLD_NAME,
            limits,
        );
        prop_assert_eq!(hub.storage_limit_per_account(), limit);
        prop_assert_eq!(hub.storage_charged_by(&account), 0);

        let mut expected_charged = 0u64;
        if first_charge <= limit {
            prop_assert!(hub.try_charge_storage_as(&account, first_charge).is_ok());
            expected_charged = first_charge;
        } else {
            prop_assert!(hub.try_charge_storage_as(&account, first_charge).is_err());
        }
        prop_assert_eq!(hub.storage_charged_by(&account), expected_charged);

        let next_total = expected_charged.checked_add(second_charge);
        if let Some(total) = next_total
            && total <= limit
        {
            prop_assert!(hub.try_charge_storage_as(&account, second_charge).is_ok());
            expected_charged = total;
        } else {
            prop_assert!(hub.try_charge_storage_as(&account, second_charge).is_err());
        }
        prop_assert_eq!(hub.storage_charged_by(&account), expected_charged);

        hub.release_storage_as(&account, release_amount);
        prop_assert_eq!(
            hub.storage_charged_by(&account),
            expected_charged.saturating_sub(release_amount)
        );
    }

    #[test]
    fn hub_pinned_view_confines_listing_default_and_rejects_other_worlds_without_opening(
        known in prop::collection::btree_set(valid_world_name(), 2..8),
    ) {
        let names: Vec<String> = known.into_iter().collect();
        let pinned_name = names[0].clone();
        let other_name = names[1].clone();
        let opener = StubOpener::new(names.clone(), None);
        let hub = WorldHub::new(
            opener.clone(),
            Some("secret-admin".to_owned()),
            DEFAULT_WORLD_NAME,
            HubLimits::default(),
        );

        let unpinned_list = hub.list();
        let unpinned_names: Vec<String> = unpinned_list.iter().map(|w| w.name.clone()).collect();
        prop_assert_eq!(unpinned_names, names);
        prop_assert_eq!(hub.pinned_world(), None);
        prop_assert_eq!(hub.default_world(), DEFAULT_WORLD_NAME);

        let pinned = hub.pinned_to(&pinned_name);
        prop_assert_eq!(pinned.pinned_world(), Some(pinned_name.as_str()));
        prop_assert_eq!(pinned.default_world(), pinned_name.as_str());
        let pinned_list = pinned.list();
        prop_assert_eq!(pinned_list.len(), 1);
        prop_assert_eq!(pinned_list[0].name.as_str(), pinned_name.as_str());
        prop_assert!(pinned.open_service(&other_name).is_none());

        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|err| TestCaseError::fail(format!("tokio runtime build failed: {err}")))?;
        let lease_res = rt.block_on(pinned.lease(Some(&other_name), Some("secret-admin")));
        let create_res = rt.block_on(pinned.create(&other_name));
        prop_assert_eq!(lease_res.err(), Some(ResolveError::UnknownWorld));
        prop_assert_eq!(create_res, Err(ResolveError::UnknownWorld));
        prop_assert_eq!(opener.open_calls(), 0);
    }
}

#[test]
fn resolve_error_messages_are_non_empty_and_pairwise_distinct() {
    let variants = [
        ResolveError::UnknownWorld,
        ResolveError::InvalidName,
        ResolveError::Busy,
        ResolveError::TooManyWorlds,
        ResolveError::StorageQuota,
        ResolveError::Unavailable,
    ];
    let mut seen = BTreeSet::new();
    for variant in variants {
        let msg = variant.message();
        assert!(!msg.trim().is_empty());
        assert!(seen.insert(msg), "duplicate ResolveError message: {msg}");
    }
    assert_eq!(seen.len(), variants.len());
}

#[test]
fn hub_limits_default_has_positive_ceilings_and_unbounded_per_account_quotas() {
    let defaults = HubLimits::default();
    assert!(defaults.max_open_worlds > 0);
    assert!(defaults.max_sessions > 0);
    assert_eq!(defaults.signed_boot_window, Duration::ZERO);
    assert_eq!(defaults.max_worlds_per_account, 0);
    assert_eq!(defaults.max_storage_bytes_per_account, 0);

    let opener = StubOpener::new(Vec::new(), None);
    let hub = WorldHub::new(opener, None, DEFAULT_WORLD_NAME, defaults);
    assert_eq!(hub.storage_limit_per_account(), 0);
    assert_eq!(hub.open_count(), 0);
    assert!(hub.try_charge_storage_as("acct-unbounded", 123_456).is_ok());

    let tracker = Mutex::new(0usize);
    let guard = tracker
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(*guard, 0);
}
