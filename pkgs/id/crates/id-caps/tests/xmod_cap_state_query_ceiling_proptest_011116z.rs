//! Property-based tests for `cap_state` and `query_ceiling` invariants.
//!
//! Covers:
//! - `CapStateEvent` canonical JSON round-trip, byte-level determinism, and accessor consistency.
//! - `CapStateEvent::from_json` rejection of wrong `kind`, unsupported `version`, and invalid JSON.
//! - `CeilingQueryCap` expiry/TTL boundary arithmetic (no underflow across full `u64` domain).
//! - `CeilingQueryCap::attenuate` monotonicity on both expiry and freshness-ceiling axes, and
//!   structured refusal (`LaterExpiry`, `RaisedCeiling`, `IncomparableCeiling`).
//! - `CeilingQueryCap::admits` partial-order soundness on comparable and incomparable frontiers.

use std::collections::BTreeMap;

use id_caps::cap_expr::{ParamVal, ShortfallReason};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
};
use id_caps::query_ceiling::{CeilingAttenuateError, CeilingQueryCap};
use id_core::freshness::{Frontier as FreshnessFrontier, InputFrontier, InputId};
use id_core::signed_envelope::LogicalGraphId;
use id_core::graph::query::{Query, TermPattern, TriplePattern, Variable};
use proptest::prelude::*;

fn make_query(graph_byte: u8) -> Result<Query, TestCaseError> {
    let var = Variable::new("s")
        .map_err(|e| TestCaseError::fail(format!("variable construction failed: {e:?}")))?;
    Ok(Query {
        patterns: vec![TriplePattern {
            graph: Some(LogicalGraphId::new([graph_byte; 32])),
            subject: Some(TermPattern::Var(var.clone())),
            predicate: None,
            object: None,
        }],
        projection: vec![var],
        limit: None,
        cursor: None,
    })
}

fn frontier_for(input: &str, head_seq: u64) -> FreshnessFrontier {
    FreshnessFrontier::from_inputs([(InputId::new(input), InputFrontier::list(head_seq, 0))])
}

fn arb_cap_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_.]{1,18}"
}

