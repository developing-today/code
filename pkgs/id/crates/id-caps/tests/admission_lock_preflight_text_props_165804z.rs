//! Property-based tests for `id_caps::admission_lock` and `id_caps::preflight_text`.
//!
//! Producer run: 2026-12-30T16:58:04Z (2026-12-30T10:58:04-06:00)
//! Seed: Gemini|2026-12-30T16:58:04Z|2026-12-30T10:58:04-06:00
//! Refs #4403, Refs #25105

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES,
    MAX_LOCK_NODES, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex, evaluate, parse_lock_doc,
    scope_by_name, validate_lock, validate_references, validate_stored_lock,
};
use id_caps::preflight::{Disagreement, DisagreementKind, PreflightReport, Side};
use id_caps::preflight_text::render_compatibility;
use proptest::prelude::*;

fn hex_encode(bytes: &[u8; 32], upper: bool) -> String {
    let mut out = String::with_capacity(64);
    let alphabet: &[u8; 16] = if upper {
        b"0123456789ABCDEF"
    } else {
        b"0123456789abcdef"
    };
    for &b in bytes {
        out.push(char::from(alphabet[(b >> 4) as usize]));
        out.push(char::from(alphabet[(b & 0x0f) as usize]));
    }
    out
}

fn valid_ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}"
}

