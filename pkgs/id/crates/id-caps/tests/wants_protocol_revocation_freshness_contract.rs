//! Contract tests locking the `revocation_freshness` per-namespace policy-view
//! freshness contract against `WANTS_PROTOCOL.md` (`pkgs/id/crates/id-caps`).
//!
//! Covers:
//! - Exact 5 `FreshnessRefusal::code()` stable machine codes
//!   (`policy_view_never_confirmed`, `policy_view_stale`,
//!   `policy_view_confirmed_in_future`, `policy_view_behind_required`,
//!   `policy_view_diverged`) and 4 `FreshnessContract::label()` values
//!   (`serve-and-name`, `max-age`, `at-least`, `max-age+at-least`).
//! - Check precedence: required frontier (`Diverged` before `Behind`) is always
//!   evaluated before confirmation age (`ConfirmedInFuture`, `NeverConfirmed`,
//!   `Stale`).
//! - `NamespaceContracts` default fallback, override replacement return value,
//!   and `serve-and-name` offline read honesty (`ReadPosition::describe`).
//! - `FreshnessContract::stricter_of` join-semilattice laws (commutativity,
//!   idempotence, identity `serve_and_name()`, `ContractConflict` on
//!   incomparable product-order list marks or kind mismatches).
//! - `proptest!` boundary checks for `max_age` exact threshold (`age <= max_age`
//!   serves, `age > max_age` refuses with `Stale`), future-clock fail-closed
//!   behavior, and `stricter_of` never loosening an existing contract.

use id_caps::revocation_freshness::{
    ContractConflict, FreshnessContract, FreshnessDecision, FreshnessRefusal, NamespaceContracts,
    PolicyPosition, decide,
};
use id_core::freshness::{Frontier, InputFrontier, InputId};
use proptest::prelude::*;

fn rel(name: &str, checkpoint: u64) -> (InputId, InputFrontier) {
    (InputId::new(name), InputFrontier::relation(checkpoint))
}

fn list_mark(name: &str, head: u64, tomb: u64) -> (InputId, InputFrontier) {
    (InputId::new(name), InputFrontier::list(head, tomb))
}

fn mk_frontier(pairs: Vec<(InputId, InputFrontier)>) -> Frontier {
    Frontier::from_inputs(pairs)
}

#[test]
fn contract_labels_and_refusal_machine_codes_match_stable_vocabulary() {
    let open = FreshnessContract::serve_and_name();
    let age_only = FreshnessContract::max_age(30);
    let frontier_only = FreshnessContract::at_least(mk_frontier(vec![rel("rev", 1)]));
    let both = FreshnessContract::max_age(30).with_required(mk_frontier(vec![rel("rev", 1)]));

    assert_eq!(open.label(), "serve-and-name");
    assert!(!open.is_fail_closed());
    assert_eq!(age_only.label(), "max-age");
    assert!(age_only.is_fail_closed());
    assert_eq!(frontier_only.label(), "at-least");
    assert!(frontier_only.is_fail_closed());
    assert_eq!(both.label(), "max-age+at-least");
    assert!(both.is_fail_closed());

    assert_eq!(
        FreshnessRefusal::NeverConfirmed.code(),
        "policy_view_never_confirmed"
    );
    assert_eq!(
        FreshnessRefusal::Stale {
            age_secs: 61,
            max_age_secs: 60,
        }
        .code(),
        "policy_view_stale"
    );
    assert_eq!(
        FreshnessRefusal::ConfirmedInFuture {
            confirmed_at: 200,
            now: 100,
        }
        .code(),
        "policy_view_confirmed_in_future"
    );
    assert_eq!(
        FreshnessRefusal::Behind {
            missing: vec![InputId::new("roles")],
            lagging: vec![],
        }
        .code(),
        "policy_view_behind_required"
    );
    assert_eq!(
        FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("roles")],
        }
        .code(),
        "policy_view_diverged"
    );
}

#[test]
fn required_frontier_and_diverged_precedence_override_age_checks() {
    let contract = FreshnessContract::max_age(10).with_required(mk_frontier(vec![
        list_mark("roles", 5, 2),
        rel("revocations", 10),
    ]));

    // Both stale/unconfirmed AND diverged + behind -> Diverged wins over Behind and NeverConfirmed.
    let diverged_pos = PolicyPosition::unconfirmed(mk_frontier(vec![list_mark("roles", 9, 1)]));
    assert_eq!(
        decide("vault", &contract, &diverged_pos, 10_000),
        FreshnessDecision::Refuse(FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("roles")],
        })
    );

    // Kind mismatch (Relation vs List) is also Diverged.
    let kind_mismatch = PolicyPosition::confirmed(mk_frontier(vec![rel("roles", 99)]), 10_000);
    assert_eq!(
        decide("vault", &contract, &kind_mismatch, 10_000),
        FreshnessDecision::Refuse(FreshnessRefusal::Diverged {
            inputs: vec![InputId::new("roles")],
        })
    );

    // Behind wins over Stale and ConfirmedInFuture.
    let behind_and_future =
        PolicyPosition::confirmed(mk_frontier(vec![rel("revocations", 9)]), 99_999);
    assert_eq!(
        decide("vault", &contract, &behind_and_future, 1_000),
        FreshnessDecision::Refuse(FreshnessRefusal::Behind {
            missing: vec![InputId::new("roles")],
            lagging: vec![InputId::new("revocations")],
        })
    );
}

