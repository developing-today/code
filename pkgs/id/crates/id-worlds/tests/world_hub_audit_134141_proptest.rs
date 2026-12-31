//! Property-based and boundary audit tests for `id_worlds::world_hub`.
//!
//! Complements `world_hub_proptest.rs` by exercising `WorldHub` stateful and
//! configuration invariants directly through a deterministic `WorldOpener`:
//! - Per-account storage quota accounting (`try_charge_storage_as`,
//!   `release_storage_as`, `storage_charged_by`, `storage_limit_per_account`),
//!   atomic refusal on cap/overflow, saturation at zero, and cross-account isolation
//! - Unbounded (`limit == 0`) storage mode and `u64::MAX` overflow refusal
//! - Pinned hub views (`pinned_to`, `pinned_world`, `default_world`, `list`)
//!   ensuring non-disclosure of other worlds and parent immutability
//! - `admin_ok` token matching, empty/absent token rejection, and shared state
//!   across pinned views
//! - Partition configuration and `admits_caller_jurisdiction` admission oracle
//! - Unopened hub `open_count`, `open_service`, and `list` ordering invariants.

use std::collections::BTreeMap;
use std::sync::Arc;

use id_worlds::world_hub::{HubLimits, OpenFuture, WorldHub, WorldOpener};
use proptest::prelude::*;

#[derive(Debug, Clone)]
struct StaticOpener {
    worlds: Vec<String>,
    partition: Option<String>,
}

impl StaticOpener {
    fn new(worlds: Vec<String>, partition: Option<String>) -> Arc<Self> {
        Arc::new(Self { worlds, partition })
    }
}

impl WorldOpener for StaticOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, name: &str) -> bool {
        self.worlds.iter().any(|w| w == name)
    }

    fn list(&self) -> Vec<String> {
        self.worlds.clone()
    }

    fn partition(&self) -> Option<&str> {
        self.partition.as_deref()
    }

    fn durable(&self) -> bool {
        true
    }
}

fn world_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{0,15}"
}

fn account_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("acct-alpha".to_owned()),
        Just("acct-beta".to_owned()),
        Just("acct-gamma".to_owned()),
        Just("acct-delta".to_owned()),
    ]
}

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,32}"
}

fn partition_strategy() -> impl Strategy<Value = String> {
    "[a-z]{2}-[a-z]{2,8}-[0-9]"
}

#[derive(Debug, Clone)]
enum StorageOp {
    Charge { account: String, bytes: u64 },
    Release { account: String, bytes: u64 },
}

