//! Property-based tests for `agent_quota_ledger`, `membrane`, and `storage_needs`.
//!
//! Producer batch `20261223-124739z` (Refs #4403, Refs #25105).

use std::collections::BTreeSet;

use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::composition_purity::CompositionMode;
use id_caps::mcp_policy::Quota;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::role_config::{QuotaClass, Replenishment};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, MAX_NEED_NAME_BYTES, NeedKind, StorageNeedsError,
    storage_needs_from_app_toml,
};
use proptest::prelude::*;

fn make_class(budget_calls: u64, every: Option<(u64, u64)>) -> QuotaClass {
    QuotaClass {
        budget: Quota {
            frames: 0,
            tool_calls: budget_calls,
            program_invocations: 0,
        },
        replenishment: every.map(|(every_secs, amount)| Replenishment {
            every_secs,
            amount: Quota {
                frames: 0,
                tool_calls: amount,
                program_invocations: 0,
            },
        }),
    }
}

fn call_quota(calls: u64) -> Quota {
    Quota {
        frames: 0,
        tool_calls: calls,
        program_invocations: 0,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn agent_quota_ledger_reopen_preserves_spend_and_exhaustion_is_atomic(
        key_byte in any::<u8>(),
        budget in 1u64..100,
        charge1 in 0u64..100,
        period in 1u64..3600,
        t0 in 0u64..1_000_000,
        dt in 0u64..3600,
    ) {
        let key = [key_byte; 32];
        let class = make_class(budget, Some((period, 1)));
        let mut ledger = AgentQuotaLedger::open(key, "world-a", "worker", class.clone(), t0);

        let admitted = charge1 <= budget;
        prop_assert_eq!(ledger.can_admit(t0, call_quota(charge1)), admitted);
        let res = ledger.charge(t0, call_quota(charge1));
        if admitted {
            prop_assert!(res.is_ok());
            prop_assert_eq!(ledger.spend_at(t0).tool_calls, charge1);
        } else {
            let Err(err) = res else {
                return Err(TestCaseError::fail("over-budget charge succeeded"));
            };
            prop_assert_eq!(err.axis.as_str(), "tool_calls");
            prop_assert_eq!(err.replenishes_at, Some(t0.saturating_add(period)));
            prop_assert_eq!(ledger.spend_at(t0).tool_calls, 0);
        }

        // Round-trip through serde and reopen before replenishment tick: spend is never reset.
        let encoded = serde_json::to_string(&ledger).map_err(|err| TestCaseError::fail(format!("expected: ledger serializes, got {err:?}")))?;
        let mut restored: AgentQuotaLedger = serde_json::from_str(&encoded).map_err(|err| TestCaseError::fail(format!("expected: ledger deserializes, got {err:?}")))?;
        let before_tick = t0.saturating_add(dt % period);
        let expected_spend = ledger.spend_at(before_tick);
        restored.reopen("worker", class, before_tick);
        prop_assert_eq!(restored.spend_at(before_tick), expected_spend);
    }

    #[test]
    fn quota_ledger_store_double_checkout_refused_and_stale_close_ignored(
        key_byte in any::<u8>(),
        budget in 2u64..50,
        t0 in 0u64..10_000,
    ) {
        let key = [key_byte; 32];
        let class = make_class(budget, None);
        let mut store = QuotaLedgerStore::new();

        let mut stale = store
            .open(key, "world-x", "worker", class.clone(), t0)
            .map_err(|err| TestCaseError::fail(format!("expected: first open succeeds, got {err:?}")))?;
        prop_assert!(store.is_checked_out(&key, "world-x"));
        prop_assert!(store.open(key, "world-x", "worker", class.clone(), t0).is_err());

        stale.charge(t0, call_quota(1)).map_err(|err| TestCaseError::fail(format!("expected: charge within budget, got {err:?}")))?;
        let _released = store.release(&key, "world-x");
        prop_assert!(!store.is_checked_out(&key, "world-x"));

        let mut current = store
            .open(key, "world-x", "worker", class, t0 + 1)
            .map_err(|err| TestCaseError::fail(format!("expected: re-open after release succeeds, got {err:?}")))?;
        current.charge(t0 + 1, call_quota(2)).map_err(|err| TestCaseError::fail(format!("expected: new holder charges, got {err:?}")))?;

        // Stale handle close must be ignored and must not clear current checkout.
        prop_assert!(!store.close(stale));
        prop_assert!(store.is_checked_out(&key, "world-x"));

        // Current handle close succeeds and persists its spend.
        prop_assert!(store.close(current));
        prop_assert!(!store.is_checked_out(&key, "world-x"));
        prop_assert_eq!(
            store.spend_for_agent(&key, "world-x", t0 + 1).map(|q| q.tool_calls),
            Some(2)
        );
    }

    #[test]
    fn membrane_transitive_revocation_isolates_siblings_and_conserves_live_set(
        depth in 1usize..6,
        boundary_idx in 0usize..3,
    ) {
        let boundaries = [Boundary::Embed, Boundary::Integrate, Boundary::ExternalBridge];
        let b = boundaries[boundary_idx];
        let mut m = Membrane::new();

        let root_a = m.grant("cap.alpha");
        let root_b = m.grant("cap.beta");

        let mut chain = vec![root_a];
        for i in 0..depth {
            let parent = *chain.last().ok_or_else(|| TestCaseError::fail("empty delegation chain"))?;
            let child = m
                .derive(parent, b, &format!("cap.alpha.{i}"))
                .map_err(|err| TestCaseError::fail(format!("expected: derive from live parent, got {err:?}")))?;
            prop_assert_eq!(m.boundary(child), Some(b));
            chain.push(child);
        }

        let live_before = m.live_handles();
        prop_assert_eq!(live_before.len(), depth + 2);

        // Revoking root_a must revoke every handle in chain and leave root_b live.
        let revoked = m.revoke(root_a).map_err(|err| TestCaseError::fail(format!("expected: revoke root_a, got {err:?}")))?;
        let expected_revoked: BTreeSet<HandleId> = chain.iter().copied().collect();
        prop_assert_eq!(revoked, expected_revoked);

        for h in &chain {
            prop_assert!(!m.is_live(*h));
            prop_assert_eq!(m.check(*h), Err(MembraneError::Revoked(*h)));
            prop_assert_eq!(
                m.derive(*h, Boundary::from(CompositionMode::Embed), "cap.dead"),
                Err(MembraneError::Revoked(*h))
            );
        }
        prop_assert!(m.is_live(root_b));
        prop_assert_eq!(m.live_handles().len(), 1);
        prop_assert_eq!(
            m.check(HandleId(u64::MAX)),
            Err(MembraneError::UnknownHandle(HandleId(u64::MAX)))
        );
    }

    #[test]
    fn storage_needs_blob_object_exceeds_total_and_location_fields_rejected(
        max_total in 1u64..1_000_000,
        extra in 1u64..100_000,
        loc_idx in 0usize..LOCATION_FIELDS.len(),
    ) {
        let max_object = max_total + extra;
        let bad_blob = format!(
            "[storage.needs.assets]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {max_total}\nmax_object_bytes = {max_object}\naccess = \"private_world\"\nrange_read = false\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_blob),
            Err(StorageNeedsError::ObjectExceedsTotal { ref need }) if need == "assets"
        ), "expected StorageNeedsError");

        let good_blob = format!(
            "[storage.needs.assets]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {max_total}\nmax_object_bytes = {max_total}\naccess = \"private_world\"\nrange_read = true\n"
        );
        let parsed = storage_needs_from_app_toml(&good_blob).map_err(|err| TestCaseError::fail(format!("expected: valid blob_quota parses, got {err:?}")))?;
        prop_assert!(!parsed.is_empty());
        prop_assert!(!parsed.is_ephemeral_only());

        let loc_field = LOCATION_FIELDS[loc_idx];
        let bad_loc = format!(
            "[storage.needs.scratch]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 1024\n{loc_field} = \"forbidden\"\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_loc),
            Err(StorageNeedsError::LocationField { ref need, ref field })
                if need == "scratch" && field == loc_field
        ), "expected StorageNeedsError");
    }

    #[test]
    fn storage_needs_enum_roundtrips_and_overlong_name_rejected(
        extra_len in 1usize..32,
    ) {
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
            prop_assert_eq!(kind.to_string(), kind.as_str());
        }
        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }

        let long_name = "a".repeat(MAX_NEED_NAME_BYTES + extra_len);
        let bad_name_toml = format!(
            "[storage.needs.{long_name}]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = 64\n"
        );
        prop_assert!(matches!(
            storage_needs_from_app_toml(&bad_name_toml),
            Err(StorageNeedsError::InvalidName(_))
        ));
    }
}