#[test]
fn namespace_contracts_apply_default_and_return_replaced_declarations() {
    let mut ns = NamespaceContracts::with_default(FreshnessContract::max_age(30));
    assert_eq!(
        ns.declare("public", FreshnessContract::serve_and_name()),
        None
    );

    let unconfirmed = PolicyPosition::unconfirmed(mk_frontier(vec![rel("rev", 4)]));
    assert_eq!(
        ns.decide("undeclared", &unconfirmed, 1_000),
        FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed)
    );

    let served = ns.decide("public", &unconfirmed, 1_000);
    assert!(matches!(served, FreshnessDecision::Serve(_)));
    if let FreshnessDecision::Serve(pos) = served {
        assert_eq!(pos.namespace, "public");
        assert_eq!(pos.contract, "serve-and-name");
        assert_eq!(pos.confirmed_at, None);
        assert_eq!(pos.age_secs, None);
        assert_eq!(
            pos.describe(),
            "policy view rev=relation:4, never confirmed (serve-and-name)"
        );
    }

    assert_eq!(
        ns.declare("public", FreshnessContract::max_age(5)),
        Some(FreshnessContract::serve_and_name())
    );
    assert_eq!(ns.contract_for("public").max_age_secs(), Some(5));
}

#[test]
fn stricter_of_detects_incomparable_marks_and_preserves_identity() -> Result<(), String> {
    let a = FreshnessContract::at_least(mk_frontier(vec![list_mark("roles", 5, 1)]));
    let b = FreshnessContract::at_least(mk_frontier(vec![list_mark("roles", 3, 2)]));
    assert_eq!(
        a.stricter_of(&b),
        Err(ContractConflict {
            input: InputId::new("roles"),
        })
    );

    let kind_a = FreshnessContract::at_least(mk_frontier(vec![rel("roles", 1)]));
    assert_eq!(
        a.stricter_of(&kind_a),
        Err(ContractConflict {
            input: InputId::new("roles"),
        })
    );

    let open = FreshnessContract::serve_and_name();
    let joined = open.stricter_of(&a).map_err(|err| format!("{err}"))?;
    assert_eq!(joined, a);
    let idemp = a.stricter_of(&a).map_err(|err| format!("{err}"))?;
    assert_eq!(idemp, a);
    Ok(())
}

proptest! {
    #[test]
    fn max_age_boundary_serves_exact_threshold_and_refuses_above_or_future(
        confirmed_at in 0u64..=1_000_000u64,
        now in 0u64..=1_000_000u64,
        max_age in 0u64..=100_000u64,
    ) {
        let contract = FreshnessContract::max_age(max_age);
        let pos = PolicyPosition::confirmed(Frontier::new(), confirmed_at);
        let decision = decide("ns", &contract, &pos, now);

        if confirmed_at > now {
            prop_assert_eq!(
                decision,
                FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture { confirmed_at, now })
            );
        } else {
            let age = now - confirmed_at;
            if age <= max_age {
                prop_assert!(matches!(
                    decision,
                    FreshnessDecision::Serve(ref r) if r.age_secs == Some(age)
                ));
            } else {
                prop_assert_eq!(
                    decision,
                    FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                        age_secs: age,
                        max_age_secs: max_age,
                    })
                );
            }
        }
    }

    #[test]
    fn stricter_of_is_commutative_and_never_loosens_decisions(
        age_a in 0u64..=10_000u64,
        age_b in 0u64..=10_000u64,
        req_a in 0u64..=1_000u64,
        req_b in 0u64..=1_000u64,
        have_rev in 0u64..=1_000u64,
        confirmed_at in 0u64..=20_000u64,
        now in 0u64..=20_000u64,
    ) {
        let ca = FreshnessContract::max_age(age_a)
            .with_required(mk_frontier(vec![rel("rev", req_a)]));
        let cb = FreshnessContract::max_age(age_b)
            .with_required(mk_frontier(vec![rel("rev", req_b)]));

        let ab = ca.stricter_of(&cb);
        let ba = cb.stricter_of(&ca);
        prop_assert_eq!(&ab, &ba);

        if let Ok(joined) = ab {
            prop_assert_eq!(joined.max_age_secs(), Some(age_a.min(age_b)));
            let pos = PolicyPosition::confirmed(mk_frontier(vec![rel("rev", have_rev)]), confirmed_at);
            let d_joined = decide("ns", &joined, &pos, now);
            let d_a = decide("ns", &ca, &pos, now);
            let d_b = decide("ns", &cb, &pos, now);

            // Joined contract serves iff both component contracts serve.
            prop_assert_eq!(
                matches!(d_joined, FreshnessDecision::Serve(_)),
                matches!(d_a, FreshnessDecision::Serve(_))
                    && matches!(d_b, FreshnessDecision::Serve(_))
            );
        }
    }
}
