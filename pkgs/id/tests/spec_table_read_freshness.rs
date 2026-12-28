//! Spec-derived table-driven integration tests for `id_core::graph::read_freshness`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::read_freshness::{
    ContractTable, FreshnessContract, FreshnessRefusal, FreshnessVerdict, PolicyView,
    PositionToken, check_read,
};

fn tok(namespace: &str, policy_revision: u64, journal_seq: u64) -> PositionToken {
    PositionToken {
        namespace: namespace.to_owned(),
        policy_revision,
        journal_seq,
    }
}

fn view(
    namespace: &str,
    policy_revision: u64,
    journal_seq: u64,
    confirmed_at_ms: Option<u64>,
) -> PolicyView {
    PolicyView {
        namespace: namespace.to_owned(),
        policy_revision,
        journal_seq,
        confirmed_at_ms,
    }
}

#[test]
fn position_token_covers_truth_table() {
    let cases: &[(&str, u64, u64, &str, u64, u64, bool)] = &[
        ("ns/a", 5, 10, "ns/a", 5, 10, true),
        ("ns/a", 6, 12, "ns/a", 5, 10, true),
        ("ns/a", 6, 9, "ns/a", 5, 10, false),
        ("ns/a", 4, 12, "ns/a", 5, 10, false),
        ("ns/a", 5, 10, "ns/b", 5, 10, false),
        ("ns/a", 0, 0, "ns/a", 0, 0, true),
    ];

    for &(h_ns, h_pol, h_seq, n_ns, n_pol, n_seq, expected) in cases {
        let have = tok(h_ns, h_pol, h_seq);
        let need = tok(n_ns, n_pol, n_seq);
        assert_eq!(have.covers(&need), expected);
    }
}

#[test]
fn check_read_serve_and_name_and_token_refusals() {
    let v = view("ns/core", 4, 20, None);
    assert_eq!(
        FreshnessContract::default(),
        FreshnessContract::ServeAndName
    );

    // No token presented serves immediately even without confirmation timestamp.
    assert_eq!(
        check_read(FreshnessContract::ServeAndName, &v, None, 9_999),
        FreshnessVerdict::Serve(v.position())
    );

    // Covered token serves.
    let older = tok("ns/core", 4, 18);
    assert_eq!(
        check_read(FreshnessContract::ServeAndName, &v, Some(&older), 9_999),
        FreshnessVerdict::Serve(v.position())
    );

    // Wrong namespace is refused.
    let other_ns = tok("ns/other", 1, 1);
    assert_eq!(
        check_read(FreshnessContract::ServeAndName, &v, Some(&other_ns), 9_999),
        FreshnessVerdict::Refuse(FreshnessRefusal::WrongNamespace {
            reading: "ns/core".to_owned(),
            token: "ns/other".to_owned(),
        })
    );

    // Token ahead on policy_revision or journal_seq is refused with BehindToken.
    for ahead in [tok("ns/core", 5, 10), tok("ns/core", 4, 21)] {
        assert_eq!(
            check_read(FreshnessContract::ServeAndName, &v, Some(&ahead), 9_999),
            FreshnessVerdict::Refuse(FreshnessRefusal::BehindToken {
                have: v.position(),
                need: ahead,
            })
        );
    }
}

#[test]
fn check_read_require_fresh_proof_boundary_table() {
    let contract = FreshnessContract::RequireFreshProof { max_age_ms: 500 };

    let cases: &[(Option<u64>, u64, Result<(), Option<u64>>)] = &[
        (None, 1_500, Err(None)),
        (Some(1_000), 1_500, Ok(())),
        (Some(1_000), 1_501, Err(Some(501))),
        (Some(1_500), 1_500, Ok(())),
        (Some(2_000), 1_500, Ok(())), // saturating_sub clamps future clock skew to 0
    ];

    for &(confirmed_at_ms, now_ms, expected) in cases {
        let v = view("ns/strict", 2, 10, confirmed_at_ms);
        let verdict = check_read(contract, &v, None, now_ms);
        match expected {
            Ok(()) => assert_eq!(verdict, FreshnessVerdict::Serve(v.position())),
            Err(age_ms) => assert_eq!(
                verdict,
                FreshnessVerdict::Refuse(FreshnessRefusal::StaleProof {
                    age_ms,
                    max_age_ms: 500,
                })
            ),
        }
    }

    // WrongNamespace and BehindToken take precedence over StaleProof.
    let stale_view = view("ns/strict", 2, 10, None);
    let wrong_ns = tok("ns/elsewhere", 1, 1);
    assert_eq!(
        check_read(contract, &stale_view, Some(&wrong_ns), 10_000),
        FreshnessVerdict::Refuse(FreshnessRefusal::WrongNamespace {
            reading: "ns/strict".to_owned(),
            token: "ns/elsewhere".to_owned(),
        })
    );

    let ahead = tok("ns/strict", 3, 10);
    assert_eq!(
        check_read(contract, &stale_view, Some(&ahead), 10_000),
        FreshnessVerdict::Refuse(FreshnessRefusal::BehindToken {
            have: stale_view.position(),
            need: ahead,
        })
    );
}

#[test]
fn contract_table_defaults_overrides_and_dispatch() {
    let mut table = ContractTable::new();
    assert_eq!(
        table.contract("ns/unregistered"),
        FreshnessContract::ServeAndName
    );

    let unconfirmed = view("ns/unregistered", 1, 1, None);
    assert_eq!(
        table.check(&unconfirmed, None, 5_000),
        FreshnessVerdict::Serve(unconfirmed.position())
    );

    let strict = FreshnessContract::RequireFreshProof { max_age_ms: 100 };
    table.declare("ns/strict", strict);
    assert_eq!(table.contract("ns/strict"), strict);

    let stale = view("ns/strict", 1, 1, Some(1_000));
    assert_eq!(
        table.check(&stale, None, 1_101),
        FreshnessVerdict::Refuse(FreshnessRefusal::StaleProof {
            age_ms: Some(101),
            max_age_ms: 100,
        })
    );

    // Overriding back to ServeAndName relaxes future reads.
    table.declare("ns/strict", FreshnessContract::ServeAndName);
    assert_eq!(table.contract("ns/strict"), FreshnessContract::ServeAndName);
    assert_eq!(
        table.check(&stale, None, 1_101),
        FreshnessVerdict::Serve(stale.position())
    );
}
