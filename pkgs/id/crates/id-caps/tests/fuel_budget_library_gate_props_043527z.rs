//! Property-based tests for `id_caps::fuel_budget` and `id_caps::library_gate`.
//!
//! Run `043527z` (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::library_gate::{
    GateInputs, GateOutcome, GateSubreason, IMPORT_REQUIREMENT_UNMET, check_import,
};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord, ResolutionRefusal,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn arb_outcome() -> impl Strategy<Value = ExecutionOutcome> {
    prop_oneof![
        Just(ExecutionOutcome::Succeeded),
        Just(ExecutionOutcome::Trapped),
        Just(ExecutionOutcome::NotStarted),
    ]
}

fn effect_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn root_grant(id: &str, payer: &str, expires_at_ms: u64) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: None,
        payer: payer.to_owned(),
        executor: None,
        effect_classes: effect_set(&["net", "store"]),
        expires_at_ms,
        revoked: false,
    }
}

fn make_record(reqs: Vec<PlatformRequirement>, outcome: ResolutionOutcome) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "chess-room".to_owned(),
        library_name: "greeter".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:9f2".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/platform-no-caps".to_owned(),
            catalog_version: "2026-11".to_owned(),
        }),
        outcome,
    }
}

proptest! {
    #[test]
    fn fuel_ledger_split_conserves_units_and_rejects_widening(
        initial in 10u64..=1_000_000,
        split_amt in 0u64..=1_000_000,
        now_ms in 100u64..=10_000,
    ) {
        let expires = now_ms + 5_000;
        let mut ledger = FuelLedger::new();
        let root = root_grant("root-1", "payer-a", expires);
        prop_assert_eq!(ledger.issue(root.clone(), initial), Ok(()));
        prop_assert_eq!(
            ledger.issue(root, initial),
            Err(BudgetRefusal::DuplicateGrant("root-1".to_owned()))
        );

        let child = BudgetGrant {
            grant_id: "child-1".to_owned(),
            parent: Some("root-1".to_owned()),
            payer: "payer-a".to_owned(),
            executor: Some("exec-1".to_owned()),
            effect_classes: effect_set(&["net"]),
            expires_at_ms: expires - 1,
            revoked: false,
        };
        let res = ledger.split(child, split_amt, now_ms);
        if split_amt <= initial {
            prop_assert_eq!(res, Ok(()));
            let rb = ledger.balance("root-1");
            let cb = ledger.balance("child-1");
            prop_assert!(rb.is_some() && cb.is_some());
            if let (Some(rb), Some(cb)) = (rb, cb) {
                prop_assert_eq!(rb.available + cb.available, initial);
                prop_assert_eq!(rb.total() + cb.total(), u128::from(initial));
            }
        } else {
            prop_assert_eq!(
                res,
                Err(BudgetRefusal::Insufficient {
                    needed: split_amt,
                    available: initial,
                })
            );
        }

        // Later expiry than parent is widening and must be refused.
        let wider = BudgetGrant {
            grant_id: "child-wide".to_owned(),
            parent: Some("root-1".to_owned()),
            payer: "payer-a".to_owned(),
            executor: None,
            effect_classes: effect_set(&["net"]),
            expires_at_ms: expires + 1,
            revoked: false,
        };
        prop_assert_eq!(ledger.split(wider, 0, now_ms), Err(BudgetRefusal::Widening));
    }

    #[test]
    fn fuel_ledger_reserve_and_settle_conserve_balance(
        max_guest in 1u64..=50_000,
        max_host in 0u64..=50_000,
        trap_frac in 0u64..=100,
        used_guest_frac in 0u64..=100,
        used_host_frac in 0u64..=100,
        outcome in arb_outcome(),
    ) {
        let initial = max_guest + max_host + 500;
        let trap_charge = (max_guest * trap_frac) / 100;
        let used_guest = (max_guest * used_guest_frac) / 100;
        let used_host = (max_host * used_host_frac) / 100;

        let mut ledger = FuelLedger::new();
        prop_assert_eq!(ledger.issue(root_grant("g1", "payer-a", 10_000), initial), Ok(()));

        let quote = FuelQuote {
            quote_id: "q1".to_owned(),
            app_digest: "sha256:abc".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "payer-a".to_owned(),
            effect_classes: effect_set(&["net"]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: trap_charge,
            schedule_version: 1,
            expires_at_ms: 9_000,
        };

        prop_assert_eq!(ledger.reserve("inv-1", "g1", &quote, 1_000), Ok(()));
        // Idempotent reserve succeeds.
        prop_assert_eq!(ledger.reserve("inv-1", "g1", &quote, 1_000), Ok(()));
        prop_assert!(ledger.has_open_reservation("inv-1"));

        let meas = Measurement {
            outcome,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: Vec::new(),
        };
        let settled = ledger.settle("inv-1", &meas);
        let receipt = match settled {
            Ok(r) => r,
            Err(e) => {
                prop_assert!(false, "expected settle ok, got {:?}", e);
                return Ok(());
            }
        };
        prop_assert_eq!(
            receipt.debited_total() + u128::from(receipt.released),
            receipt.reserved_total()
        );
        // Idempotent settle returns identical receipt.
        prop_assert_eq!(ledger.settle("inv-1", &meas), Ok(receipt.clone()));

        if let Some(bal) = ledger.balance("g1") {
            prop_assert_eq!(bal.reserved, 0);
            prop_assert_eq!(bal.total(), u128::from(initial));
            prop_assert_eq!(u128::from(bal.consumed), receipt.debited_total());
        } else {
            prop_assert!(false, "grant balance missing");
        }

        // Revoking prevents further reservations.
        prop_assert_eq!(ledger.revoke("g1"), Ok(()));
        prop_assert_eq!(
            ledger.reserve("inv-2", "g1", &quote, 1_000),
            Err(BudgetRefusal::Revoked("g1".to_owned()))
        );
    }

    #[test]
    fn library_gate_uncertified_and_resolution_refusal_invariants(
        require_checked in any::<bool>(),
    ) {
        let rec = make_record(Vec::new(), ResolutionOutcome::Resolved);
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::new(),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: false,
            require_checked,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        let has_uncertified = match &verdict.outcome {
            GateOutcome::Refused(fs) => fs
                .iter()
                .any(|f| f.subreason == GateSubreason::UncertifiedUsedSet),
            _ => false,
        };
        prop_assert!(has_uncertified);
        if let Some(diag) = &verdict.diagnostic {
            prop_assert_eq!(diag.code, IMPORT_REQUIREMENT_UNMET);
            prop_assert!(diag.to_string().contains("uncertified_used_set"));
        } else {
            prop_assert!(false, "refused verdict must carry diagnostic");
        }

        // Resolution refusal passes through with no gate diagnostic.
        let refused_rec = make_record(
            Vec::new(),
            ResolutionOutcome::Refused(ResolutionRefusal::Cycle {
                chain: vec!["a".to_owned(), "b".to_owned(), "a".to_owned()],
            }),
        );
        let pass_through = check_import(&refused_rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert!(matches!(pass_through.outcome, GateOutcome::ResolutionRefused(_)));
        prop_assert!(pass_through.diagnostic.is_none());
    }

    #[test]
    fn library_gate_exhaustive_not_on_platform_and_not_requested(
        include_platform_a in any::<bool>(),
        include_req_b in any::<bool>(),
    ) {
        let reqs = vec![
            PlatformRequirement {
                name: "RocCap".to_owned(),
                version_pin: None,
            },
            PlatformRequirement {
                name: "records.read".to_owned(),
                version_pin: None,
            },
        ];
        let rec = make_record(reqs, ResolutionOutcome::Resolved);

        let mut platform_surface = BTreeSet::new();
        if include_platform_a {
            platform_surface.insert("RocCap".to_owned());
        }
        let mut world_requested = BTreeSet::new();
        world_requested.insert("RocCap".to_owned());
        if include_req_b {
            world_requested.insert("records.read".to_owned());
        }

        let inputs = GateInputs {
            platform_surface,
            world_requested,
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);

        // records.read is never on platform_surface, so NotOnPlatform must always fire.
        match &verdict.outcome {
            GateOutcome::Refused(failures) => {
                let not_on_plat = failures
                    .iter()
                    .find(|f| f.subreason == GateSubreason::NotOnPlatform);
                prop_assert!(not_on_plat.is_some());
                if let Some(f) = not_on_plat {
                    let names: Vec<&str> = f.excess.iter().map(|e| e.name.as_str()).collect();
                    if include_platform_a {
                        prop_assert_eq!(names, vec!["records.read"]);
                    } else {
                        prop_assert_eq!(names, vec!["RocCap", "records.read"]);
                    }
                }
                let not_req = failures
                    .iter()
                    .find(|f| f.subreason == GateSubreason::NotRequested);
                prop_assert_eq!(not_req.is_some(), !include_req_b);
            }
            other => {
                prop_assert!(false, "expected refusal, got {:?}", other);
            }
        }
    }
}