proptest! {
    #[test]
    fn verb_name_and_scope_roundtrip(idx in 0usize..5usize) {
        let verb = Verb::ALL[idx];
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert!(!verb.scope().is_empty());
    }

    #[test]
    fn decode_key_hex_roundtrip_case_insensitive(bytes in prop::array::uniform32(any::<u8>()), upper in any::<bool>()) {
        let encoded = hex_encode(&bytes, upper);
        prop_assert_eq!(decode_key_hex(&encoded), Some(bytes));
    }

    #[test]
    fn decode_key_hex_rejects_wrong_length(s in "[0-9a-f]{0,63}|[0-9a-f]{65,96}") {
        prop_assert_eq!(decode_key_hex(&s), None);
    }

    #[test]
    fn validate_lock_enforces_name_bounds_and_rejects_negated_presented_facts(
        good_name in valid_ident_strategy(),
        pad_len in 1usize..16usize,
    ) {
        let role_ok = LockExpr::Role(good_name.clone());
        prop_assert!(validate_lock(&role_ok).is_ok());
        prop_assert!(validate_stored_lock(&role_ok).is_ok());

        let too_long = "a".repeat(MAX_NAME_BYTES + pad_len);
        prop_assert_eq!(validate_lock(&LockExpr::Role(too_long)), Err(LockError::BadName));
        prop_assert_eq!(validate_lock(&LockExpr::Tag(String::new())), Err(LockError::BadName));
        prop_assert_eq!(
            validate_lock(&LockExpr::Tag(format!(" {good_name}"))),
            Err(LockError::BadName)
        );

        let negated_scope = LockExpr::Not(Box::new(LockExpr::Scope(String::from("join"))));
        prop_assert_eq!(validate_lock(&negated_scope), Err(LockError::NegatedPresentedFact));

        let negated_lock = LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
            domain: String::from("world"),
            verb: Verb::Enter,
        })));
        prop_assert_eq!(validate_lock(&negated_lock), Err(LockError::NegatedPresentedFact));
    }

    #[test]
    fn validate_lock_enforces_depth_and_node_bounds(extra_depth in 1usize..4usize) {
        let mut expr = LockExpr::Const(true);
        for _ in 0..(MAX_LOCK_DEPTH + extra_depth) {
            expr = LockExpr::AllOf(vec![expr]);
        }
        prop_assert!(expr.depth() > MAX_LOCK_DEPTH);
        prop_assert_eq!(validate_lock(&expr), Err(LockError::TooDeep));

        let many = LockExpr::AnyOf(vec![LockExpr::Const(false); MAX_LOCK_NODES + 1]);
        prop_assert!(many.node_count() > MAX_LOCK_NODES);
        prop_assert_eq!(validate_lock(&many), Err(LockError::TooManyNodes));
    }

    #[test]
    fn evaluate_boolean_combinators_and_key_matching(
        agent in prop::array::uniform32(any::<u8>()),
        other in prop::array::uniform32(any::<u8>()),
        role in valid_ident_strategy(),
        has_role in any::<bool>(),
    ) {
        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert(role.clone());
        }
        let facts = AdmissionFacts {
            agent,
            keys: BTreeSet::new(),
            roles,
            tags: BTreeSet::new(),
            members: BTreeSet::new(),
            scopes: scope_by_name("join"),
        };

        prop_assert!(evaluate(&LockExpr::AllOf(Vec::new()), &facts, &NoLocks).admitted);
        prop_assert!(!evaluate(&LockExpr::AnyOf(Vec::new()), &facts, &NoLocks).admitted);

        let agent_key_expr = LockExpr::Key(hex_encode(&agent, false));
        prop_assert!(evaluate(&agent_key_expr, &facts, &NoLocks).admitted);

        let other_key_expr = LockExpr::Key(hex_encode(&other, false));
        prop_assert_eq!(
            evaluate(&other_key_expr, &facts, &NoLocks).admitted,
            agent == other
        );

        let role_expr = LockExpr::Role(role);
        let role_decision = evaluate(&role_expr, &facts, &NoLocks).admitted;
        prop_assert_eq!(role_decision, has_role);
        prop_assert_eq!(
            evaluate(&LockExpr::Not(Box::new(role_expr)), &facts, &NoLocks).admitted,
            !has_role
        );
    }

    #[test]
    fn parse_lock_doc_rejects_oversized_and_accepts_valid_role(role in valid_ident_strategy()) {
        let toml_doc = format!("[lock.enter]\nrole = \"{role}\"\n");
        let parsed = parse_lock_doc(&toml_doc);
        prop_assert!(parsed.is_ok());
        if let Ok(locks) = parsed {
            prop_assert_eq!(locks.get(&Verb::Enter), Some(&LockExpr::Role(role)));
        }

        let oversized = "#".repeat(MAX_LOCK_DOC_BYTES + 1);
        prop_assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
    }

    #[test]
    fn validate_references_detects_direct_self_cycle(domain in valid_ident_strategy()) {
        let at = LockRef {
            domain: domain.clone(),
            verb: Verb::Enter,
        };
        let self_lock = LockExpr::Lock(at.clone());
        let mut map = BTreeMap::new();
        map.insert(at.clone(), self_lock.clone());
        let res = validate_references(&at, &self_lock, &map);
        prop_assert_eq!(res, Err(LockError::Cycle(at)));
    }

    #[test]
    fn render_compatibility_bounds_lines_and_escapes_control_chars(
        raw_subject in "[a-zA-Z0-9._\n\r\t]{1,120}",
        count in 1usize..150usize,
    ) {
        let mut disagreements = Vec::with_capacity(count);
        for i in 0..count {
            disagreements.push(Disagreement {
                subject: format!("{raw_subject}_{i}"),
                is_component: false,
                kind: if i % 2 == 0 {
                    DisagreementKind::DeclaredNotScanned
                } else {
                    DisagreementKind::NotOffered
                },
                present_on: if i % 2 == 0 { None } else { Some(Side::Declared) },
            });
        }
        let report = PreflightReport {
            disagreements,
            disclosures: Vec::new(),
        };
        let rendered = render_compatibility(&report);
        let rendered_again = render_compatibility(&report);
        prop_assert_eq!(&rendered, &rendered_again);

        let lines: Vec<&str> = rendered.lines().collect();
        // Header + at most MAX_LINES (128) + optional omission footer.
        prop_assert!(lines.len() <= 130);
        if count > 128 {
            prop_assert!(rendered.contains("Additional details omitted."));
        }
        // Raw newlines/CRs inside subject must be escaped, never creating unprefixed lines.
        for line in lines.iter().skip(1) {
            prop_assert!(line.trim_start().starts_with("- "));
        }
    }
}
