//! Cross-module property-based tests for `account_quota` and `creation_cap`
//! (batch 20261227-044856z, Refs #4403, Refs #25105).

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::creation_cap::{
    Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant, CreationLedger,
    CreationRequest, CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN, NameError, Namespace,
    ObjectKind, SourceEvent,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `FuelRateBudget` enforces `would_admit` == `try_charge.is_ok()`, keeps
    /// refused charges free of spend, and rolls over cleanly after `FUEL_RATE_WINDOW`.
    #[test]
    fn fuel_rate_budget_admission_refusal_and_rollover(
        limit in 1u64..10_000,
        charge1 in 0u64..12_000,
        charge2 in 0u64..12_000,
        extra_ms in 0u64..2_500,
    ) {
        let quotas = AccountQuotas {
            max_worlds: 4,
            max_storage_bytes: 1024,
            max_fuel_per_second: limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let mut budget = quotas.fuel_budget();
        let t0 = Instant::now();
        prop_assert_eq!(budget.limit_per_second(), limit);
        prop_assert_eq!(budget.remaining_at(t0), limit);
        prop_assert_eq!(budget.time_until_rollover(t0), Duration::ZERO);

        let admit1 = budget.would_admit(t0, charge1);
        let res1 = budget.try_charge(t0, charge1);
        prop_assert_eq!(admit1, res1.is_ok());
        match res1 {
            Ok(()) => {
                prop_assert_eq!(budget.charged_in_window(), charge1);
                prop_assert_eq!(budget.total_charged(), charge1);
                prop_assert_eq!(budget.refusal_count(), 0);
                prop_assert_eq!(budget.remaining_in_window(), limit - charge1);
            }
            Err(refusal) => {
                prop_assert_eq!(budget.charged_in_window(), 0);
                prop_assert_eq!(budget.refusal_count(), 1);
                prop_assert_eq!(refusal.remaining_in_window(), limit);
                prop_assert_eq!(refusal.deficit(), charge1 - limit);
                prop_assert_eq!(refusal.exceeds_limit_alone(), charge1 > limit);
            }
        }

        let t1 = t0 + Duration::from_millis(extra_ms);
        let admit2 = budget.would_admit(t1, charge2);
        let res2 = budget.try_charge(t1, charge2);
        prop_assert_eq!(admit2, res2.is_ok());
        if Duration::from_millis(extra_ms) >= FUEL_RATE_WINDOW && charge2 <= limit {
            prop_assert!(res2.is_ok());
            prop_assert_eq!(budget.charged_in_window(), charge2);
        }

        // Zero-limit quotas must fail validation.
        let bad = AccountQuotas {
            max_worlds: 0,
            max_storage_bytes: 1024,
            max_fuel_per_second: limit,
        };
        prop_assert!(bad.validate().is_err());
        let _ = FuelRateBudget::new(limit);
    }

    /// `CreationCap::attenuate` only narrows (never widens) kinds, rights,
    /// quota, or expiry, and `CreationLedger::authorize` enforces exact quota
    /// ceilings with visible `QuotaExhausted` events and deterministic provenance digests.
    #[test]
    fn creation_cap_attenuation_and_ledger_quota_invariants(
        quota in 1u64..8,
        narrow_quota in 1u64..8,
        expires_at in 100u64..1_000,
        narrow_exp in 50u64..1_200,
        nonce in any::<u64>(),
        holder in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let Ok(ns) = Namespace::new("world.notes") else {
            return Err(TestCaseError::fail("Namespace::new failed"));
        };
        let Ok(k_note) = ObjectKind::new("note") else {
            return Err(TestCaseError::fail("ObjectKind::new(note) failed"));
        };
        let Ok(k_tag) = ObjectKind::new("tag") else {
            return Err(TestCaseError::fail("ObjectKind::new(tag) failed"));
        };

        let grant = CreationGrant {
            holder,
            namespace: ns.clone(),
            kinds: BTreeSet::from([k_note.clone(), k_tag.clone()]),
            rights: CreationRights::ALL,
            quota,
            expires_at,
            nonce,
        };
        let Ok(cap) = CreationCap::issue(grant) else {
            return Err(TestCaseError::fail("CreationCap::issue failed"));
        };

        // Attenuate check: succeeds iff narrow_quota <= quota && narrow_exp <= expires_at.
        let att = Attenuation {
            kinds: Some(BTreeSet::from([k_note.clone()])),
            rights: Some(CreationRights::OBJECTS),
            quota: Some(narrow_quota),
            expires_at: Some(narrow_exp),
        };
        let att_res = cap.attenuate(&att);
        if narrow_quota <= quota && narrow_exp <= expires_at {
            let Ok(child) = att_res else {
                return Err(TestCaseError::fail("valid narrowing attenuation failed"));
            };
            prop_assert_eq!(child.quota, narrow_quota);
            prop_assert_eq!(child.expires_at, narrow_exp);
            prop_assert_eq!(child.rights, CreationRights::OBJECTS);

            let mut ledger = CreationLedger::new();
            let req = CreationRequest {
                namespace: ns.clone(),
                kind: k_note.clone(),
                act: CreationAct::Object,
                source: SourceEvent::Bridge {
                    network: "irc".to_owned(),
                    message_id: "m1".to_owned(),
                },
            };

            // Link act is denied because child only holds OBJECTS.
            let link_req = CreationRequest {
                namespace: ns.clone(),
                kind: k_note.clone(),
                act: CreationAct::Link,
                source: req.source.clone(),
            };
            prop_assert_eq!(
                ledger.authorize(&child, &link_req, narrow_exp.saturating_sub(1)),
                Err(CreationDenial::ActNotGranted(CreationAct::Link))
            );

            // Exactly `narrow_quota` object creations succeed; next exhausts quota.
            let mut digests = BTreeSet::new();
            for seq in 1..=narrow_quota {
                let Ok(prov) = ledger.authorize(&child, &req, narrow_exp.saturating_sub(1)) else {
                    return Err(TestCaseError::fail("in-quota authorize failed"));
                };
                prop_assert_eq!(prov.sequence, seq);
                prop_assert!(digests.insert(prov.digest()));
            }
            prop_assert_eq!(ledger.used(&child.grant), narrow_quota);
            let over = ledger.authorize(&child, &req, narrow_exp.saturating_sub(1));
            prop_assert!(matches!(over, Err(CreationDenial::QuotaExhausted(_))));
            prop_assert_eq!(ledger.exhaustion_events().len(), 1);

            // Expired request is denied before quota check.
            prop_assert!(
                matches!(
                    ledger.authorize(&child, &req, narrow_exp),
                    Err(CreationDenial::Expired { .. })
                ),
                "expected Expired denial"
            );
        } else {
            prop_assert!(att_res.is_err());
        }
    }

    /// `Namespace` and `ObjectKind` enforce length ceilings and reject empty
    /// strings, and `CreationRights::from_bits` rejects unknown high bits.
    #[test]
    fn creation_cap_name_and_rights_bounds(
        extra_ns in 1usize..16,
        extra_kind in 1usize..16,
        raw_bits in any::<u8>(),
    ) {
        prop_assert_eq!(Namespace::new(""), Err(NameError::Empty));
        prop_assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
        prop_assert_eq!(
            Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + extra_ns)),
            Err(NameError::TooLong {
                len: MAX_NAMESPACE_LEN + extra_ns,
                max: MAX_NAMESPACE_LEN
            })
        );
        prop_assert_eq!(
            ObjectKind::new(&"k".repeat(MAX_KIND_LEN + extra_kind)),
            Err(NameError::TooLong {
                len: MAX_KIND_LEN + extra_kind,
                max: MAX_KIND_LEN
            })
        );
        if raw_bits <= CreationRights::ALL.bits() {
            let Some(rights) = CreationRights::from_bits(raw_bits) else {
                return Err(TestCaseError::fail("valid CreationRights bits rejected"));
            };
            prop_assert_eq!(rights.bits(), raw_bits);
            prop_assert!(CreationRights::ALL.contains(rights));
        } else {
            prop_assert_eq!(CreationRights::from_bits(raw_bits), None);
        }
    }
}
