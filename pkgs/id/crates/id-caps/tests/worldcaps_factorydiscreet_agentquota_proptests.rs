//! Property-based tests for `world_caps`, `factory_discreetness`, and `agent_quota_ledger`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::factory_discreetness::{
    DiscreetnessRefusal, sense_key_projection, verify_factory_discreetness,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::used_caps::{PurityPartition, UsedCaps};
use id_caps::world_caps::{
    CapLedger, Decision, ImpurityKind, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_RECURRENCES,
    MIN_LOC_WATCH_INTERVAL_MS, PurityLevel, Subscription, parse_loc_watch_interval_ms,
    validate_blob_hash, validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};
use proptest::prelude::*;

fn parsed_used_caps(used: &[&str], certified: bool, scope: &str) -> Option<UsedCaps> {
    let used_json: Vec<String> = used.iter().map(|s| format!("\"{s}\"")).collect();
    let payload = format!(
        "{{\"v\":1,\"subject\":\"prop-app\",\"used\":[{}],\"certified\":{},\"scope\":\"{}\",\"entry_points\":[\"main.init\"]}}",
        used_json.join(","),
        certified,
        scope,
    );
    UsedCaps::parse_record(&payload).ok().map(|(_, rec)| rec)
}

proptest! {
    #[test]
    fn world_caps_validators_and_subscription_round_trip(
        interval_ms in 1_u64..=MAX_SCHEDULE_HORIZON_MS,
        count in 2_u32..=MAX_SCHEDULE_RECURRENCES,
        key in "[ -~]{1,64}",
        watch_ms in MIN_LOC_WATCH_INTERVAL_MS..=600_000_u64,
    ) {
        prop_assert!(validate_schedule_recurrence(Some(interval_ms), Some(count)).is_ok());
        prop_assert!(validate_schedule_recurrence(Some(interval_ms), None).is_err());
        prop_assert!(validate_schedule_recurrence(None, Some(count)).is_err());
        prop_assert!(validate_schedule_id(&key).is_ok());
        prop_assert!(validate_kv_key(&key).is_ok());
        prop_assert!(validate_schedule_id("").is_err());
        prop_assert!(validate_kv_key("").is_err());

        let watch_spec = format!("loc.watch:{watch_ms}");
        prop_assert_eq!(parse_loc_watch_interval_ms(&watch_spec), Ok(watch_ms));
        let sub = Subscription::parse(&watch_spec);
        prop_assert_eq!(sub.spec(), watch_spec);
    }

    #[test]
    fn world_caps_blob_hash_and_ledger_ceiling(
        hex_chars in proptest::collection::vec(prop_oneof![Just('0'), Just('a'), Just('f'), Just('9')], 64),
        grant_on_use in any::<bool>(),
    ) {
        let valid_hash: String = hex_chars.into_iter().collect();
        prop_assert!(validate_blob_hash(&valid_hash).is_ok());
        prop_assert!(validate_blob_hash(&valid_hash[..63]).is_err());

        let mut ledger = CapLedger::new(BTreeSet::new(), grant_on_use);
        ledger.set_allowed(BTreeSet::from(["world.info".to_owned()]));
        prop_assert!(matches!(ledger.decide("http.fetch"), Decision::Deny(_)));
        if grant_on_use {
            prop_assert!(matches!(ledger.decide("world.info"), Decision::AllowAndGrant));
        } else {
            prop_assert!(matches!(ledger.decide("world.info"), Decision::Deny(_)));
        }
    }

    #[test]
    fn factory_discreetness_and_sense_key_projection_invariants(
        certified in any::<bool>(),
        include_exfil in any::<bool>(),
    ) {
        let maybe_used = if include_exfil {
            parsed_used_caps(&["layout.self", "exec.python"], certified, "whole-world")
        } else {
            parsed_used_caps(&["layout.self", "fs.sandbox.read"], certified, "whole-world")
        };
        prop_assert!(maybe_used.is_some());
        if let Some(used) = maybe_used {
            let declared = BTreeSet::from([
                "layout.self".to_owned(),
                "fs.sandbox.read".to_owned(),
                "exec.python".to_owned(),
            ]);
            let verdict = verify_factory_discreetness(&used, &declared);
            if !certified {
                prop_assert_eq!(verdict, Err(DiscreetnessRefusal::UncertifiedScan));
            } else if include_exfil {
                prop_assert_eq!(
                    verdict,
                    Err(DiscreetnessRefusal::ExfiltrationReachable {
                        capabilities: BTreeSet::from(["exec.python".to_owned()]),
                    })
                );
            } else {
                prop_assert!(verdict.is_ok());
            }
        }

        let clean_partition = PurityPartition {
            used_pure: BTreeSet::from(["layout.self".to_owned()]),
            used_impure: BTreeSet::from(["fs.sandbox.read".to_owned()]),
            impurities: BTreeMap::from([("fs.sandbox.read".to_owned(), ImpurityKind::AmbientRead)]),
            certified: true,
            certified_pure: false,
            derived_level: PurityLevel::L4GraphContained,
        };
        let proj = sense_key_projection(&clean_partition);
        prop_assert!(proj.is_ok());
        if let Ok(ok) = proj {
            prop_assert_eq!(
                ok.read_only,
                BTreeSet::from(["layout.self".to_owned(), "fs.sandbox.read".to_owned()])
            );
        }
    }

    #[test]
    fn agent_quota_ledger_and_store_generation_invariants(
        agent_byte in 1_u8..=250,
        budget in 2_u64..=20,
        charge_a in 1_u64..=10,
        period in 10_u64..=120,
    ) {
        let key = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 0,
                tool_calls: budget,
                program_invocations: 0,
            },
            replenishment: Some(Replenishment {
                every_secs: period,
                amount: Quota {
                    frames: 0,
                    tool_calls: budget,
                    program_invocations: 0,
                },
            }),
        };
        let mut store = QuotaLedgerStore::new();
        let opened = store.open(key, "w1", "worker", class, 100);
        prop_assert!(opened.is_ok());
        prop_assert!(store.open(key, "w1", "worker", class, 100).is_err());

        if let Ok(mut stale_handle) = opened {
            let unit = Quota {
                frames: 0,
                tool_calls: charge_a,
                program_invocations: 0,
            };
            let can = stale_handle.can_admit(100, unit);
            let res = stale_handle.charge(100, unit);
            prop_assert_eq!(can, res.is_ok());
            prop_assert_eq!(stale_handle.spend_at(100 + period).tool_calls, 0);

            prop_assert!(store.release(&key, "w1").is_some());
            let fresh = store.open(key, "w1", "worker", class, 101);
            prop_assert!(fresh.is_ok());
            prop_assert!(!store.close(stale_handle));
            if let Ok(fresh_handle) = fresh {
                prop_assert!(store.close(fresh_handle));
            }
        }
    }
}
