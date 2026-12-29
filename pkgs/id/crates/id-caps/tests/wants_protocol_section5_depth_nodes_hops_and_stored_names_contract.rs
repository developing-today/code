//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`,
//! `### 5.1 Authoring and expression forms`, `### 5.2 Save refusals and evaluation`):
//! - Exact `MAX_LOCK_DEPTH` (12) and `MAX_LOCK_NODES` (128) ceilings with
//!   `lock.too_deep` and `lock.too_many_nodes` refusal codes.
//! - New-name validation (`validate_lock`) vs journal reopen length-only
//!   compatibility (`validate_stored_lock`).
//! - `validate_references` missing-target allowance, `lock.cycle`, and exact
//!   `MAX_INDIRECT_HOPS` (4) ceiling and evaluation behavior.

use std::collections::BTreeMap;
use std::error::Error;

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, LockRef, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_NODES,
    MAX_NAME_BYTES, NoLocks, Verb, evaluate, validate_lock, validate_references,
    validate_stored_lock,
};

#[test]
fn section_5_1_exact_depth_and_node_count_ceilings_and_refusal_codes() -> Result<(), Box<dyn Error>>
{
    // Atom depth is 1; wrapping in (MAX_LOCK_DEPTH - 1) Not layers yields exact depth 12.
    let mut at_depth = LockExpr::Const(true);
    for _ in 1..MAX_LOCK_DEPTH {
        at_depth = LockExpr::Not(Box::new(at_depth));
    }
    assert_eq!(at_depth.depth(), MAX_LOCK_DEPTH);
    validate_lock(&at_depth)?;

    let over_depth = LockExpr::Not(Box::new(at_depth));
    assert_eq!(over_depth.depth(), MAX_LOCK_DEPTH + 1);
    let Err(depth_err) = validate_lock(&over_depth) else {
        return Err("expected depth > MAX_LOCK_DEPTH to fail".into());
    };
    assert_eq!(depth_err.code(), "lock.too_deep");

    // AllOf root (1) + (MAX_LOCK_NODES - 1) leaves = exact MAX_LOCK_NODES (128).
    let at_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(at_nodes.node_count(), MAX_LOCK_NODES);
    validate_lock(&at_nodes)?;

    let over_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(over_nodes.node_count(), MAX_LOCK_NODES + 1);
    let Err(nodes_err) = validate_lock(&over_nodes) else {
        return Err("expected node_count > MAX_LOCK_NODES to fail".into());
    };
    assert_eq!(nodes_err.code(), "lock.too_many_nodes");
    Ok(())
}

#[test]
fn section_5_1_new_name_rules_vs_stored_lock_length_only_compatibility()
-> Result<(), Box<dyn Error>> {
    let max_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);

    // Valid new names up to MAX_NAME_BYTES pass validate_lock.
    validate_lock(&LockExpr::Role(max_name.clone()))?;
    validate_lock(&LockExpr::Tag(max_name.clone()))?;
    validate_lock(&LockExpr::Lock(LockRef {
        domain: max_name,
        verb: Verb::Enter,
    }))?;

    // Empty, surrounding whitespace, control chars, and > MAX_NAME_BYTES fail validate_lock.
    for bad in ["", " member", "member ", "mem\tber", over_name.as_str()] {
        for expr in [
            LockExpr::Role(bad.to_owned()),
            LockExpr::Tag(bad.to_owned()),
            LockExpr::Lock(LockRef {
                domain: bad.to_owned(),
                verb: Verb::Speak,
            }),
        ] {
            let Err(err) = validate_lock(&expr) else {
                return Err(format!("expected {bad:?} to fail validate_lock").into());
            };
            assert_eq!(err.code(), "lock.bad_name");
        }
    }

    // Stored locks tolerate whitespace and control chars for reopen compatibility...
    for legacy in [" member ", "mem\tber"] {
        validate_stored_lock(&LockExpr::Role(legacy.to_owned()))?;
        validate_stored_lock(&LockExpr::Tag(legacy.to_owned()))?;
        validate_stored_lock(&LockExpr::Lock(LockRef {
            domain: legacy.to_owned(),
            verb: Verb::Enter,
        }))?;
    }

    // ...but still reject empty and > MAX_NAME_BYTES.
    for invalid_len in ["", over_name.as_str()] {
        let Err(err) = validate_stored_lock(&LockExpr::Role(invalid_len.to_owned())) else {
            return Err(format!("expected {invalid_len:?} to fail validate_stored_lock").into());
        };
        assert_eq!(err.code(), "lock.bad_name");
    }
    Ok(())
}

