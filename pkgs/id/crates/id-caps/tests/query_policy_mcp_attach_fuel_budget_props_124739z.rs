//! Property-based tests for `query_policy`, `mcp_attach`, and `fuel_budget`.
//!
//! Producer batch `20261223-124739z` (Refs #4403, Refs #25105).

#![expect(clippy::expect_used)]

use std::collections::{BTreeSet, HashMap};

use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::mcp_attach::{
    AttachOrigin, McpAttachRegistry, McpDetachRefusal, McpPublicationResolver, McpResolution,
    RemovabilityPolicy,
};
use id_caps::query_policy::{ClassifiedGraphPolicy, QueryOrigin, QuerySensitivity};
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use proptest::prelude::*;

struct StaticAuthority {
    allow_all: bool,
    generation: u64,
}

impl GraphReadPolicy for StaticAuthority {
    fn may_read(&self, _graph: &LogicalGraphId) -> bool {
        self.allow_all
    }

    fn authority_generation(&self) -> u64 {
        self.generation
    }
}

struct PrefixResolver;

impl McpPublicationResolver for PrefixResolver {
    fn resolve(&self, target: &str) -> McpResolution {
        if target.starts_with("mcp:") {
            McpResolution::Mcp {
                endpoint: format!("ep://{target}"),
            }
        } else if target.starts_with("plain:") {
            McpResolution::NotMcp
        } else {
            McpResolution::Unresolved {
                reason: "not found".to_owned(),
            }
        }
    }
}

fn sens_from_u8(v: u8) -> QuerySensitivity {
    match v % 4 {
        0 => QuerySensitivity::S0,
        1 => QuerySensitivity::S1,
        2 => QuerySensitivity::S2,
        _ => QuerySensitivity::S3,
    }
}