fn storage_op_strategy() -> impl Strategy<Value = StorageOp> {
    prop_oneof![
        (account_strategy(), 0_u64..=4_096)
            .prop_map(|(account, bytes)| StorageOp::Charge { account, bytes }),
        (account_strategy(), 0_u64..=4_096)
            .prop_map(|(account, bytes)| StorageOp::Release { account, bytes }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn storage_quota_charge_release_and_account_isolation(
        limit in 1_u64..=10_000,
        ops in prop::collection::vec(storage_op_strategy(), 1..64),
    ) {
        let limits = HubLimits {
            max_storage_bytes_per_account: limit,
            ..HubLimits::default()
        };
        let hub = WorldHub::new(StaticOpener::new(Vec::new(), None), None, "lobby", limits);
        prop_assert_eq!(hub.storage_limit_per_account(), limit);

        let mut model: BTreeMap<String, u64> = BTreeMap::new();
        for op in ops {
            match op {
                StorageOp::Charge { account, bytes } => {
                    let before = model.get(&account).copied().unwrap_or(0);
                    let res = hub.try_charge_storage_as(&account, bytes);
                    match before.checked_add(bytes) {
                        Some(next) if next <= limit => {
                            prop_assert!(res.is_ok());
                            if next == 0 {
                                model.remove(&account);
                            } else {
                                model.insert(account.clone(), next);
                            }
                        }
                        _ => {
                            prop_assert!(res.is_err());
                            if let Err(refusal) = res {
                                prop_assert_eq!(refusal.account.as_str(), account.as_str());
                                prop_assert_eq!(refusal.limit_bytes, limit);
                                prop_assert_eq!(refusal.charged_bytes, before);
                                prop_assert_eq!(refusal.requested_bytes, bytes);
                            }
                        }
                    }
                }
                StorageOp::Release { account, bytes } => {
                    let before = model.get(&account).copied().unwrap_or(0);
                    hub.release_storage_as(&account, bytes);
                    let after = before.saturating_sub(bytes);
                    if after == 0 {
                        model.remove(&account);
                    } else {
                        model.insert(account.clone(), after);
                    }
                }
            }

            // Every tracked and untracked account matches the oracle.
            for acct in ["acct-alpha", "acct-beta", "acct-gamma", "acct-delta", "acct-untouched"] {
                let expected = model.get(acct).copied().unwrap_or(0);
                prop_assert_eq!(hub.storage_charged_by(acct), expected);
            }
        }
    }

    #[test]
    fn storage_quota_unbounded_mode_and_u64_overflow_refusal(
        account in account_strategy(),
        first_charge in 1_u64..=(u64::MAX / 4),
        second_charge in 1_u64..=(u64::MAX / 4),
    ) {
        let limits = HubLimits {
            max_storage_bytes_per_account: 0,
            ..HubLimits::default()
        };
        let hub = WorldHub::new(StaticOpener::new(Vec::new(), None), None, "lobby", limits);
        prop_assert_eq!(hub.storage_limit_per_account(), 0);

        prop_assert!(hub.try_charge_storage_as(&account, first_charge).is_ok());
        prop_assert!(hub.try_charge_storage_as(&account, second_charge).is_ok());
        let expected = first_charge + second_charge;
        prop_assert_eq!(hub.storage_charged_by(&account), expected);

        // Overflow beyond u64::MAX is refused even when max_storage_bytes_per_account == 0.
        let overflow_err = hub.try_charge_storage_as(&account, u64::MAX);
        prop_assert!(overflow_err.is_err());
        prop_assert_eq!(hub.storage_charged_by(&account), expected);
    }

    #[test]
    fn pinned_hub_view_isolation_default_and_list_non_disclosure(
        world_set in prop::collection::btree_set(world_name_strategy(), 1..=8),
        default_world in world_name_strategy(),
        pin_target in world_name_strategy(),
        repin_target in world_name_strategy(),
        reverse_opener_order in any::<bool>(),
    ) {
        let mut opener_worlds: Vec<String> = world_set.iter().cloned().collect();
        let expected_sorted = opener_worlds.clone();
        if reverse_opener_order {
            opener_worlds.reverse();
        }
        let hub = WorldHub::new(
            StaticOpener::new(opener_worlds, None),
            None,
            default_world.clone(),
            HubLimits::default(),
        );

        prop_assert_eq!(hub.pinned_world(), None);
        prop_assert_eq!(hub.default_world(), default_world.as_str());
        let full_list = hub.list();
        let full_names: Vec<String> = full_list.iter().map(|w| w.name.clone()).collect();
        prop_assert_eq!(full_names, expected_sorted);
        for info in &full_list {
            prop_assert!(!info.open);
            prop_assert_eq!(info.presence, 0);
        }

        let pinned = hub.pinned_to(&pin_target);
        prop_assert_eq!(pinned.pinned_world(), Some(pin_target.as_str()));
        prop_assert_eq!(pinned.default_world(), pin_target.as_str());
        // Parent hub remains unpinned.
        prop_assert_eq!(hub.pinned_world(), None);
        prop_assert_eq!(hub.default_world(), default_world.as_str());

        let pinned_list = pinned.list();
        if world_set.contains(&pin_target) {
            prop_assert_eq!(pinned_list.len(), 1);
            prop_assert_eq!(pinned_list[0].name.as_str(), pin_target.as_str());
        } else {
            prop_assert!(pinned_list.is_empty());
        }
        for info in &pinned_list {
            prop_assert_eq!(info.name.as_str(), pin_target.as_str());
        }

        // Re-pinning updates only the new view.
        let repinned = pinned.pinned_to(&repin_target);
        prop_assert_eq!(repinned.pinned_world(), Some(repin_target.as_str()));
        prop_assert_eq!(repinned.default_world(), repin_target.as_str());
        prop_assert_eq!(pinned.pinned_world(), Some(pin_target.as_str()));
    }

    #[test]
    fn admin_ok_constant_time_match_and_empty_or_none_rejection(
        secret in token_strategy(),
        candidate in token_strategy(),
    ) {
        let hub_with_secret = WorldHub::new(
            StaticOpener::new(Vec::new(), None),
            Some(secret.clone()),
            "lobby",
            HubLimits::default(),
        );
        prop_assert!(hub_with_secret.admin_ok(&secret));
        prop_assert_eq!(hub_with_secret.admin_ok(&candidate), candidate == secret);
        prop_assert!(!hub_with_secret.admin_ok(""));

        let pinned = hub_with_secret.pinned_to("other");
        prop_assert!(pinned.admin_ok(&secret));
        prop_assert_eq!(pinned.admin_ok(&candidate), candidate == secret);

        // Absent or empty configured token rejects everything, including "".
        let hub_none = WorldHub::new(
            StaticOpener::new(Vec::new(), None),
            None,
            "lobby",
            HubLimits::default(),
        );
        prop_assert!(!hub_none.admin_ok(""));
        prop_assert!(!hub_none.admin_ok(&secret));

        let hub_empty = WorldHub::new(
            StaticOpener::new(Vec::new(), None),
            Some(String::new()),
            "lobby",
            HubLimits::default(),
        );
        prop_assert!(!hub_empty.admin_ok(""));
        prop_assert!(!hub_empty.admin_ok(&secret));
    }

    #[test]
    fn partition_and_caller_jurisdiction_admission_oracle(
        hub_partition in prop::option::of(partition_strategy()),
        caller_jurisdiction in prop::option::of(partition_strategy()),
    ) {
        let hub = WorldHub::new(
            StaticOpener::new(Vec::new(), hub_partition.clone()),
            None,
            "lobby",
            HubLimits::default(),
        );
        prop_assert_eq!(hub.partition(), hub_partition.as_deref());

        let expected_admitted = hub_partition
            .as_deref()
            .is_none_or(|p| caller_jurisdiction.as_deref() == Some(p));
        prop_assert_eq!(
            hub.admits_caller_jurisdiction(caller_jurisdiction.as_deref()),
            expected_admitted
        );

        // Exact match on configured partition is always admitted; uppercase mismatch is rejected.
        if let Some(ref p) = hub_partition {
            prop_assert!(hub.admits_caller_jurisdiction(Some(p.as_str())));
            prop_assert!(!hub.admits_caller_jurisdiction(None));
            let upper = p.to_ascii_uppercase();
            if upper != *p {
                prop_assert!(!hub.admits_caller_jurisdiction(Some(upper.as_str())));
            }
        }
    }

    #[test]
    fn unopened_hub_open_count_and_open_service_invariants(
        worlds in prop::collection::vec(world_name_strategy(), 0..=8),
        probe in world_name_strategy(),
        max_open_worlds in 0_usize..=64,
        max_sessions in 0_usize..=64,
    ) {
        let limits = HubLimits {
            max_open_worlds,
            max_sessions,
            ..HubLimits::default()
        };
        let hub = WorldHub::new(
            StaticOpener::new(worlds, None),
            None,
            "lobby",
            limits,
        );
        prop_assert_eq!(hub.open_count(), 0);
        prop_assert!(hub.open_service(&probe).is_none());
    }
}

#[test]
fn storage_quota_exact_boundary_and_refusal_fields() {
    let limits = HubLimits {
        max_storage_bytes_per_account: 100,
        ..HubLimits::default()
    };
    let hub = WorldHub::new(StaticOpener::new(Vec::new(), None), None, "lobby", limits);

    assert!(hub.try_charge_storage_as("alice", 100).is_ok());
    assert_eq!(hub.storage_charged_by("alice"), 100);

    // Zero-byte charge at exact limit succeeds.
    assert!(hub.try_charge_storage_as("alice", 0).is_ok());
    assert_eq!(hub.storage_charged_by("alice"), 100);

    // One byte over limit fails with exact refusal fields and leaves balance unchanged.
    let err = hub.try_charge_storage_as("alice", 1);
    assert!(err.is_err());
    if let Err(refusal) = err {
        assert_eq!(refusal.account, "alice");
        assert_eq!(refusal.limit_bytes, 100);
        assert_eq!(refusal.charged_bytes, 100);
        assert_eq!(refusal.requested_bytes, 1);
    }
    assert_eq!(hub.storage_charged_by("alice"), 100);

    // Over-releasing saturates cleanly at 0.
    hub.release_storage_as("alice", 500);
    assert_eq!(hub.storage_charged_by("alice"), 0);
}

#[test]
fn pinned_view_shares_storage_quota_and_admin_token_with_parent() {
    let limits = HubLimits {
        max_storage_bytes_per_account: 256,
        ..HubLimits::default()
    };
    let hub = WorldHub::new(
        StaticOpener::new(
            vec!["alpha".to_owned(), "beta".to_owned()],
            Some("eu-west-1".to_owned()),
        ),
        Some("s3cr3t".to_owned()),
        "alpha",
        limits,
    );
    let pinned = hub.pinned_to("beta");

    assert!(pinned.try_charge_storage_as("acct-1", 200).is_ok());
    assert_eq!(hub.storage_charged_by("acct-1"), 200);
    assert!(hub.try_charge_storage_as("acct-1", 57).is_err());

    hub.release_storage_as("acct-1", 100);
    assert_eq!(pinned.storage_charged_by("acct-1"), 100);
    assert_eq!(pinned.partition(), Some("eu-west-1"));
    assert!(pinned.admin_ok("s3cr3t"));
}
