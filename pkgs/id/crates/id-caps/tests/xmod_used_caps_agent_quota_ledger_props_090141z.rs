//! Cross-module property-based tests for `used_caps` and `agent_quota_ledger`.
//!
//! Run telemetry:
//! - Active Model: `Gemini` (the executing runtime exposes only the generic name `Gemini`)
//! - Run Timestamp (UTC): `2026-12-29T09:01:41Z`
//! - Run Timestamp (`America/Chicago`): `2026-12-29T03:01:41-06:00`
//! - Randomization Seed: `Gemini|2026-12-29T09:01:41Z|2026-12-29T03:01:41-06:00`

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use id_caps::agent_quota_ledger::{
    AgentQuotaLedger, LedgerCheckedOut, QuotaLedgerStore, spend_by_role,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::used_caps::{UsedCaps, UsedCapsError, derive_used_caps};
use id_caps::world_caps::{PurityLevel, UNKNOWN_CAP_USAGE_KEY, WANTS_VERSION};
use proptest::prelude::*;

const CATALOG_CAPS: [&str; 5] = [
    "chat.say",
    "records.read",
    "schedule.at",
    "loc.position",
    "time.now",
];

const PLATFORM_ROC: &str = r#"platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            wants : model -> Str,
        }
    }
    exposes [Cap, Json]
    packages {}
    provides { "roc_init": init_for_host }

import Cap
import Json

init_for_host = |seed| Box.box((program.init)(seed))
"#;

const JSON_ROC: &str = r#"## JSON values.
Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
	encode : Json -> Str
	encode = |value| match value {
		String(text) => text
		_ => ""
	}
}
"#;

const CAP_ROC: &str = r#"import Json
Cap := { next : U64 }.{
	empty : Cap
	empty = { next: 0 }

	issue : Cap, Str -> { session : Cap, id : Str }
	issue = |session, cap| { session: session, id: cap }

	request = |id, cap| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String(cap) }])
}
"#;

fn build_roc_tree(caps: &[&str]) -> BTreeMap<PathBuf, String> {
    let mut body = String::from(
        "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\ninit = |_| Cap.empty\nupdate = |m, _, _| m\nwants = |m|\n    _ = m\n",
    );
    for (idx, cap) in caps.iter().enumerate() {
        let _ = writeln!(body, "    _c{idx} = Cap.request(\"r{idx}\", \"{cap}\")");
    }
    body.push_str("    \"\"\n");
    BTreeMap::from([
        (PathBuf::from("/fx/pf/platform.roc"), PLATFORM_ROC.to_owned()),
        (PathBuf::from("/fx/pf/Json.roc"), JSON_ROC.to_owned()),
        (PathBuf::from("/fx/pf/Cap.roc"), CAP_ROC.to_owned()),
        (PathBuf::from("/fx/app/main.roc"), body),
    ])
}

fn cap_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(b0, b1, b2, b3, b4)| {
            let flags = [b0, b1, b2, b3, b4];
            CATALOG_CAPS
                .iter()
                .zip(flags)
                .filter_map(|(name, keep)| keep.then(|| (*name).to_owned()))
                .collect()
        })
}

fn quota_strategy(max_val: u64) -> impl Strategy<Value = Quota> {
    (0_u64..=max_val, 0_u64..=max_val, 0_u64..=max_val).prop_map(
        |(frames, tool_calls, program_invocations)| Quota {
            frames,
            tool_calls,
            program_invocations,
        },
    )
}

fn nonzero_quota_strategy(max_val: u64) -> impl Strategy<Value = Quota> {
    (1_u64..=max_val, 0_u64..=max_val, 0_u64..=max_val).prop_map(
        |(frames, tool_calls, program_invocations)| Quota {
            frames,
            tool_calls,
            program_invocations,
        },
    )
}