#[test]
fn section_5_2_validate_references_missing_cycle_and_exact_hop_limit() -> Result<(), Box<dyn Error>>
{
    let origin = LockRef {
        domain: "d0".to_owned(),
        verb: Verb::Enter,
    };

    // Missing reference is legal to save, evaluates false, and does not block any-of siblings.
    let missing_ref = LockExpr::Lock(LockRef {
        domain: "missing".to_owned(),
        verb: Verb::Enter,
    });
    validate_references(&origin, &missing_ref, &NoLocks)?;
    let facts = AdmissionFacts::default();
    assert!(!evaluate(&missing_ref, &facts, &NoLocks).admitted);
    let fallback_any = LockExpr::AnyOf(vec![missing_ref, LockExpr::Const(true)]);
    assert!(evaluate(&fallback_any, &facts, &NoLocks).admitted);

    // Self-cycle fails with lock.cycle.
    let self_ref = LockExpr::Lock(origin.clone());
    let Err(self_err) = validate_references(&origin, &self_ref, &NoLocks) else {
        return Err("expected self-cycle to fail validate_references".into());
    };
    assert_eq!(self_err.code(), "lock.cycle");

    // Build a chain d0 -> d1 -> d2 -> d3 -> d4 -> Const(true) (exact MAX_INDIRECT_HOPS = 4).
    let mut resolver: BTreeMap<LockRef, LockExpr> = BTreeMap::new();
    for i in 1..MAX_INDIRECT_HOPS {
        resolver.insert(
            LockRef {
                domain: format!("d{i}"),
                verb: Verb::Enter,
            },
            LockExpr::Lock(LockRef {
                domain: format!("d{}", i + 1),
                verb: Verb::Enter,
            }),
        );
    }
    resolver.insert(
        LockRef {
            domain: format!("d{MAX_INDIRECT_HOPS}"),
            verb: Verb::Enter,
        },
        LockExpr::Const(true),
    );
    let root_expr = LockExpr::Lock(LockRef {
        domain: "d1".to_owned(),
        verb: Verb::Enter,
    });
    validate_references(&origin, &root_expr, &resolver)?;
    assert!(evaluate(&root_expr, &facts, &resolver).admitted);

    // Extending by one more hop (5 hops) fails with lock.too_many_hops and evaluates false.
    resolver.insert(
        LockRef {
            domain: format!("d{MAX_INDIRECT_HOPS}"),
            verb: Verb::Enter,
        },
        LockExpr::Lock(LockRef {
            domain: format!("d{}", MAX_INDIRECT_HOPS + 1),
            verb: Verb::Enter,
        }),
    );
    resolver.insert(
        LockRef {
            domain: format!("d{}", MAX_INDIRECT_HOPS + 1),
            verb: Verb::Enter,
        },
        LockExpr::Const(true),
    );
    let Err(hop_err) = validate_references(&origin, &root_expr, &resolver) else {
        return Err("expected chain exceeding MAX_INDIRECT_HOPS to fail".into());
    };
    assert_eq!(hop_err.code(), "lock.too_many_hops");
    assert!(!evaluate(&root_expr, &facts, &resolver).admitted);
    Ok(())
}