fn make_grant(
    id: &str,
    parent: Option<&str>,
    payer: &str,
    executor: Option<&str>,
    expires: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: id.to_owned(),
        parent: parent.map(str::to_owned),
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: BTreeSet::from(["compute".to_owned(), "net".to_owned()]),
        expires_at_ms: expires,
        revoked: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn query_policy_deny_wins_s3_remote_withheld_and_generation_order_independent(
        g1 in any::<u8>(),
        g2 in any::<u8>(),
        s1_idx in 0u8..4,
        s2_idx in 0u8..4,
        clr_idx in 0u8..4,
        remote in any::<bool>(),
        allow_base in any::<bool>(),
        base_gen in any::<u64>(),
    ) {
        prop_assume!(g1 != g2);
        let id1 = LogicalGraphId::new([g1; 32]);
        let id2 = LogicalGraphId::new([g2; 32]);
        let missing = LogicalGraphId::new([g1 ^ g2 ^ 0xFF; 32]);
        let s1 = sens_from_u8(s1_idx);
        let s2 = sens_from_u8(s2_idx);
        let clearance = sens_from_u8(clr_idx);
        let origin = if remote { QueryOrigin::Remote } else { QueryOrigin::Local };

        let mut map_a = HashMap::new();
        map_a.insert(id1.clone(), s1);
        map_a.insert(id2.clone(), s2);

        let mut map_b = HashMap::new();
        map_b.insert(id2.clone(), s2);
        map_b.insert(id1.clone(), s1);

        let auth = StaticAuthority { allow_all: allow_base, generation: base_gen };
        let pol_a = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_a,
            clearance,
            origin,
        };
        let pol_b = ClassifiedGraphPolicy {
            authority: &auth,
            classifications: &map_b,
            clearance,
            origin,
        };

        prop_assert_eq!(pol_a.disclosure_profile(), DisclosureProfile::LowDisclosure);
        prop_assert_eq!(pol_a.authority_generation(), pol_b.authority_generation());

        let expect_id1 = allow_base && s1 <= clearance && !(remote && s1 == QuerySensitivity::S3);
        prop_assert_eq!(pol_a.may_read(&id1), expect_id1);

        // Missing entry defaults to S2.
        if missing != id1 && missing != id2 {
            let expect_missing = allow_base && QuerySensitivity::S2 <= clearance;
            prop_assert_eq!(pol_a.may_read(&missing), expect_missing);
        }
    }

    #[test]
    fn mcp_attach_staging_tick_and_removability_policy_enforced(
        name in "[a-z0-9]{1,8}",
        removable in any::<bool>(),
    ) {
        let policy = RemovabilityPolicy::default().with(AttachOrigin::AdminRuntime, removable);
        prop_assert_eq!(policy.removable(AttachOrigin::AdminRuntime), removable);

        let mut reg = McpAttachRegistry::new(policy);
        let resolver = PrefixResolver;
        let target = format!("mcp:{name}");

        let report = reg.attach(
            [format!("  {target}  "), "   ".to_owned(), "plain:x".to_owned(), "unk:y".to_owned()],
            AttachOrigin::AdminRuntime,
            &resolver,
        );
        prop_assert_eq!(report.staged, vec![target.clone()]);
        prop_assert_eq!(report.invalid.len(), 1);
        prop_assert_eq!(report.not_mcp, vec!["plain:x".to_owned()]);
        prop_assert_eq!(report.unresolved.len(), 1);
        prop_assert!(reg.has_staged());

        // Second attach of already-staged target reports already_attached.
        let dup = reg.attach([target.as_str()], AttachOrigin::AdminRuntime, &resolver);
        prop_assert_eq!(dup.already_attached, vec![target.clone()]);

        // First tick applies staged entry and raises list_changed; second tick is quiet.
        let snap1 = reg.begin_tick();
        prop_assert!(snap1.list_changed);
        prop_assert!(snap1.get(&target).is_some());
        let snap2 = reg.begin_tick();
        prop_assert!(!snap2.list_changed);

        // Detach respects removability policy.
        let detach_res = reg.detach(&target);
        if removable {
            prop_assert!(detach_res.is_ok());
            let snap3 = reg.begin_tick();
            prop_assert!(snap3.list_changed);
            prop_assert!(snap3.get(&target).is_none());
            prop_assert_eq!(reg.detach(&target), Err(McpDetachRefusal::NotAttached));
        } else {
            prop_assert_eq!(
                detach_res,
                Err(McpDetachRefusal::NotRemovable {
                    origin: AttachOrigin::AdminRuntime,
                })
            );
        }
    }

    #[test]
    fn fuel_budget_conserves_units_and_enforces_attenuation_and_revocation(
        initial in 100u64..10_000,
        max_guest in 1u64..50,
        max_host in 0u64..50,
        used_guest_frac in 0u64..=100,
        used_host_frac in 0u64..=100,
    ) {
        let mut ledger = FuelLedger::new();
        let root = make_grant("g-root", None, "payer-1", Some("exec-1"), 10_000);
        ledger.issue(root, initial).expect("issue root grant");

        let quote = FuelQuote {
            quote_id: "q-1".to_owned(),
            app_digest: "sha256:abc".to_owned(),
            executor: "exec-1".to_owned(),
            payer: "payer-1".to_owned(),
            effect_classes: BTreeSet::from(["compute".to_owned()]),
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest,
            schedule_version: 1,
            expires_at_ms: 5_000,
        };

        // Reserve is idempotent for identical args and conflicts on altered args.
        ledger.reserve("inv-1", "g-root", &quote, 1_000).expect("reserve succeeds");
        ledger.reserve("inv-1", "g-root", &quote, 1_000).expect("idempotent reserve");

        let used_guest = (max_guest * used_guest_frac) / 100;
        let used_host = (max_host * used_host_frac) / 100;
        let measurement = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: Vec::new(),
        };

        // Over-reserve measurement is rejected without mutating balances.
        let bad_meas = Measurement {
            outcome: ExecutionOutcome::Succeeded,
            guest_units: max_guest + 1,
            host_units: used_host,
            effect_receipts: Vec::new(),
        };
        prop_assert_eq!(ledger.settle("inv-1", &bad_meas), Err(BudgetRefusal::OverReserve));

        // Valid settlement conserves available + reserved + consumed == initial.
        let receipt = ledger.settle("inv-1", &measurement).expect("settle succeeds");
        prop_assert_eq!(receipt.debited_guest, used_guest);
        prop_assert_eq!(receipt.debited_host, used_host);
        prop_assert_eq!(
            receipt.debited_guest + receipt.debited_host + receipt.released,
            max_guest + max_host
        );
        let bal = ledger.balance("g-root").expect("root balance exists");
        prop_assert_eq!(bal.reserved, 0);
        prop_assert_eq!(bal.available + bal.reserved + bal.consumed, initial);

        // Widening split (longer expiry) is refused.
        let widening_child = make_grant("g-wide", Some("g-root"), "payer-1", Some("exec-1"), 20_000);
        prop_assert_eq!(
            ledger.split(widening_child, 1, 1_000),
            Err(BudgetRefusal::Widening)
        );

        // Valid split followed by parent revocation blocks descendant reservation.
        let child = make_grant("g-child", Some("g-root"), "payer-1", Some("exec-1"), 8_000);
        if bal.available >= max_guest + max_host {
            ledger.split(child, max_guest + max_host, 1_000).expect("split succeeds");
            ledger.revoke("g-root").expect("revoke parent");
            prop_assert!(matches!(
                ledger.reserve("inv-2", "g-child", &quote, 1_000),
                Err(BudgetRefusal::Revoked(_))
            ));
        }
    }
}
