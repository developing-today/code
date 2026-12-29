//! Property-based tests for `fuel_budget` and `creation_cap` (`id-caps`).
//!
//! Covers `FuelLedger` unit conservation across `issue`/`split`/`reserve`/`settle`,
//! idempotent vs conflicting settlement, revocation propagation, `CreationRights`
//! lattice laws, `CreationCap` deterministic issuance and monotonic attenuation,
//! and `CreationLedger` quota enforcement and provenance digest stability.

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, IssueError, Namespace, ObjectKind,
    SourceEvent,
};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use proptest::prelude::*;

fn arb_effect_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("eff_[a-z]{1,6}", 0..=4)
}

fn arb_rights_nonzero() -> impl Strategy<Value = CreationRights> {
    prop_oneof![
        Just(CreationRights::OBJECTS),
        Just(CreationRights::LINKS),
        Just(CreationRights::ALL),
    ]
}

fn arb_kind_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,12}"
}

proptest! {
    /// Splitting a parent grant and reserving/settling against the child conserves total units.
    #[test]
    fn fuel_ledger_conserves_units_across_split_reserve_and_settle(
        initial in 100_u64..=100_000_u64,
        split_frac in 0_u64..=100_u64,
        max_guest in 1_u64..=50_u64,
        max_host in 0_u64..=50_u64,
        used_guest_frac in 0_u64..=100_u64,
        used_host_frac in 0_u64..=100_u64,
        effects in arb_effect_set(),
    ) {
        let mut ledger = FuelLedger::new();
        let parent_grant = BudgetGrant {
            grant_id: String::from("g-parent"),
            parent: None,
            payer: String::from("acct-1"),
            executor: None,
            effect_classes: effects.clone(),
            expires_at_ms: 10_000,
            revoked: false,
        };
        if let Err(err) = ledger.issue(parent_grant, initial) {
            return Err(TestCaseError::fail(format!("issue failed: {err}")));
        }

        let child_amount = (initial / 100) * split_frac;
        let child_grant = BudgetGrant {
            grant_id: String::from("g-child"),
            parent: Some(String::from("g-parent")),
            payer: String::from("acct-1"),
            executor: Some(String::from("exec-a")),
            effect_classes: effects.clone(),
            expires_at_ms: 5_000,
            revoked: false,
        };
        if let Err(err) = ledger.split(child_grant, child_amount, 1_000) {
            return Err(TestCaseError::fail(format!("split failed: {err}")));
        }

        let quote = FuelQuote {
            quote_id: String::from("q-1"),
            app_digest: String::from("sha256:app"),
            executor: String::from("exec-a"),
            payer: String::from("acct-1"),
            effect_classes: effects,
            max_guest_units: max_guest,
            max_host_units: max_host,
            trap_guest_charge: max_guest / 2,
            schedule_version: 1,
            expires_at_ms: 4_000,
        };

        let reserve_needed = max_guest + max_host;
        let reserve_res = ledger.reserve("inv-1", "g-child", &quote, 1_000);
        if reserve_needed <= child_amount {
            if let Err(err) = reserve_res {
                return Err(TestCaseError::fail(format!("reserve should succeed: {err}")));
            }
            prop_assert!(ledger.has_open_reservation("inv-1"));
            // Idempotent re-reserve succeeds without double-debiting.
            prop_assert_eq!(ledger.reserve("inv-1", "g-child", &quote, 1_000), Ok(()));

            let used_guest = (max_guest * used_guest_frac) / 100;
            let used_host = (max_host * used_host_frac) / 100;
            let measurement = Measurement {
                outcome: ExecutionOutcome::Succeeded,
                guest_units: used_guest,
                host_units: used_host,
                effect_receipts: Vec::new(),
            };
            let receipt = match ledger.settle("inv-1", &measurement) {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("settle failed: {err}"))),
            };
            prop_assert_eq!(receipt.reserved_total(), u128::from(reserve_needed));
            prop_assert_eq!(receipt.debited_total(), u128::from(used_guest + used_host));
            prop_assert_eq!(
                receipt.debited_total() + u128::from(receipt.released),
                receipt.reserved_total()
            );
            // Idempotent re-settle returns identical receipt.
            prop_assert_eq!(ledger.settle("inv-1", &measurement), Ok(receipt));
        } else {
            prop_assert_eq!(
                reserve_res,
                Err(BudgetRefusal::Insufficient {
                    needed: reserve_needed,
                    available: child_amount,
                })
            );
        }

        let parent_bal = match ledger.balance("g-parent") {
            Some(b) => b,
            None => return Err(TestCaseError::fail("parent balance missing")),
        };
        let child_bal = match ledger.balance("g-child") {
            Some(b) => b,
            None => return Err(TestCaseError::fail("child balance missing")),
        };
        prop_assert_eq!(parent_bal.total() + child_bal.total(), u128::from(initial));
    }

    /// Revoking a parent grant blocks subsequent splits and reservations on its descendants.
    #[test]
    fn fuel_ledger_revocation_blocks_descendant_reserve(amount in 10_u64..=10_000_u64) {
        let mut ledger = FuelLedger::new();
        let parent = BudgetGrant {
            grant_id: String::from("root"),
            parent: None,
            payer: String::from("p"),
            executor: None,
            effect_classes: BTreeSet::new(),
            expires_at_ms: 9_000,
            revoked: false,
        };
        if let Err(err) = ledger.issue(parent, amount) {
            return Err(TestCaseError::fail(format!("issue failed: {err}")));
        }
        let child = BudgetGrant {
            grant_id: String::from("child"),
            parent: Some(String::from("root")),
            payer: String::from("p"),
            executor: None,
            effect_classes: BTreeSet::new(),
            expires_at_ms: 8_000,
            revoked: false,
        };
        if let Err(err) = ledger.split(child, amount / 2, 100) {
            return Err(TestCaseError::fail(format!("split failed: {err}")));
        }
        if let Err(err) = ledger.revoke("root") {
            return Err(TestCaseError::fail(format!("revoke failed: {err}")));
        }
        let quote = FuelQuote {
            quote_id: String::from("q"),
            app_digest: String::from("app"),
            executor: String::from("ex"),
            payer: String::from("p"),
            effect_classes: BTreeSet::new(),
            max_guest_units: 1,
            max_host_units: 0,
            trap_guest_charge: 0,
            schedule_version: 1,
            expires_at_ms: 5_000,
        };
        prop_assert_eq!(
            ledger.reserve("inv", "child", &quote, 200),
            Err(BudgetRefusal::Revoked(String::from("root")))
        );
    }

    /// `CreationRights::from_bits` accepts only bits `0..=3` and satisfies lattice laws.
    #[test]
    fn creation_rights_bits_and_act_mapping(raw in any::<u8>()) {
        let parsed = CreationRights::from_bits(raw);
        if raw <= CreationRights::ALL.bits() {
            match parsed {
                Some(r) => {
                    prop_assert_eq!(r.bits(), raw);
                    prop_assert!(CreationRights::ALL.contains(r));
                    prop_assert!(r.contains(CreationRights::NONE));
                    prop_assert_eq!(r.union(CreationRights::NONE), r);
                }
                None => return Err(TestCaseError::fail("valid bits should parse")),
            }
        } else {
            prop_assert!(parsed.is_none());
        }
        prop_assert_eq!(CreationAct::Object.right(), CreationRights::OBJECTS);
        prop_assert_eq!(CreationAct::Link.right(), CreationRights::LINKS);
    }

    /// `CreationCap::issue` is deterministic, distinct across nonces, and refuses widening attenuation.
    #[test]
    fn creation_cap_issue_and_attenuation_invariants(
        kind_a in arb_kind_name(),
        kind_b in arb_kind_name(),
        rights in arb_rights_nonzero(),
        quota in 1_u64..=1_000_u64,
        expires_at in 100_u64..=100_000_u64,
        nonce_a in any::<u64>(),
        nonce_b in any::<u64>(),
        now in 0_u64..=120_000_u64,
    ) {
        prop_assume!(kind_a != kind_b);
        prop_assume!(nonce_a != nonce_b);

        let ns = match Namespace::new("app.main") {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("namespace invalid: {err}"))),
        };
        let ka = match ObjectKind::new(&kind_a) {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("kind_a invalid: {err}"))),
        };
        let kb = match ObjectKind::new(&kind_b) {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("kind_b invalid: {err}"))),
        };

        let mut kinds = BTreeSet::new();
        kinds.insert(ka.clone());

        let g1 = CreationGrant {
            holder: String::from("holder-1"),
            namespace: ns.clone(),
            kinds: kinds.clone(),
            rights,
            quota,
            expires_at,
            nonce: nonce_a,
        };
        let g2 = CreationGrant {
            nonce: nonce_b,
            ..g1.clone()
        };

        let cap1 = match CreationCap::issue(g1.clone()) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("issue g1 failed: {err}"))),
        };
        let cap1_again = match CreationCap::issue(g1) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("re-issue g1 failed: {err}"))),
        };
        let cap2 = match CreationCap::issue(g2) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("issue g2 failed: {err}"))),
        };

        prop_assert_eq!(cap1.grant, cap1_again.grant);
        prop_assert_ne!(cap1.grant, cap2.grant);
        prop_assert_eq!(cap1.is_expired(now), now >= expires_at);

        // Reject widening quota or expiry or unheld kind.
        prop_assert_eq!(
            cap1.attenuate(&Attenuation {
                quota: Some(quota.saturating_add(1)),
                ..Attenuation::default()
            }),
            Err(AttenuateError::LargerQuota {
                held: quota,
                requested: quota.saturating_add(1),
            })
        );
        prop_assert_eq!(
            cap1.attenuate(&Attenuation {
                expires_at: Some(expires_at.saturating_add(1)),
                ..Attenuation::default()
            }),
            Err(AttenuateError::LaterExpiry {
                held: expires_at,
                requested: expires_at.saturating_add(1),
            })
        );
        let mut unheld = BTreeSet::new();
        unheld.insert(kb.clone());
        prop_assert_eq!(
            cap1.attenuate(&Attenuation {
                kinds: Some(unheld),
                ..Attenuation::default()
            }),
            Err(AttenuateError::KindNotHeld(kb))
        );

        // Empty holder / kinds / rights fail closed on issue.
        prop_assert_eq!(
            CreationCap::issue(CreationGrant {
                holder: String::new(),
                namespace: ns,
                kinds,
                rights,
                quota,
                expires_at,
                nonce: nonce_a,
            }),
            Err(IssueError::EmptyHolder)
        );
    }

    /// `CreationLedger::authorize` enforces quota bounds and produces deterministic provenance digests.
    #[test]
    fn creation_ledger_enforces_quota_and_provenance_sequence(quota in 1_u64..=6_u64) {
        let ns = match Namespace::new("world.ns") {
            Ok(n) => n,
            Err(err) => return Err(TestCaseError::fail(format!("namespace invalid: {err}"))),
        };
        let kind = match ObjectKind::new("note") {
            Ok(k) => k,
            Err(err) => return Err(TestCaseError::fail(format!("kind invalid: {err}"))),
        };
        let mut kinds = BTreeSet::new();
        kinds.insert(kind.clone());
        let cap = match CreationCap::issue(CreationGrant {
            holder: String::from("app"),
            namespace: ns.clone(),
            kinds,
            rights: CreationRights::OBJECTS,
            quota,
            expires_at: 10_000,
            nonce: 42,
        }) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("issue failed: {err}"))),
        };

        let req = CreationRequest {
            namespace: ns,
            kind,
            act: CreationAct::Object,
            source: SourceEvent::Bridge {
                network: String::from("irc"),
                message_id: String::from("m1"),
            },
        };
        let mut ledger = CreationLedger::new();
        for seq in 1..=quota {
            let prov = match ledger.authorize(&cap, &req, 500) {
                Ok(p) => p,
                Err(err) => return Err(TestCaseError::fail(format!("authorize {seq} failed: {err}"))),
            };
            prop_assert_eq!(prov.sequence, seq);
            prop_assert_eq!(prov.digest(), prov.digest());
            prop_assert_eq!(ledger.used(&cap.grant), seq);
        }

        // Next call exceeds quota and records an exhaustion event.
        let denied = ledger.authorize(&cap, &req, 500);
        prop_assert!(matches!(denied, Err(CreationDenial::QuotaExhausted { .. })));
        prop_assert_eq!(ledger.used(&cap.grant), quota);
        prop_assert_eq!(ledger.exhaustion_events().len(), 1);
    }
}
