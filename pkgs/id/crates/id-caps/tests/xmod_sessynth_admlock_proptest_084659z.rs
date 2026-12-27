//! Cross-module property tests for `session_synth` and `admission_lock`.
//!
//! Telemetry: model=Gemini (generic), run_utc=2026-12-25T08:46:59Z,
//! run_chicago=2026-12-25T02:46:59-06:00,
//! seed=Gemini|2026-12-25T08:46:59Z|2026-12-25T02:46:59-06:00.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, MAX_LOCK_DOC_BYTES, NoLocks, Verb, decode_key_hex,
    evaluate, parse_lock_doc, scope_by_name, validate_lock,
};
use id_caps::cap_expr::{CapOfferSet, ParamVal};
use id_caps::session_synth::{
    StorageAccessMode, StorageScopeKind, StorageScopePolicy, cli_terminal_platform_declaration,
    intersect_offer_sets, narrow_client_offers,
};
use id_caps::session_synth::platforms::{BuiltinSurface, default_surface_identity};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn to_hex(bytes: &[u8; 32], upper: bool) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        if upper {
            let _ = write!(out, "{b:02X}");
        } else {
            let _ = write!(out, "{b:02x}");
        }
    }
    out
}

fn offer_with(cap: &str, params: BTreeMap<String, ParamVal>) -> CapOfferSet {
    let mut caps = BTreeMap::new();
    caps.insert(cap.to_owned(), params);
    CapOfferSet { caps }
}

fn arb_verb() -> impl Strategy<Value = Verb> {
    (0usize..Verb::ALL.len()).prop_map(|i| Verb::ALL[i])
}

fn arb_hosts() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop_oneof![
            Just("api.example.com".to_owned()),
            Just("cdn.example.org:8443".to_owned()),
            Just("files.example.net".to_owned()),
            Just("metrics.example.io:443".to_owned()),
        ],
        1..=4,
    )
}

fn arb_methods() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(
        prop_oneof![
            Just("GET".to_owned()),
            Just("HEAD".to_owned()),
            Just("POST".to_owned()),
        ],
        1..=3,
    )
}