fn class_with_replenishment(
    budget: Quota,
    every_secs: Option<u64>,
    amount: Quota,
) -> QuotaClass {
    QuotaClass {
        budget,
        replenishment: every_secs.map(|secs| Replenishment {
            every_secs: secs,
            amount,
        }),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn used_caps_new_seals_certified_flag_and_enforces_invariants(
        used in cap_subset_strategy(),
        unreachable in cap_subset_strategy(),
        partial in any::<bool>(),
        include_unknown in any::<bool>(),
        subject_id in 0_u16..500_u16,
    ) {
        let mut used_with_opt = used.clone();
        if include_unknown {
            used_with_opt.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let entries = BTreeSet::from(["main.init".to_owned()]);

        // Public UsedCaps::new must always refuse certified = true (#25003).
        let certified_attempt = UsedCaps::new(
            used.clone(),
            true,
            entries.clone(),
            false,
            BTreeSet::new(),
        );
        prop_assert!(matches!(certified_attempt, Err(UsedCapsError::InvalidRecord(_))));

        // Empty entry_points must always be refused.
        let empty_ep = UsedCaps::new(
            used.clone(),
            false,
            BTreeSet::new(),
            partial,
            BTreeSet::new(),
        );
        prop_assert!(matches!(empty_ep, Err(UsedCapsError::InvalidRecord(_))));

        // Unknown non-catalog capability names must be refused.
        let mut bad_used = used.clone();
        bad_used.insert("bogus.nonexistent_cap".to_owned());
        let bad_attempt = UsedCaps::new(bad_used, false, entries.clone(), partial, BTreeSet::new());
        prop_assert!(matches!(bad_attempt, Err(UsedCapsError::InvalidRecord(_))));

        // Valid uncertified record succeeds, strips overlapping unreachable_refs, and round-trips.
        let Ok(rec) = UsedCaps::new(
            used_with_opt.clone(),
            false,
            entries,
            partial,
            unreachable.clone(),
        ) else {
            return Err(TestCaseError::fail("valid uncertified UsedCaps::new failed"));
        };
        prop_assert!(!rec.certified());
        prop_assert_eq!(rec.partial(), partial);
        prop_assert_eq!(rec.used(), &used_with_opt);
        let expected_unreachable: BTreeSet<String> = unreachable
            .difference(&used_with_opt)
            .cloned()
            .collect();
        prop_assert_eq!(rec.unreachable_refs(), &expected_unreachable);

        let subject = format!("worlds/prop-{subject_id}");
        let encoded_a = rec.to_record_string(&subject);
        let encoded_b = rec.to_record_string(&subject);
        prop_assert_eq!(&encoded_a, &encoded_b);

        let Ok((parsed_subject, parsed_rec)) = UsedCaps::parse_record(&encoded_a) else {
            return Err(TestCaseError::fail("parse_record failed on to_record_string output"));
        };
        prop_assert_eq!(parsed_subject, subject);
        prop_assert_eq!(parsed_rec, rec);
    }

    #[test]
    fn used_caps_parse_record_rejects_duplicate_keys_and_broken_invariants(
        bad_version in 2_u64..100_u64,
    ) {
        // Duplicate key rejected (#6520).
        let dup_json = format!(
            r#"{{"v":{WANTS_VERSION},"v":{WANTS_VERSION},"subject":"w","used":[],"certified":false,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&dup_json),
            Err(UsedCapsError::InvalidRecord(_))
        ));

        // Unsupported version rejected.
        let bad_ver_json = format!(
            r#"{{"v":{bad_version},"subject":"w","used":[],"certified":false,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&bad_ver_json),
            Err(UsedCapsError::InvalidRecord(_))
        ));

        // Certified + partial scope rejected.
        let cert_partial = format!(
            r#"{{"v":{WANTS_VERSION},"subject":"w","used":[],"certified":true,"entry_points":["main.init"],"scope":"partial"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&cert_partial),
            Err(UsedCapsError::InvalidRecord(_))
        ));

        // Certified + <unknown> rejected.
        let cert_unknown = format!(
            r#"{{"v":{WANTS_VERSION},"subject":"w","used":["{UNKNOWN_CAP_USAGE_KEY}"],"certified":true,"entry_points":["main.init"],"scope":"whole-world"}}"#
        );
        prop_assert!(matches!(
            UsedCaps::parse_record(&cert_unknown),
            Err(UsedCapsError::InvalidRecord(_))
        ));
    }

    #[test]
    fn used_caps_pairing_and_purity_partition_satisfy_set_identities(
        used in cap_subset_strategy(),
        declared in cap_subset_strategy(),
        include_unknown in any::<bool>(),
    ) {
        let mut used_set = used.clone();
        if include_unknown {
            used_set.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let entries = BTreeSet::from(["main.init".to_owned()]);
        let Ok(uncert) = UsedCaps::new(used_set.clone(), false, entries, false, BTreeSet::new()) else {
            return Err(TestCaseError::fail("UsedCaps::new failed"));
        };

        let pairing = uncert.pair_with_declared(&declared);
        prop_assert_eq!(pairing.unknown_use, include_unknown);
        prop_assert_eq!(pairing.over_declared, None);
        let expected_under: BTreeSet<String> = used.difference(&declared).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);

        let part = uncert.partition_by_purity();
        prop_assert!(!part.certified);
        prop_assert!(!part.certified_pure);
        prop_assert_eq!(part.derived_level, PurityLevel::UnscopedImpure);
        prop_assert!(part.used_pure.is_disjoint(&part.used_impure));
        let union: BTreeSet<String> = part.used_pure.union(&part.used_impure).cloned().collect();
        prop_assert_eq!(union, used_set);
        prop_assert_eq!(part.impurities.len(), part.used_impure.len());

        // Certified analyzer scan on the same catalog subset reports exact over_declared.
        let cap_refs: Vec<&str> = used.iter().map(String::as_str).collect();
        let tree = build_roc_tree(&cap_refs);
        let Ok(cert) = derive_used_caps(&tree, Path::new("/fx/app/main.roc"), None) else {
            return Err(TestCaseError::fail("derive_used_caps failed on valid fixture"));
        };
        prop_assert!(cert.certified());
        prop_assert!(!cert.partial());
        prop_assert_eq!(cert.used(), &used);
        let cert_pair = cert.pair_with_declared(&declared);
        let expected_over: BTreeSet<String> = declared.difference(&used).cloned().collect();
        prop_assert_eq!(cert_pair.over_declared, Some(expected_over));
        prop_assert_eq!(cert_pair.under_declared, used.difference(&declared).cloned().collect());
        prop_assert!(!cert_pair.unknown_use);
    }

    #[test]
    fn agent_quota_ledger_can_admit_matches_charge_without_mutating_clock(
        budget in quota_strategy(50),
        charge_a in nonzero_quota_strategy(30),
        charge_b in nonzero_quota_strategy(30),
        replenish_amt in quota_strategy(10),
        every_secs in 1_u64..=600_u64,
        t0 in 1_000_u64..=10_000_u64,
        dt1 in 0_u64..=1_500_u64,
        dt2 in 0_u64..=1_500_u64,
    ) {
        let class = class_with_replenishment(budget, Some(every_secs), replenish_amt);
        let mut ledger = AgentQuotaLedger::open([9_u8; 32], "world-a", "scout", class, t0);

        let t1 = t0.saturating_add(dt1);
        let t2 = t1.saturating_add(dt2);

        // Asking can_admit and spend_at at a future timestamp must never mutate the ledger.
        let snapshot_before = ledger.clone();
        let future_admit = ledger.can_admit(t2, charge_a);
        let _future_spend = ledger.spend_at(t2);
        prop_assert_eq!(&ledger, &snapshot_before);

        // can_admit at t1 must agree identically with charge at t1.
        let predicted_a = ledger.can_admit(t1, charge_a);
        let spend_before_a = ledger.spend_at(t1);
        let res_a = ledger.charge(t1, charge_a);
        prop_assert_eq!(predicted_a, res_a.is_ok());
        if let Err(refusal) = res_a {
            prop_assert_eq!(ledger.spend_at(t1), spend_before_a);
            prop_assert!(refusal.replenishes_at.is_some());
        }

        // Verify can_admit at t2 agrees with charge at t2.
        let predicted_b = ledger.can_admit(t2, charge_b);
        let res_b = ledger.charge(t2, charge_b);
        prop_assert_eq!(predicted_b, res_b.is_ok());
        // If no first charge was admitted, future_admit on the unmodified ledger was consistent.
        if !predicted_a {
            prop_assert_eq!(future_admit, ledger.can_admit(t2, charge_a));
        }
    }

    #[test]
    fn agent_quota_ledger_replenishes_in_whole_periods_and_ignores_backwards_clock(
        every_secs in 10_u64..=300_u64,
        rep_calls in 1_u64..=5_u64,
        initial_calls in 1_u64..=20_u64,
        whole_ticks in 0_u64..=6_u64,
        rem_frac in 0_u64..=9_u64,
    ) {
        let budget = Quota {
            frames: 0,
            tool_calls: initial_calls,
            program_invocations: 0,
        };
        let rep = Quota {
            frames: 0,
            tool_calls: rep_calls,
            program_invocations: 0,
        };
        let class = class_with_replenishment(budget, Some(every_secs), rep);
        let t0 = 5_000_u64;
        let mut ledger = AgentQuotaLedger::open([3_u8; 32], "world-r", "worker", class, t0);

        prop_assert!(ledger.charge(t0, budget).is_ok());
        prop_assert_eq!(ledger.spend(t0).tool_calls, initial_calls);

        // Backwards clock regains nothing.
        prop_assert_eq!(ledger.spend(t0.saturating_sub(every_secs)).tool_calls, initial_calls);

        // Partial remainder strictly less than every_secs does not trigger an extra tick.
        let rem = rem_frac.min(every_secs.saturating_sub(1));
        let t_next = t0
            .saturating_add(whole_ticks.saturating_mul(every_secs))
            .saturating_add(rem);
        let expected_spend = initial_calls.saturating_sub(rep_calls.saturating_mul(whole_ticks));
        prop_assert_eq!(ledger.spend(t_next).tool_calls, expected_spend);
    }

    #[test]
    fn agent_quota_ledger_reopen_preserves_spend_across_serialization(
        initial_budget in 2_u64..=25_u64,
        used_calls in 1_u64..=25_u64,
        new_budget in 1_u64..=30_u64,
    ) {
        let spend_calls = used_calls.min(initial_budget);
        let class1 = class_with_replenishment(
            Quota {
                frames: 0,
                tool_calls: initial_budget,
                program_invocations: 0,
            },
            None,
            Quota::zero(),
        );
        let mut ledger = AgentQuotaLedger::open([5_u8; 32], "world-s", "reader", class1, 100);
        let charge = Quota {
            frames: 0,
            tool_calls: spend_calls,
            program_invocations: 0,
        };
        prop_assert!(ledger.charge(101, charge).is_ok());

        let Ok(json) = serde_json::to_string(&ledger) else {
            return Err(TestCaseError::fail("serde_json::to_string failed"));
        };
        let Ok(mut restored) = serde_json::from_str::<AgentQuotaLedger>(&json) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };

        let class2 = class_with_replenishment(
            Quota {
                frames: 0,
                tool_calls: new_budget,
                program_invocations: 0,
            },
            None,
            Quota::zero(),
        );
        restored.reopen("editor", class2, 200);
        prop_assert_eq!(restored.role(), "editor");
        prop_assert_eq!(restored.budget().tool_calls, new_budget);
        prop_assert_eq!(restored.spend(200).tool_calls, spend_calls);

        // If new_budget <= spend_calls, an additional call must be refused immediately.
        let one_call = Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        };
        if new_budget <= spend_calls {
            prop_assert!(restored.charge(201, one_call).is_err());
        } else {
            prop_assert!(restored.charge(201, one_call).is_ok());
        }
    }

    #[test]
    fn quota_ledger_store_exclusive_checkout_fencing_and_restore(
        agent_byte in 1_u8..=250_u8,
        first_spend in 1_u64..=10_u64,
        second_spend in 1_u64..=10_u64,
    ) {
        let agent = [agent_byte; 32];
        let world = "world-store";
        let budget = Quota {
            frames: 0,
            tool_calls: 30,
            program_invocations: 0,
        };
        let class = class_with_replenishment(budget, None, Quota::zero());
        let mut store = QuotaLedgerStore::new();

        let Ok(mut h1) = store.open(agent, world, "archivist", class, 10) else {
            return Err(TestCaseError::fail("initial store.open failed"));
        };
        prop_assert!(store.is_checked_out(&agent, world));

        // Second concurrent open must be refused with LedgerCheckedOut.
        prop_assert_eq!(
            store.open(agent, world, "archivist", class, 11),
            Err(LedgerCheckedOut {
                agent_key: agent,
                world: world.to_owned(),
            })
        );

        // Charge on h1, then release without closing (simulating orphan recovery).
        prop_assert!(
            h1.charge(
                12,
                Quota {
                    frames: 0,
                    tool_calls: first_spend,
                    program_invocations: 0,
                }
            )
            .is_ok()
        );
        prop_assert!(store.release(&agent, world).is_some());
        prop_assert!(!store.is_checked_out(&agent, world));
        prop_assert!(store.release(&agent, world).is_none());

        // Re-open issues a newer generation; stale handle h1's close must be ignored.
        let Ok(mut h2) = store.open(agent, world, "archivist", class, 15) else {
            return Err(TestCaseError::fail("second store.open failed"));
        };
        prop_assert!(!store.close(h1));
        prop_assert!(store.is_checked_out(&agent, world));

        prop_assert!(
            h2.charge(
                16,
                Quota {
                    frames: 0,
                    tool_calls: second_spend,
                    program_invocations: 0,
                }
            )
            .is_ok()
        );
        prop_assert!(store.close(h2));
        prop_assert!(!store.is_checked_out(&agent, world));
        prop_assert_eq!(
            store.spend_for_agent(&agent, world, 20).map(|q| q.tool_calls),
            Some(second_spend)
        );

        // Snapshot + restore preserves banked spend and spend_by_role.
        let restored = QuotaLedgerStore::restore(store.ledgers());
        prop_assert_eq!(
            restored.spend_for_agent(&agent, world, 20).map(|q| q.tool_calls),
            Some(second_spend)
        );
        let by_role = restored.spend_by_role(20);
        prop_assert_eq!(by_role.get("archivist").map(|q| q.tool_calls), Some(second_spend));
    }

    #[test]
    fn xmod_used_caps_certified_scan_drives_quota_ledger_budget_accounting(
        used in cap_subset_strategy(),
        agent_byte in 1_u8..=200_u8,
    ) {
        let cap_refs: Vec<&str> = used.iter().map(String::as_str).collect();
        let tree = build_roc_tree(&cap_refs);
        let Ok(derived) = derive_used_caps(&tree, Path::new("/fx/app/main.roc"), None) else {
            return Err(TestCaseError::fail("derive_used_caps failed"));
        };
        prop_assert!(derived.certified());
        let cap_count = u64::try_from(derived.used().len()).unwrap_or(0);

        let agent = [agent_byte; 32];
        let world = "worlds/xmod-seam";
        let class = class_with_replenishment(
            Quota {
                frames: 0,
                tool_calls: cap_count,
                program_invocations: 0,
            },
            None,
            Quota::zero(),
        );
        let mut store = QuotaLedgerStore::new();
        let Ok(mut ledger) = store.open(agent, world, "executor", class, 1_000) else {
            return Err(TestCaseError::fail("store.open failed"));
        };

        let one_call = Quota {
            frames: 0,
            tool_calls: 1,
            program_invocations: 0,
        };
        for _ in derived.used() {
            prop_assert!(ledger.charge(1_001, one_call).is_ok());
        }
        // Exactly exhausted after charging once per discovered capability.
        let overflow = ledger.charge(1_002, one_call);
        prop_assert!(overflow.is_err());
        if let Err(ex) = overflow {
            prop_assert_eq!(ex.axis.as_str(), "tool_calls");
            prop_assert_eq!(ex.replenishes_at, None);
        }

        let mut slice = [ledger.clone()];
        let role_slice = spend_by_role(&mut slice, 1_005);
        prop_assert_eq!(role_slice.get("executor").map(|q| q.tool_calls), Some(cap_count));

        prop_assert!(store.close(ledger));
        let restored = QuotaLedgerStore::restore(store.ledgers());
        prop_assert_eq!(
            restored.spend_for_agent(&agent, world, 1_010).map(|q| q.tool_calls),
            Some(cap_count)
        );
    }
}