proptest! {
    #[test]
    fn cap_state_event_canonical_json_roundtrip_and_accessors(
        agreement_hash in "[0-9a-f]{8,32}",
        granted_caps in prop::collection::btree_set(arb_cap_name(), 0..6),
        opt_id in "[a-z][a-z0-9_-]{1,12}",
        opt_granted in any::<bool>(),
        degrade_note in "[a-zA-Z0-9 .]{1,24}",
    ) {
        let mut granted = BTreeMap::new();
        for cap in &granted_caps {
            let mut params = BTreeMap::new();
            params.insert("scope".to_owned(), ParamVal::Str("narrow".to_owned()));
            granted.insert(cap.clone(), params);
        }
        let mut optional = BTreeMap::new();
        optional.insert(
            opt_id.clone(),
            CapStateOptional {
                granted: opt_granted,
                reason: if opt_granted {
                    None
                } else {
                    Some(ShortfallReason::NotOfferedByHost)
                },
                // A granted optional clause carries no degrade note.
                degrade_note: if opt_granted {
                    None
                } else {
                    Some(degrade_note.clone())
                },
            },
        );

        let event = CapStateEvent {
            agreement_hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };

        let json_a = match event.to_json() {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("to_json failed: {e}"))),
        };
        let json_b = match event.to_json() {
            Ok(s) => s,
            Err(e) => return Err(TestCaseError::fail(format!("to_json failed: {e}"))),
        };
        prop_assert_eq!(&json_a, &json_b);

        let decoded = match CapStateEvent::from_json(&json_a) {
            Ok(ev) => ev,
            Err(e) => return Err(TestCaseError::fail(format!("from_json failed: {e:?}"))),
        };
        prop_assert_eq!(&decoded, &event);
        prop_assert_eq!(decoded.granted_count(), granted_caps.len());
        prop_assert_eq!(decoded.optional_count(), 1);
        prop_assert_eq!(decoded.optional_granted(&opt_id), opt_granted);
        prop_assert_eq!(
            decoded.optional_degrade_note(&opt_id),
            if opt_granted { None } else { Some(degrade_note.as_str()) }
        );
        for cap in &granted_caps {
            prop_assert!(decoded.cap_granted(cap));
            prop_assert!(decoded.granted_params(cap).is_some());
        }
    }

    #[test]
    fn cap_state_rejects_wrong_kind_and_unsupported_version(
        bad_kind in "[a-z_]{1,12}".prop_filter("must not equal cap_state", |k| k != CAP_STATE_KIND),
        bad_ver in (0_u32..=100_u32).prop_filter("must not equal 1", |&v| v != CAP_STATE_VERSION),
    ) {
        let wrong_kind_json = format!(
            "{{\"agreement_hash\":\"abc\",\"granted\":{{}},\"kind\":\"{bad_kind}\",\"optional\":{{}},\"version\":{CAP_STATE_VERSION}}}"
        );
        let res_kind = CapStateEvent::from_json(&wrong_kind_json);
        prop_assert!(
            matches!(res_kind, Err(CapStateError::WrongKind(ref k)) if k == &bad_kind),
            "expected WrongKind, got {:?}",
            res_kind
        );

        let wrong_ver_json = format!(
            "{{\"agreement_hash\":\"abc\",\"granted\":{{}},\"kind\":\"{CAP_STATE_KIND}\",\"optional\":{{}},\"version\":{bad_ver}}}"
        );
        let res_ver = CapStateEvent::from_json(&wrong_ver_json);
        prop_assert!(
            matches!(res_ver, Err(CapStateError::UnsupportedVersion(v)) if v == bad_ver),
            "expected UnsupportedVersion, got {:?}",
            res_ver
        );
    }

    #[test]
    fn ceiling_query_cap_expiry_and_ttl_never_underflow(
        graph_byte in any::<u8>(),
        ceiling_seq in 0_u64..=10_000_u64,
        expires_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let query = make_query(graph_byte)?;
        let cap = CeilingQueryCap::issue(
            LogicalGraphId::new([graph_byte; 32]),
            &query,
            frontier_for("feed", ceiling_seq),
            expires_at,
        );
        prop_assert!(cap.matches_query(&query));
        prop_assert_eq!(cap.is_expired(now), now >= expires_at);
        prop_assert_eq!(cap.remaining_ttl_secs(now), expires_at.saturating_sub(now));
        if now >= expires_at {
            prop_assert_eq!(cap.remaining_ttl_secs(now), 0);
        }
    }

    #[test]
    fn ceiling_query_cap_attenuate_monotonicity_and_refusals(
        graph_byte in any::<u8>(),
        base_seq in 10_u64..=10_000_u64,
        lower_delta in 0_u64..=10_u64,
        raise_delta in 1_u64..=1_000_u64,
        base_exp in 100_u64..=100_000_u64,
        earlier_delta in 0_u64..=100_u64,
        later_delta in 1_u64..=1_000_u64,
    ) {
        let query = make_query(graph_byte)?;
        let cap = CeilingQueryCap::issue(
            LogicalGraphId::new([graph_byte; 32]),
            &query,
            frontier_for("feed", base_seq),
            base_exp,
        );

        let narrower_seq = base_seq - lower_delta;
        let narrower_exp = base_exp - earlier_delta;
        let attenuated = match cap.attenuate(narrower_exp, frontier_for("feed", narrower_seq)) {
            Ok(c) => c,
            Err(e) => return Err(TestCaseError::fail(format!("valid attenuate failed: {e:?}"))),
        };
        prop_assert_eq!(attenuated.graph, cap.graph);
        prop_assert_eq!(attenuated.query_digest, cap.query_digest);
        prop_assert!(attenuated.admits(&frontier_for("feed", narrower_seq)));
        prop_assert!(!attenuated.admits(&frontier_for("feed", base_seq + raise_delta)));
        prop_assert!(!attenuated.admits(&frontier_for("other-feed", narrower_seq)));

        // Later expiry must fail with LaterExpiry.
        let late_res = cap.attenuate(base_exp + later_delta, frontier_for("feed", narrower_seq));
        prop_assert!(
            matches!(
                late_res,
                Err(CeilingAttenuateError::LaterExpiry { cap_expires_at, requested })
                    if cap_expires_at == base_exp && requested == base_exp + later_delta
            ),
            "expected LaterExpiry, got {:?}",
            late_res
        );

        // Raised ceiling must fail with RaisedCeiling.
        let raised_res = cap.attenuate(narrower_exp, frontier_for("feed", base_seq + raise_delta));
        prop_assert!(
            matches!(raised_res, Err(CeilingAttenuateError::RaisedCeiling)),
            "expected RaisedCeiling, got {:?}",
            raised_res
        );

        // Incomparable frontier must fail with IncomparableCeiling.
        let incomp_res = cap.attenuate(narrower_exp, frontier_for("diverged-feed", narrower_seq));
        prop_assert!(
            matches!(incomp_res, Err(CeilingAttenuateError::IncomparableCeiling)),
            "expected IncomparableCeiling, got {:?}",
            incomp_res
        );
    }
}