proptest! {
    #[test]
    fn session_synth_offer_intersection_is_commutative_and_non_widening(
        hosts_a in arb_hosts(),
        hosts_b in arb_hosts(),
        methods_a in arb_methods(),
        methods_b in arb_methods(),
        limit_a in 1u64..10_000,
        limit_b in 1u64..10_000,
    ) {
        // Current contract (session_synth/synth.rs `intersect_http_fetch`):
        // the host-list parameter is named `allow` (there is no `hosts`
        // parameter — unknown parameters fail closed), and an empty
        // `allow` or `methods` intersection fails closed with
        // `ParameterIntersection` instead of producing an empty offer.
        let allow_a: BTreeSet<String> = hosts_a.iter().cloned().collect();
        let allow_b: BTreeSet<String> = hosts_b.iter().cloned().collect();
        let allow_inter: Vec<String> = allow_a.intersection(&allow_b).cloned().collect();
        let methods_a_set: BTreeSet<String> = methods_a.iter().cloned().collect();
        let methods_b_set: BTreeSet<String> = methods_b.iter().cloned().collect();
        let methods_inter: Vec<String> = methods_a_set
            .intersection(&methods_b_set)
            .cloned()
            .collect();

        let mut pa = BTreeMap::new();
        pa.insert("allow".to_owned(), ParamVal::StrList(hosts_a));
        pa.insert("methods".to_owned(), ParamVal::StrList(methods_a));
        pa.insert("max_bytes".to_owned(), ParamVal::Int(limit_a as i64));

        let mut pb = BTreeMap::new();
        pb.insert("allow".to_owned(), ParamVal::StrList(hosts_b));
        pb.insert("methods".to_owned(), ParamVal::StrList(methods_b));
        pb.insert("max_bytes".to_owned(), ParamVal::Int(limit_b as i64));

        let offer_a = offer_with("http.fetch", pa);
        let offer_b = offer_with("http.fetch", pb);

        let policy = StorageScopePolicy::new(StorageScopeKind::PerWorldUser, StorageAccessMode::Ro, None, None);

        // Empty allow/methods intersections fail closed in both directions.
        if allow_inter.is_empty() || methods_inter.is_empty() {
            prop_assert!(intersect_offer_sets(&offer_a, &offer_b, Some(&policy), &PROVIDER_REGISTRY).is_err());
            prop_assert!(intersect_offer_sets(&offer_b, &offer_a, Some(&policy), &PROVIDER_REGISTRY).is_err());
            return Ok(());
        }

        let Ok(ab) = intersect_offer_sets(&offer_a, &offer_b, Some(&policy), &PROVIDER_REGISTRY) else {
            return Err(TestCaseError::fail("intersect_offer_sets(a, b) should succeed"));
        };
        let Ok(ba) = intersect_offer_sets(&offer_b, &offer_a, Some(&policy), &PROVIDER_REGISTRY) else {
            return Err(TestCaseError::fail("intersect_offer_sets(b, a) should succeed"));
        };
        prop_assert_eq!(&ab, &ba);

        // The intersected offer carries exactly the set intersections.
        if let Some(params) = ab.caps.get("http.fetch") {
            prop_assert_eq!(params.get("allow"), Some(&ParamVal::StrList(allow_inter)));
            prop_assert_eq!(params.get("methods"), Some(&ParamVal::StrList(methods_inter)));
        }

        // Idempotence: intersect(ab, ab) == ab.
        let Ok(abab) = intersect_offer_sets(&ab, &ab, Some(&policy), &PROVIDER_REGISTRY) else {
            return Err(TestCaseError::fail("intersect_offer_sets(ab, ab) should succeed"));
        };
        prop_assert_eq!(&abab, &ab);

        // Numeric upper bound never widens beyond min(limit_a, limit_b).
        if let Some(params) = ab.caps.get("http.fetch") {
            if let Some(ParamVal::Int(v)) = params.get("max_bytes") {
                let expected = std::cmp::min(limit_a, limit_b) as i64;
                prop_assert_eq!(*v, expected);
            }
        }

        // CLI platform declaration narrows cleanly with no ceilings.
        let cli_decl = cli_terminal_platform_declaration(default_surface_identity(BuiltinSurface::CliTerminal), 1, 1_700_000_000);
        prop_assert!(narrow_client_offers(&cli_decl, None, &PROVIDER_REGISTRY).is_ok());
    }

    #[test]
    fn admission_lock_verb_key_and_boolean_evaluation_invariants(
        verb in arb_verb(),
        agent in prop::array::uniform32(any::<u8>()),
        other in prop::array::uniform32(any::<u8>()),
        role in "[a-z][a-z0-9_-]{1,12}",
        tag in "[a-z][a-z0-9_-]{1,12}",
        has_role in any::<bool>(),
        has_tag in any::<bool>(),
        upper in any::<bool>(),
    ) {
        // Verb name round-trip and scope lookup.
        prop_assert_eq!(Verb::from_name(verb.name()), Some(verb));
        prop_assert!(scope_by_name("join").is_some());
        prop_assert!(scope_by_name("not-a-real-scope").is_none());

        // Hex key codec round-trip (case-insensitive) and malformed rejection.
        let hex = to_hex(&agent, upper);
        prop_assert_eq!(decode_key_hex(&hex), Some(agent));
        prop_assert_eq!(decode_key_hex(&hex[..62]), None);

        let mut roles = BTreeSet::new();
        if has_role {
            roles.insert(role.clone());
        }
        let mut tags = BTreeSet::new();
        if has_tag {
            tags.insert(tag.clone());
        }
        let facts = AdmissionFacts {
            agent,
            keys: BTreeSet::new(),
            roles,
            tags,
            members: BTreeSet::new(),
            scopes: Some(verb.scope()),
        };

        // Positive & negated role/tag evaluation + De Morgan check.
        let role_expr = LockExpr::Role(role);
        let tag_expr = LockExpr::Tag(tag);
        prop_assert!(validate_lock(&role_expr).is_ok());
        prop_assert!(validate_lock(&tag_expr).is_ok());

        let r_dec = evaluate(&role_expr, &facts, &NoLocks);
        let t_dec = evaluate(&tag_expr, &facts, &NoLocks);
        prop_assert_eq!(r_dec.admitted, has_role);
        prop_assert_eq!(t_dec.admitted, has_tag);

        let conj = LockExpr::AllOf(vec![role_expr.clone(), LockExpr::Not(Box::new(tag_expr.clone()))]);
        prop_assert!(validate_lock(&conj).is_ok());
        prop_assert_eq!(conj.node_count(), 4);
        prop_assert_eq!(evaluate(&conj, &facts, &NoLocks).admitted, has_role && !has_tag);

        // Key match admits agent, rejects distinct other key.
        let key_expr = LockExpr::Key(to_hex(&other, false));
        prop_assert_eq!(evaluate(&key_expr, &facts, &NoLocks).admitted, agent == other);

        // Oversized lock doc is rejected.
        let huge = "a".repeat(MAX_LOCK_DOC_BYTES + 1);
        let parse_res = parse_lock_doc(&huge);
        prop_assert!(matches!(parse_res, Err(LockError::TooLarge)), "expected LockError::TooLarge");
    }
}
