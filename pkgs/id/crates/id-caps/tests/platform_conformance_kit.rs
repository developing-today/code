//! Integration tests and property-based algebraic proofs for M3 Phase 4
//! `id-caps` contracts: `cap_expr`, `specialization`, `PurityLevel` +
//! `WorldPurityVector`, and `conformance_kit`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use id_caps::app_level::{AppLevel, InputClass};
use id_caps::cap_agreement::{
    ApprovalDecision, InspectionError, SessionCapInspection, SessionCapabilityAgreement,
    SilentNarrowingPolicy, evaluate_approval_policy, remediate_shortfall,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, EvalOutcome,
    MAX_EXPR_DEPTH, MAX_EXPR_NODES, OptionalClause, ParamVal, ShortfallNode, ShortfallReason,
    evaluate_requirements, parse_requirements_toml, validate_requirements_doc,
};
use id_caps::ceiling_audit::{
    CeilingAuditFinding, audit_declared_purity, audit_default_registry_with_purity_ceiling,
};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, EmbedBreach, ISOLATION_BOUNDARY_VIOLATION,
    PinnedPurityEnvelope, PurityRegression, SlotBadgeKind, SlotCompositionSpec,
    check_cross_boundary_call, evaluate_dual_vector, evaluate_purity_regression_gate,
    evaluate_workspace_purity,
};
use id_caps::conformance_kit::{ConformanceSuite, run_core_conformance_kit};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS, gemini_platform_declaration,
    roc_world_platform_declaration,
};
use id_caps::preflight::{ScannedSide, negotiate_preflight, preflight_with_expr};
use id_caps::specialization::{
    DivergenceSeverity, ParityDriftFinding, ParityDriftSeverity, PlatformParitySnapshot,
    detect_parity_drift, detect_upgrade_parity_drift, evaluate_specializations,
    parse_specializations_toml, validate_specializations,
};
use id_caps::world_caps::{
    CLIENT_CATALOG_ENTRIES, PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityLevel,
    min_purity_level_for_known_provider,
};
use proptest::prelude::*;

fn notes_wall_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("examples")
        .join("tutorials")
        .join("notes-wall")
}

const fn eval_ctx<'a>(
    host: &'a CapOfferSet,
    client: &'a CapOfferSet,
    denied: &'a BTreeSet<String>,
) -> EvalContext<'a> {
    EvalContext {
        registry: &PROVIDER_REGISTRY,
        host_ceiling: host,
        client_offers: client,
        user_denied: denied,
        release_digest: "sha256:integration-test-release",
    }
}

// ---------------------------------------------------------------------------
// 1. Live notes-wall/specializations.toml + app.toml 8-platform verification
// ---------------------------------------------------------------------------

#[test]
fn notes_wall_specializations_matches_verify_specializations_across_all_8_platforms() {
    let dir = notes_wall_dir();
    let app_toml = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    let spec_toml = std::fs::read_to_string(dir.join("specializations.toml")).unwrap();

    let app_doc: toml::Table = toml::from_str(&app_toml).unwrap();
    assert!(
        !app_doc.contains_key("specializations"),
        "app.toml must not carry [specializations] yet"
    );
    let supported_list = app_doc
        .get("platforms")
        .and_then(|v| v.get("supported"))
        .and_then(|v| v.as_array())
        .unwrap();
    let supported: BTreeSet<String> = supported_list
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(supported.len(), 8);

    let manifest = parse_specializations_toml(&spec_toml).unwrap();
    validate_specializations(&manifest, Some(&supported), &PROVIDER_REGISTRY).unwrap();

    let offered_with_fs = BTreeSet::from(["fs.sandbox.write".to_owned()]);
    let empty_offered = BTreeSet::new();

    for platform in &supported {
        let offered = if platform == "roc-world" {
            &offered_with_fs
        } else {
            &empty_offered
        };
        let pf = evaluate_specializations(&manifest, platform, offered);
        assert_eq!(pf.highest_divergence, DivergenceSeverity::FeatureExtended);
        assert!(!pf.requires_blocking_interstitial);
        assert!(pf.identical_core_rules);
        assert!(pf.passes());

        if platform == "roc-world" {
            assert_eq!(pf.active_here.len(), 1);
            assert_eq!(pf.active_here[0].id, "local-export-folder");
            assert_eq!(pf.other_platforms.len(), 0);
            // Without fs.sandbox.write offered, roc-world reports the missing capability.
            let pf_missing = evaluate_specializations(&manifest, platform, &empty_offered);
            assert!(!pf_missing.passes());
            assert!(pf_missing.missing_capabilities.contains("fs.sandbox.write"));
        } else {
            assert_eq!(pf.active_here.len(), 0);
            assert_eq!(pf.other_platforms.len(), 1);
            assert_eq!(pf.other_platforms[0].id, "local-export-folder");
            assert_eq!(pf.other_platforms[0].platform, "roc-world");
        }
    }
}

// ---------------------------------------------------------------------------
// 2. 12+ C4 CapExpr fixtures + preflight_with_expr bridge
// ---------------------------------------------------------------------------

#[test]
fn c4_cap_expr_fixture_corpus_12_plus_cases() {
    let denied = BTreeSet::new();

    // Fixture 1: Pure app AllOf([])
    let empty_offers = CapOfferSet::new();
    let ctx_empty = eval_ctx(&empty_offers, &empty_offers, &denied);
    let pure_doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![]),
        optional: vec![],
    };
    assert!(evaluate_requirements(&pure_doc, &ctx_empty).is_satisfied());

    // Fixture 2: AllOf compatible http.fetch allowlist union merge
    let http_offers = CapOfferSet::new()
        .with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(vec!["a.example".to_owned(), "b.example".to_owned()]),
        )
        .with_param(
            "http.fetch",
            "methods",
            ParamVal::StrList(vec!["GET".to_owned(), "POST".to_owned()]),
        )
        .with_param("http.fetch", "max_bytes", ParamVal::Int(65_536));
    let ctx_http = eval_ctx(&http_offers, &http_offers, &denied);
    let doc_merge = parse_requirements_toml(
        r#"
[capabilities.requirements]
schema_version = 1
required = { op = "all_of", items = [
    { cap = "http.fetch", params = { allow = ["A.EXAMPLE."], methods = ["GET"], max_bytes = 4096 } },
    { cap = "http.fetch", params = { allow = ["b.example"], methods = ["POST"], max_bytes = 8192 } }
]}
"#,
    )
    .unwrap();
    match evaluate_requirements(&doc_merge, &ctx_http) {
        EvalOutcome::Satisfied { granted, .. } => {
            let grant = &granted["http.fetch"];
            assert_eq!(
                grant.params.get("allow"),
                Some(&ParamVal::StrList(vec![
                    "a.example".to_owned(),
                    "b.example".to_owned()
                ]))
            );
            assert_eq!(
                grant.params.get("methods"),
                Some(&ParamVal::StrList(vec![
                    "GET".to_owned(),
                    "POST".to_owned()
                ]))
            );
            assert_eq!(grant.params.get("max_bytes"), Some(&ParamVal::Int(8192)));
        }
        EvalOutcome::Unsatisfied { shortfall } => panic!("expected merge success: {shortfall:?}"),
    }

    // Fixture 3: AllOf incompatible fs scope merge -> IncompatibleMerge
    let fs_offers = CapOfferSet::new()
        .with_param(
            "fs.sandbox.write",
            "scope",
            ParamVal::Str("per-user".to_owned()),
        )
        .with_param("fs.sandbox.write", "mode", ParamVal::Str("rw".to_owned()));
    let ctx_fs = eval_ctx(&fs_offers, &fs_offers, &denied);
    let doc_fs_conflict = parse_requirements_toml(
        r#"
schema_version = 1
required = { op = "all_of", items = [
    { cap = "fs.sandbox.write", params = { scope = "per-world-user" } },
    { cap = "fs.sandbox.write", params = { scope = "per-world" } }
]}
"#,
    )
    .unwrap();
    assert!(matches!(
        evaluate_requirements(&doc_fs_conflict, &ctx_fs),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::AllOfFailed { .. }
        }
    ));

    // Fixture 4: AnyOf lowest-disclosure-risk tie-break
    let multi_offers =
        CapOfferSet::from_names(["http.fetch", "layout.inspect.page", "Screen", "Ui"]);
    let ctx_multi = eval_ctx(&multi_offers, &multi_offers, &denied);
    let doc_any = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![
            CapExpr::atom("http.fetch"),
            CapExpr::atom("layout.inspect.page"),
            CapExpr::atom("Screen"),
        ]),
        optional: vec![],
    };
    match evaluate_requirements(&doc_any, &ctx_multi) {
        EvalOutcome::Satisfied { granted, .. } => assert!(granted.contains_key("Screen")),
        EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected: {shortfall:?}"),
    }

    // Fixture 5: AnyOf equal-risk tie-break by AST branch_index
    let doc_any_tie = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AnyOf(vec![CapExpr::atom("Ui"), CapExpr::atom("Screen")]),
        optional: vec![],
    };
    match evaluate_requirements(&doc_any_tie, &ctx_multi) {
        EvalOutcome::Satisfied { granted, .. } => assert!(granted.contains_key("Ui")),
        EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected: {shortfall:?}"),
    }

    // Fixture 6: Prefer falls back when first branch fails
    let pref_offers = CapOfferSet::from_names(["Term"]);
    let ctx_pref = eval_ctx(&pref_offers, &pref_offers, &denied);
    let doc_pref = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::Prefer(vec![CapExpr::atom("http.fetch"), CapExpr::atom("Term")]),
        optional: vec![],
    };
    match evaluate_requirements(&doc_pref, &ctx_pref) {
        EvalOutcome::Satisfied { granted, .. } => assert!(granted.contains_key("Term")),
        EvalOutcome::Unsatisfied { shortfall } => panic!("unexpected: {shortfall:?}"),
    }

    // Fixture 7: http.fetch narrowing vs widening (method & max_bytes)
    let doc_http_over = parse_requirements_toml(
        r#"
schema_version = 1
required = { cap = "http.fetch", params = { allow = ["a.example"], max_bytes = 999999 } }
"#,
    )
    .unwrap();
    assert!(matches!(
        evaluate_requirements(&doc_http_over, &ctx_http),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::ParamNarrowingViolation,
                ..
            }
        }
    ));

    // Fixture 8: time.tick interval direction & max_timers
    let tick_offers = CapOfferSet::new()
        .with_param("time.tick", "min_interval_ms", ParamVal::Int(100))
        .with_param("time.tick", "max_timers", ParamVal::Int(4));
    let ctx_tick = eval_ctx(&tick_offers, &tick_offers, &denied);
    let doc_tick_ok = parse_requirements_toml(
        r#"
schema_version = 1
required = { cap = "time.tick", params = { min_interval_ms = 250, max_timers = 2 } }
"#,
    )
    .unwrap();
    assert!(evaluate_requirements(&doc_tick_ok, &ctx_tick).is_satisfied());
    let doc_tick_bad = parse_requirements_toml(
        r#"
schema_version = 1
required = { cap = "time.tick", params = { min_interval_ms = 50, max_timers = 2 } }
"#,
    )
    .unwrap();
    assert!(!evaluate_requirements(&doc_tick_bad, &ctx_tick).is_satisfied());

    // Fixture 9: fs.sandbox.read refuses mode = "rw", fs.sandbox.write allows narrowing per-world-user <= per-user
    let fs_read_offers = CapOfferSet::from_names(["fs.sandbox.read"]);
    let ctx_fs_read = eval_ctx(&fs_read_offers, &fs_read_offers, &denied);
    let doc_rw_on_read = parse_requirements_toml(
        r#"
schema_version = 1
required = { cap = "fs.sandbox.read", params = { mode = "rw" } }
"#,
    )
    .unwrap();
    assert!(!evaluate_requirements(&doc_rw_on_read, &ctx_fs_read).is_satisfied());

    let doc_fs_narrow = parse_requirements_toml(
        r#"
schema_version = 1
required = { cap = "fs.sandbox.write", params = { scope = "per-world-user", mode = "ro" } }
"#,
    )
    .unwrap();
    assert!(evaluate_requirements(&doc_fs_narrow, &ctx_fs).is_satisfied());

    // Fixture 10: kv.* / blob.* bounds narrowing vs widening
    let kv_offers = CapOfferSet::new()
        .with_param("kv.set", "max_bytes", ParamVal::Int(16_384))
        .with_param("kv.set", "max_keys", ParamVal::Int(128))
        .with_param("blob.put", "max_item_bytes", ParamVal::Int(4096));
    let ctx_kv = eval_ctx(&kv_offers, &kv_offers, &denied);
    let doc_kv_ok = parse_requirements_toml(
        r#"
schema_version = 1
required = { op = "all_of", items = [
    { cap = "kv.set", params = { max_bytes = 8192, max_keys = 64 } },
    { cap = "blob.put", params = { max_item_bytes = 2048 } }
]}
"#,
    )
    .unwrap();
    assert!(evaluate_requirements(&doc_kv_ok, &ctx_kv).is_satisfied());
    let doc_kv_over = parse_requirements_toml(
        r#"
schema_version = 1
required = { cap = "kv.set", params = { max_keys = 500 } }
"#,
    )
    .unwrap();
    assert!(!evaluate_requirements(&doc_kv_over, &ctx_kv).is_satisfied());

    // Fixture 11: Optional clause graceful degradation
    let doc_opt = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom("Screen"),
        optional: vec![OptionalClause {
            id: "push-notify".to_owned(),
            expr: CapExpr::atom("notify"),
            degrade_note: Some("Notifications unavailable; using inline status.".to_owned()),
        }],
    };
    let screen_only = CapOfferSet::from_names(["Screen"]);
    let ctx_screen = eval_ctx(&screen_only, &screen_only, &denied);
    let opt_out = evaluate_requirements(&doc_opt, &ctx_screen);
    assert!(opt_out.is_satisfied());
    assert!(opt_out.is_degraded());

    // Fixture 12: Deterministic client/server agreement_digest + preflight_with_expr checks
    let out_client = evaluate_requirements(&doc_opt, &ctx_screen);
    let out_host = evaluate_requirements(&doc_opt, &ctx_screen);
    assert_eq!(
        out_client.agreement_digest_hex(),
        out_host.agreement_digest_hex()
    );

    let clean_scan = ScannedSide {
        capabilities: BTreeSet::from(["Screen".to_owned()]),
        certified: true,
    };
    assert!(preflight_with_expr(&doc_opt, &clean_scan, &ctx_screen).passes());

    let undeclared_scan = ScannedSide {
        capabilities: ["Screen".to_owned(), "kv.get".to_owned()]
            .into_iter()
            .collect(),
        certified: true,
    };
    let rep_undec = preflight_with_expr(&doc_opt, &undeclared_scan, &ctx_screen);
    assert!(!rep_undec.passes());
    assert!(rep_undec.scanned_exceeds_declared.contains("kv.get"));

    let ungranted_opt_scan = ScannedSide {
        capabilities: ["Screen".to_owned(), "notify".to_owned()]
            .into_iter()
            .collect(),
        certified: true,
    };
    let rep_ungranted = preflight_with_expr(&doc_opt, &ungranted_opt_scan, &ctx_screen);
    assert!(!rep_ungranted.passes());
    assert!(rep_ungranted.scanned_not_granted.contains("notify"));
}

// ---------------------------------------------------------------------------
// 3. C1 Negative Security Probes
// ---------------------------------------------------------------------------

#[test]
fn c1_negative_security_probes_fail_closed() {
    let all = CapOfferSet::from_names(["*", "<unknown>", "RegistryProbe", "Screen", "http.fetch"]);
    let denied = BTreeSet::new();
    let ctx = eval_ctx(&all, &all, &denied);

    // Wildcard, <unknown>, RegistryProbe, unknown param, wrong param type
    for cap in ["*", "<unknown>", "RegistryProbe", "evil.backdoor"] {
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom(cap),
            optional: vec![],
        };
        assert!(matches!(
            evaluate_requirements(&doc, &ctx),
            EvalOutcome::Unsatisfied {
                shortfall: ShortfallNode::Atom {
                    reason: ShortfallReason::UnknownCapability,
                    ..
                }
            }
        ));
    }

    let mut bad_param = BTreeMap::new();
    bad_param.insert("secret_override".to_owned(), ParamVal::Bool(true));
    let doc_unknown_param = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params("Screen", bad_param),
        optional: vec![],
    };
    assert!(matches!(
        evaluate_requirements(&doc_unknown_param, &ctx),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::UnknownParameter,
                ..
            }
        }
    ));

    let mut bad_type = BTreeMap::new();
    bad_type.insert(
        "max_bytes".to_owned(),
        ParamVal::Str("unlimited".to_owned()),
    );
    let doc_bad_type = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::atom_with_params("http.fetch", bad_type),
        optional: vec![],
    };
    assert!(matches!(
        evaluate_requirements(&doc_bad_type, &ctx),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::InvalidParameterType,
                ..
            }
        }
    ));

    // Embed isolation boundary refusal
    let err =
        check_cross_boundary_call(CompositionMode::Embed, "host", "slot", "kv.set").unwrap_err();
    assert_eq!(err.code, ISOLATION_BOUNDARY_VIOLATION);

    // Depth & node bounds fail closed even if constructed programmatically
    let mut deep = CapExpr::atom("Screen");
    for _ in 0..MAX_EXPR_DEPTH {
        deep = CapExpr::AllOf(vec![deep]);
    }
    let deep_doc = CapRequirementsDoc {
        schema_version: 1,
        required: deep,
        optional: vec![],
    };
    assert!(validate_requirements_doc(&deep_doc).is_err());
    assert!(matches!(
        evaluate_requirements(&deep_doc, &ctx),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::DepthLimitExceeded,
                ..
            }
        }
    ));

    let big_doc = CapRequirementsDoc {
        schema_version: 1,
        required: CapExpr::AllOf(
            (0..=MAX_EXPR_NODES)
                .map(|_| CapExpr::atom("Screen"))
                .collect(),
        ),
        optional: vec![],
    };
    assert!(matches!(
        evaluate_requirements(&big_doc, &ctx),
        EvalOutcome::Unsatisfied {
            shortfall: ShortfallNode::Atom {
                reason: ShortfallReason::NodeLimitExceeded,
                ..
            }
        }
    ));
}

// ---------------------------------------------------------------------------
// 4. PurityLevel provider bijection and dual-vector breaches
// ---------------------------------------------------------------------------

#[test]
fn purity_level_provider_bijection_and_fail_closed_probe() {
    let mut counts: BTreeMap<PurityLevel, usize> = BTreeMap::new();
    let mut names = BTreeSet::new();
    let mut unscoped = BTreeSet::new();

    // Iterate PRODUCTION_CATALOG_ENTRIES + CLIENT_CATALOG_ENTRIES (excluding
    // feature-gated RegistryProbe, which is tested separately below).
    for entry in PRODUCTION_CATALOG_ENTRIES
        .iter()
        .chain(CLIENT_CATALOG_ENTRIES.iter())
    {
        assert!(
            names.insert(entry.name),
            "duplicate provider {}",
            entry.name
        );
        let level = entry.min_purity_level();
        if level == PurityLevel::UnscopedImpure {
            unscoped.insert(entry.name);
        }
        assert_eq!(
            level,
            min_purity_level_for_known_provider(entry.name),
            "mismatch for {}",
            entry.name
        );
        assert_eq!(
            level,
            PROVIDER_REGISTRY.min_purity_level_for_name(entry.name),
            "registry mismatch for {}",
            entry.name
        );
        *counts.entry(level).or_default() += 1;
    }

    assert_eq!(names.len(), 112);
    assert_eq!(counts.get(&PurityLevel::L1Pure).copied().unwrap_or(0), 14);
    assert_eq!(
        counts
            .get(&PurityLevel::L2ReproducibleWithDeps)
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        counts
            .get(&PurityLevel::L3JournalPure)
            .copied()
            .unwrap_or(0),
        36
    );
    assert_eq!(
        counts
            .get(&PurityLevel::L4GraphContained)
            .copied()
            .unwrap_or(0),
        40
    );
    assert_eq!(
        counts
            .get(&PurityLevel::L5FetchImpure)
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        counts
            .get(&PurityLevel::L6GathererPipeline)
            .copied()
            .unwrap_or(0),
        0
    );
    // A count alone would miss a newly registered provider falling through
    // the default arm while an existing network provider gained a lower tier.
    assert_eq!(
        unscoped,
        BTreeSet::from([
            "AudioOut",
            "audio.beep",
            "audio.pcm",
            "audio.tone",
            "client.file.read",
            "client.notify",
            "exec.python",
            "http.request",
            "loc.position",
            "loc.watch",
            "net.close",
            "net.connect",
            "net.send",
            "netplay.rollback",
            "speech.capture",
            "speech.synthesize",
            "speech.transcribe",
            "terminal.direct",
            "ws.close",
            "ws.connect",
            "ws.send",
        ])
    );

    // RegistryProbe, *, <unknown>, and arbitrary unknown names MUST fail closed.
    for fail_closed_name in ["RegistryProbe", "*", "<unknown>", "nonexistent.cap"] {
        assert_eq!(
            min_purity_level_for_known_provider(fail_closed_name),
            PurityLevel::UnscopedImpure
        );
        assert_eq!(
            PROVIDER_REGISTRY.min_purity_level_for_name(fail_closed_name),
            PurityLevel::UnscopedImpure
        );
    }

    // Wire serialization round-trip for all 7 levels.
    for level in [
        PurityLevel::L1Pure,
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ] {
        let json = serde_json::to_string(&level).unwrap();
        assert_eq!(json, format!("\"{}\"", level.wire_name()));
        let decoded: PurityLevel = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, level);
        assert_eq!(PurityLevel::from_wire_name(level.wire_name()), Some(level));
    }

    // AppLevel projection bridge.
    assert_eq!(
        PurityLevel::from_app_level(&AppLevel::pure()),
        PurityLevel::L1Pure
    );
    let mut uncertified = AppLevel::pure();
    uncertified.certified = false;
    assert_eq!(
        PurityLevel::from_app_level(&uncertified),
        PurityLevel::UnscopedImpure
    );
    let mut phase = AppLevel::pure();
    phase.classes.insert(InputClass::PhaseRecords);
    assert_eq!(
        PurityLevel::from_app_level(&phase),
        PurityLevel::L6GathererPipeline
    );
}

#[test]
fn dual_vector_embed_breach_b1_b2_b3_rules() {
    let pure_layout = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &["Screen".to_owned(), "layout.self".to_owned()]
            .into_iter()
            .collect(),
    );
    let fetch_child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["http.fetch".to_owned()]),
    );

    // Clean Embed: (L1Pure, L5FetchImpure), zero breaches
    let clean = evaluate_dual_vector(
        CompositionMode::Embed,
        &pure_layout,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert_eq!(clean.self_level, PurityLevel::L1Pure);
    assert_eq!(clean.envelope_level, PurityLevel::L5FetchImpure);
    assert_eq!(clean.breaches.len(), 0);
    assert!(!clean.escalated_to_integrate);

    // B1 implicit clipboard channel: escalates to Integrate
    let clip_parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["clipboard.read".to_owned()]),
    );
    let clip_child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &["clipboard.write".to_owned(), "http.fetch".to_owned()]
            .into_iter()
            .collect(),
    );
    let b1 = evaluate_dual_vector(
        CompositionMode::Embed,
        &clip_parent,
        &clip_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert!(b1.escalated_to_integrate);
    assert_eq!(b1.self_level, PurityLevel::L5FetchImpure);
    assert_eq!(b1.envelope_level, PurityLevel::L5FetchImpure);
    assert!(b1.breaches.contains(&EmbedBreach::SharedWritableChannel {
        channel: "clipboard".to_owned()
    }));

    // B2 layout introspection only: self_level >= L4GraphContained, not escalated to L5
    let b2_parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["layout.inspect.page".to_owned()]),
    );
    let b2 = evaluate_dual_vector(
        CompositionMode::Embed,
        &b2_parent,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert!(!b2.escalated_to_integrate);
    assert_eq!(b2.self_level, PurityLevel::L4GraphContained);
    assert_eq!(b2.envelope_level, PurityLevel::L5FetchImpure);
    assert!(
        b2.breaches
            .iter()
            .any(|b| matches!(b, EmbedBreach::LayoutIntrospectionEscalation { .. }))
    );

    // B3 cross-slot bridge: escalates to Integrate (self_level == L5FetchImpure)
    let b3_parent =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::from(["ipc.call".to_owned()]));
    let b3 = evaluate_dual_vector(
        CompositionMode::Embed,
        &b3_parent,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert!(b3.escalated_to_integrate);
    assert_eq!(b3.self_level, PurityLevel::L5FetchImpure);
    assert_eq!(b3.envelope_level, PurityLevel::L5FetchImpure);
    assert!(
        b3.breaches
            .iter()
            .any(|b| matches!(b, EmbedBreach::CrossSlotPayloadProxy { .. }))
    );
}

// ---------------------------------------------------------------------------
// 5. PlatformDeclaration Matrix (gemini, roc-world, tiny-notes, terminal-http-scoped)
// ---------------------------------------------------------------------------

#[test]
fn platform_declaration_matrix_all_pass_conformance_kit() {
    let id = ProviderIdentity([42u8; 32]);
    let tiny_notes = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "tiny-notes".to_owned(),
        identity: id,
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["semantic-renderer".to_owned()],
        offered_capabilities: vec!["Ui".to_owned(), "Line".to_owned(), "kv.get".to_owned()],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    };
    let terminal_http_scoped = PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "terminal-http-scoped".to_owned(),
        identity: id,
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 1_700_000_000,
        expires_at: None,
        components: vec!["pty-host".to_owned(), "scoped-http-proxy".to_owned()],
        offered_capabilities: vec![
            "Screen".to_owned(),
            "Key".to_owned(),
            "Term".to_owned(),
            "time.tick".to_owned(),
            "http.fetch".to_owned(),
        ],
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    };

    let matrix = [
        gemini_platform_declaration(id, 1, 1_700_000_000),
        roc_world_platform_declaration(id, 1, 1_700_000_000),
        tiny_notes,
        terminal_http_scoped,
    ];

    for decl in &matrix {
        let report = run_core_conformance_kit(decl, &PROVIDER_REGISTRY);
        assert!(
            report.all_passed(),
            "platform `{}` failed conformance: {:?}",
            decl.platform,
            report
                .results
                .iter()
                .filter(|r| !r.passed)
                .collect::<Vec<_>>()
        );
        assert_ne!(
            report.by_suite(ConformanceSuite::DeclarationMatrix).len(),
            0
        );
        assert_ne!(
            report.by_suite(ConformanceSuite::C1CapabilityHonesty).len(),
            0
        );
        assert_ne!(
            report
                .by_suite(ConformanceSuite::C3SpecializationHonesty)
                .len(),
            0
        );
        assert_ne!(
            report
                .by_suite(ConformanceSuite::C4PreflightExpressionOracle)
                .len(),
            0
        );
    }
}

// ---------------------------------------------------------------------------
// 6. Proptest Algebraic Laws (PurityLevel, WorldPurityVector, CapExpr Monotonicity)
// ---------------------------------------------------------------------------

fn arb_purity_level() -> impl Strategy<Value = PurityLevel> {
    prop_oneof![
        Just(PurityLevel::L1Pure),
        Just(PurityLevel::L2ReproducibleWithDeps),
        Just(PurityLevel::L3JournalPure),
        Just(PurityLevel::L4GraphContained),
        Just(PurityLevel::L5FetchImpure),
        Just(PurityLevel::L6GathererPipeline),
        Just(PurityLevel::UnscopedImpure),
    ]
}

fn arb_cap_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let sample = vec![
        "Screen",
        "layout.self",
        "time.now",
        "kv.get",
        "http.fetch",
        "loc.position",
        "clipboard.read",
        "clipboard.write",
        "layout.inspect.page",
        "ipc.call",
    ];
    proptest::collection::vec(proptest::sample::select(sample), 0..=5)
        .prop_map(|v| v.into_iter().map(ToOwned::to_owned).collect())
}

proptest! {
    #[test]
    fn purity_level_join_satisfies_bounded_semilattice_laws(
        a in arb_purity_level(),
        b in arb_purity_level(),
        c in arb_purity_level(),
    ) {
        prop_assert_eq!(a.join(b), b.join(a));
        prop_assert_eq!(a.join(b).join(c), a.join(b.join(c)));
        prop_assert_eq!(a.join(a), a);
        prop_assert_eq!(a.join(PurityLevel::L1Pure), a);
        prop_assert_eq!(a.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);
    }

    #[test]
    fn world_purity_vector_preserves_self_le_envelope_and_integrate_symmetry(
        parent_caps in arb_cap_subset(),
        child_caps in arb_cap_subset(),
        has_shared_chan in any::<bool>(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_caps);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_caps);
        let channels: BTreeSet<String> = if has_shared_chan {
            BTreeSet::from(["shared-kv".to_owned()])
        } else {
            BTreeSet::new()
        };

        let embed_v = evaluate_dual_vector(
            CompositionMode::Embed,
            &parent,
            &child,
            &channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(embed_v.self_level <= embed_v.envelope_level);

        let int_ab = evaluate_dual_vector(
            CompositionMode::Integrate,
            &parent,
            &child,
            &channels,
            &PROVIDER_REGISTRY,
        );
        let int_ba = evaluate_dual_vector(
            CompositionMode::Integrate,
            &child,
            &parent,
            &channels,
            &PROVIDER_REGISTRY,
        );
        prop_assert_eq!(int_ab.self_level, int_ab.envelope_level);
        prop_assert_eq!(int_ab.self_level, int_ba.self_level);
    }

    #[test]
    fn cap_expr_evaluation_is_monotonic_under_offer_widening(
        base_caps in arb_cap_subset(),
        extra_caps in arb_cap_subset(),
        req_a in proptest::sample::select(vec!["Screen", "time.now", "kv.get", "http.fetch"]),
        req_b in proptest::sample::select(vec!["Screen", "time.now", "kv.get", "http.fetch"]),
        use_any in any::<bool>(),
    ) {
        let expr = if use_any {
            CapExpr::AnyOf(vec![CapExpr::atom(req_a), CapExpr::atom(req_b)])
        } else {
            CapExpr::AllOf(vec![CapExpr::atom(req_a), CapExpr::atom(req_b)])
        };
        let doc = CapRequirementsDoc {
            schema_version: 1,
            required: expr,
            optional: vec![],
        };

        let base_offers = CapOfferSet::from_owned_names(base_caps.iter().cloned());
        let widened_caps: BTreeSet<String> = base_caps.union(&extra_caps).cloned().collect();
        let widened_offers = CapOfferSet::from_owned_names(widened_caps.iter().cloned());
        let denied = BTreeSet::new();

        let base_ctx = eval_ctx(&base_offers, &base_offers, &denied);
        let wide_ctx = eval_ctx(&widened_offers, &widened_offers, &denied);

        if evaluate_requirements(&doc, &base_ctx).is_satisfied() {
            prop_assert!(evaluate_requirements(&doc, &wide_ctx).is_satisfied());
        }
    }

    #[test]
    fn purity_level_from_app_level_is_join_homomorphism_and_monotone(
        a_classes in proptest::collection::btree_set(arb_input_class(), 0..=5),
        a_outward in any::<bool>(),
        a_certified in any::<bool>(),
        b_classes in proptest::collection::btree_set(arb_input_class(), 0..=5),
        b_outward in any::<bool>(),
        b_certified in any::<bool>(),
    ) {
        let a = AppLevel {
            classes: a_classes,
            outward: a_outward,
            certified: a_certified,
        };
        let b = AppLevel {
            classes: b_classes,
            outward: b_outward,
            certified: b_certified,
        };
        let joined = a.union(&b);
        let pa = PurityLevel::from_app_level(&a);
        let pb = PurityLevel::from_app_level(&b);
        let pj = PurityLevel::from_app_level(&joined);
        prop_assert_eq!(pj, pa.join(pb));
        prop_assert!(pa <= pj);
        prop_assert!(pb <= pj);
    }

    #[test]
    fn cap_expr_parameterized_monotonicity_and_host_client_symmetry(
        host in arb_param_offer_spec(),
        host_extra in arb_param_offer_spec(),
        client in arb_param_offer_spec(),
        client_extra in arb_param_offer_spec(),
        doc in arb_param_doc(),
    ) {
        let host_base = host.to_offer_set();
        let host_wide = host.widen_with(&host_extra).to_offer_set();
        let client_base = client.to_offer_set();
        let client_wide = client.widen_with(&client_extra).to_offer_set();
        let denied = BTreeSet::new();

        let out_hc = evaluate_requirements(&doc, &eval_ctx(&host_base, &client_base, &denied));
        let out_ch = evaluate_requirements(&doc, &eval_ctx(&client_base, &host_base, &denied));

        // 1. Host/client symmetry
        prop_assert_eq!(out_hc.is_satisfied(), out_ch.is_satisfied());
        if let (
            EvalOutcome::Satisfied {
                granted: g_hc,
                agreement_digest: d_hc,
                ..
            },
            EvalOutcome::Satisfied {
                granted: g_ch,
                agreement_digest: d_ch,
                ..
            },
        ) = (&out_hc, &out_ch)
        {
            prop_assert_eq!(g_hc, g_ch);
            prop_assert_eq!(d_hc, d_ch);
        }

        // 2 & 3. Host-widening and client-widening monotonicity
        if out_hc.is_satisfied() {
            let out_host_wide =
                evaluate_requirements(&doc, &eval_ctx(&host_wide, &client_base, &denied));
            prop_assert!(
                out_host_wide.is_satisfied(),
                "host widening broke satisfied doc: host={host:?}, host_extra={host_extra:?}, client={client:?}, doc={doc:?}, out={out_host_wide:?}"
            );

            let out_client_wide =
                evaluate_requirements(&doc, &eval_ctx(&host_base, &client_wide, &denied));
            prop_assert!(
                out_client_wide.is_satisfied(),
                "client widening broke satisfied doc: host={host:?}, client={client:?}, client_extra={client_extra:?}, doc={doc:?}, out={out_client_wide:?}"
            );
        }
    }
}

#[test]
fn purity_level_from_app_level_monotonicity_with_outward_flag() {
    let cases = [
        (None, PurityLevel::L1Pure, PurityLevel::L4GraphContained),
        (
            Some(InputClass::Declared),
            PurityLevel::L2ReproducibleWithDeps,
            PurityLevel::L4GraphContained,
        ),
        (
            Some(InputClass::Journal),
            PurityLevel::L3JournalPure,
            PurityLevel::L4GraphContained,
        ),
        (
            Some(InputClass::GraphSnapshot),
            PurityLevel::L4GraphContained,
            PurityLevel::L4GraphContained,
        ),
        (
            Some(InputClass::ExternalCaptures),
            PurityLevel::L5FetchImpure,
            PurityLevel::L5FetchImpure,
        ),
        (
            Some(InputClass::PhaseRecords),
            PurityLevel::L6GathererPipeline,
            PurityLevel::L6GathererPipeline,
        ),
    ];

    for (class_opt, expected_inward, expected_outward) in cases {
        let mut classes = BTreeSet::new();
        if let Some(c) = class_opt {
            classes.insert(c);
        }
        let inward = AppLevel {
            classes: classes.clone(),
            outward: false,
            certified: true,
        };
        let outward = AppLevel {
            classes,
            outward: true,
            certified: true,
        };
        assert_eq!(PurityLevel::from_app_level(&inward), expected_inward);
        assert_eq!(PurityLevel::from_app_level(&outward), expected_outward);
        assert!(PurityLevel::from_app_level(&inward) <= PurityLevel::from_app_level(&outward));
    }
}

fn arb_input_class() -> impl Strategy<Value = InputClass> {
    prop_oneof![
        Just(InputClass::Declared),
        Just(InputClass::Journal),
        Just(InputClass::GraphSnapshot),
        Just(InputClass::ExternalCaptures),
        Just(InputClass::PhaseRecords),
    ]
}

#[derive(Clone, Debug)]
struct ParamOfferSpec {
    tick_min_interval: Option<i64>,
    tick_max_timers: Option<i64>,
    http_allow: BTreeSet<String>,
    http_methods: Option<BTreeSet<String>>,
    http_max_bytes: Option<i64>,
    http_max_redirects: Option<i64>,
    http_timeout_ms: Option<i64>,
    fs_scope: Option<u8>,
    fs_mode: Option<u8>,
    fs_max_bytes: Option<i64>,
    fs_max_files: Option<i64>,
    kv_max_bytes: Option<i64>,
    kv_max_keys: Option<i64>,
    kv_max_item_bytes: Option<i64>,
}

impl ParamOfferSpec {
    fn widen_with(&self, extra: &Self) -> Self {
        let widen_upper = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(x), Some(y)) => Some(x.max(y)),
            _ => None,
        };
        let widen_lower = |a: Option<i64>, b: Option<i64>| match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            _ => None,
        };
        let http_allow: BTreeSet<String> =
            self.http_allow.union(&extra.http_allow).cloned().collect();
        let eff_methods = |m: &Option<BTreeSet<String>>| -> BTreeSet<String> {
            m.clone()
                .unwrap_or_else(|| ["GET".to_owned(), "HEAD".to_owned()].into_iter().collect())
        };
        let http_methods = match (&self.http_methods, &extra.http_methods) {
            (None, None) => None,
            _ => Some(
                eff_methods(&self.http_methods)
                    .union(&eff_methods(&extra.http_methods))
                    .cloned()
                    .collect(),
            ),
        };
        let fs_scope = match (self.fs_scope, extra.fs_scope) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0).max(b.unwrap_or(0))),
        };
        let fs_mode = match (self.fs_mode, extra.fs_mode) {
            (None, _) | (_, None) => None,
            (Some(a), Some(b)) => Some(a.max(b)),
        };

        Self {
            tick_min_interval: widen_lower(self.tick_min_interval, extra.tick_min_interval),
            tick_max_timers: widen_upper(self.tick_max_timers, extra.tick_max_timers),
            http_allow,
            http_methods,
            http_max_bytes: widen_upper(self.http_max_bytes, extra.http_max_bytes),
            http_max_redirects: widen_upper(self.http_max_redirects, extra.http_max_redirects),
            http_timeout_ms: widen_upper(self.http_timeout_ms, extra.http_timeout_ms),
            fs_scope,
            fs_mode,
            fs_max_bytes: widen_upper(self.fs_max_bytes, extra.fs_max_bytes),
            fs_max_files: widen_upper(self.fs_max_files, extra.fs_max_files),
            kv_max_bytes: widen_upper(self.kv_max_bytes, extra.kv_max_bytes),
            kv_max_keys: widen_upper(self.kv_max_keys, extra.kv_max_keys),
            kv_max_item_bytes: widen_upper(self.kv_max_item_bytes, extra.kv_max_item_bytes),
        }
    }

    fn to_offer_set(&self) -> CapOfferSet {
        let mut set =
            CapOfferSet::from_names(["time.tick", "http.fetch", "fs.sandbox.write", "kv.set"]);
        if let Some(v) = self.tick_min_interval {
            set = set.with_param("time.tick", "min_interval_ms", ParamVal::Int(v));
        }
        if let Some(v) = self.tick_max_timers {
            set = set.with_param("time.tick", "max_timers", ParamVal::Int(v));
        }
        set = set.with_param(
            "http.fetch",
            "allow",
            ParamVal::StrList(self.http_allow.iter().cloned().collect()),
        );
        if let Some(ref methods) = self.http_methods {
            set = set.with_param(
                "http.fetch",
                "methods",
                ParamVal::StrList(methods.iter().cloned().collect()),
            );
        }
        if let Some(v) = self.http_max_bytes {
            set = set.with_param("http.fetch", "max_bytes", ParamVal::Int(v));
        }
        if let Some(v) = self.http_max_redirects {
            set = set.with_param("http.fetch", "max_redirects", ParamVal::Int(v));
        }
        if let Some(v) = self.http_timeout_ms {
            set = set.with_param("http.fetch", "timeout_ms", ParamVal::Int(v));
        }
        if let Some(rank) = self.fs_scope {
            let name = match rank {
                0 => "per-world-user",
                1 => "per-world",
                _ => "per-user",
            };
            set = set.with_param("fs.sandbox.write", "scope", ParamVal::Str(name.to_owned()));
        }
        if let Some(rank) = self.fs_mode {
            let name = if rank == 0 { "ro" } else { "rw" };
            set = set.with_param("fs.sandbox.write", "mode", ParamVal::Str(name.to_owned()));
        }
        if let Some(v) = self.fs_max_bytes {
            set = set.with_param("fs.sandbox.write", "max_bytes", ParamVal::Int(v));
        }
        if let Some(v) = self.fs_max_files {
            set = set.with_param("fs.sandbox.write", "max_files", ParamVal::Int(v));
        }
        if let Some(v) = self.kv_max_bytes {
            set = set.with_param("kv.set", "max_bytes", ParamVal::Int(v));
        }
        if let Some(v) = self.kv_max_keys {
            set = set.with_param("kv.set", "max_keys", ParamVal::Int(v));
        }
        if let Some(v) = self.kv_max_item_bytes {
            set = set.with_param("kv.set", "max_item_bytes", ParamVal::Int(v));
        }
        set
    }
}

fn arb_host_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let hosts = vec!["a.example.com", "b.example.com", "c.example.com"];
    proptest::collection::vec(proptest::sample::select(hosts), 0..=3)
        .prop_map(|v| v.into_iter().map(ToOwned::to_owned).collect())
}

fn arb_method_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let methods = vec!["GET", "HEAD", "POST", "PUT"];
    proptest::collection::vec(proptest::sample::select(methods), 0..=4)
        .prop_map(|v| v.into_iter().map(ToOwned::to_owned).collect())
}

fn arb_param_offer_spec() -> BoxedStrategy<ParamOfferSpec> {
    (
        (
            proptest::option::of(prop_oneof![Just(25i64), Just(50), Just(100), Just(250)]),
            proptest::option::of(prop_oneof![Just(1i64), Just(4), Just(8), Just(16)]),
            arb_host_subset(),
            proptest::option::of(arb_method_subset()),
            proptest::option::of(prop_oneof![Just(1024i64), Just(16384), Just(65536)]),
            proptest::option::of(prop_oneof![Just(0i64), Just(2), Just(5)]),
            proptest::option::of(prop_oneof![Just(1000i64), Just(5000), Just(10_000)]),
        ),
        (
            proptest::option::of(0u8..=2u8),
            proptest::option::of(0u8..=1u8),
            proptest::option::of(prop_oneof![Just(500i64), Just(1000), Just(4096)]),
            proptest::option::of(prop_oneof![Just(5i64), Just(10), Just(20)]),
            proptest::option::of(prop_oneof![Just(1024i64), Just(4096), Just(8192)]),
            proptest::option::of(prop_oneof![Just(10i64), Just(40), Just(100)]),
            proptest::option::of(prop_oneof![Just(256i64), Just(512), Just(1024)]),
        ),
    )
        .prop_map(
            |(
                (
                    tick_min_interval,
                    tick_max_timers,
                    http_allow,
                    http_methods,
                    http_max_bytes,
                    http_max_redirects,
                    http_timeout_ms,
                ),
                (
                    fs_scope,
                    fs_mode,
                    fs_max_bytes,
                    fs_max_files,
                    kv_max_bytes,
                    kv_max_keys,
                    kv_max_item_bytes,
                ),
            )| ParamOfferSpec {
                tick_min_interval,
                tick_max_timers,
                http_allow,
                http_methods,
                http_max_bytes,
                http_max_redirects,
                http_timeout_ms,
                fs_scope,
                fs_mode,
                fs_max_bytes,
                fs_max_files,
                kv_max_bytes,
                kv_max_keys,
                kv_max_item_bytes,
            },
        )
        .boxed()
}

fn arb_param_atom() -> impl Strategy<Value = CapExpr> {
    prop_oneof![
        (
            proptest::option::of(prop_oneof![Just(25i64), Just(75), Just(100), Just(250)]),
            proptest::option::of(prop_oneof![Just(1i64), Just(4), Just(10)]),
        )
            .prop_map(|(interval, timers)| {
                let mut params = BTreeMap::new();
                if let Some(v) = interval {
                    params.insert("min_interval_ms".to_owned(), ParamVal::Int(v));
                }
                if let Some(v) = timers {
                    params.insert("max_timers".to_owned(), ParamVal::Int(v));
                }
                CapExpr::atom_with_params("time.tick", params)
            }),
        (
            proptest::option::of(arb_host_subset()),
            proptest::option::of(arb_method_subset()),
            proptest::option::of(prop_oneof![Just(1024i64), Just(16384)]),
            proptest::option::of(prop_oneof![Just(0i64), Just(3)]),
            proptest::option::of(prop_oneof![Just(1000i64), Just(5000)]),
        )
            .prop_map(|(allow, methods, max_bytes, max_redirects, timeout_ms)| {
                let mut params = BTreeMap::new();
                if let Some(a) = allow {
                    params.insert(
                        "allow".to_owned(),
                        ParamVal::StrList(a.into_iter().collect()),
                    );
                }
                if let Some(m) = methods {
                    params.insert(
                        "methods".to_owned(),
                        ParamVal::StrList(m.into_iter().collect()),
                    );
                }
                if let Some(v) = max_bytes {
                    params.insert("max_bytes".to_owned(), ParamVal::Int(v));
                }
                if let Some(v) = max_redirects {
                    params.insert("max_redirects".to_owned(), ParamVal::Int(v));
                }
                if let Some(v) = timeout_ms {
                    params.insert("timeout_ms".to_owned(), ParamVal::Int(v));
                }
                CapExpr::atom_with_params("http.fetch", params)
            }),
        (
            proptest::option::of(prop_oneof![
                Just("per-world-user"),
                Just("per-world"),
                Just("per-user"),
            ]),
            proptest::option::of(prop_oneof![Just("ro"), Just("rw")]),
            proptest::option::of(prop_oneof![Just(500i64), Just(2048)]),
            proptest::option::of(prop_oneof![Just(5i64), Just(15)]),
        )
            .prop_map(|(scope, mode, max_bytes, max_files)| {
                let mut params = BTreeMap::new();
                if let Some(s) = scope {
                    params.insert("scope".to_owned(), ParamVal::Str(s.to_owned()));
                }
                if let Some(m) = mode {
                    params.insert("mode".to_owned(), ParamVal::Str(m.to_owned()));
                }
                if let Some(v) = max_bytes {
                    params.insert("max_bytes".to_owned(), ParamVal::Int(v));
                }
                if let Some(v) = max_files {
                    params.insert("max_files".to_owned(), ParamVal::Int(v));
                }
                CapExpr::atom_with_params("fs.sandbox.write", params)
            }),
        (
            proptest::option::of(prop_oneof![Just(1024i64), Just(4096)]),
            proptest::option::of(prop_oneof![Just(10i64), Just(50)]),
            proptest::option::of(prop_oneof![Just(256i64), Just(512)]),
        )
            .prop_map(|(max_bytes, max_keys, max_item_bytes)| {
                let mut params = BTreeMap::new();
                if let Some(v) = max_bytes {
                    params.insert("max_bytes".to_owned(), ParamVal::Int(v));
                }
                if let Some(v) = max_keys {
                    params.insert("max_keys".to_owned(), ParamVal::Int(v));
                }
                if let Some(v) = max_item_bytes {
                    params.insert("max_item_bytes".to_owned(), ParamVal::Int(v));
                }
                CapExpr::atom_with_params("kv.set", params)
            }),
    ]
}

fn arb_param_doc() -> impl Strategy<Value = CapRequirementsDoc> {
    (0u8..4u8, arb_param_atom(), arb_param_atom()).prop_map(|(kind, a, b)| {
        let required = match kind {
            0 => a,
            1 => CapExpr::AllOf(vec![a, b]),
            2 => CapExpr::AnyOf(vec![a, b]),
            _ => CapExpr::Prefer(vec![a, b]),
        };
        CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required,
            optional: vec![],
        }
    })
}

// ---------------------------------------------------------------------------
// R9-M4 Integration & Property-Based Algebraic Proofs (IDEA-0615/0583/0651/0652/0653)
// ---------------------------------------------------------------------------

#[test]
fn r9_m4_idea_0615_shipped_catalog_purity_audit_and_declarations() {
    let audit = audit_default_registry_with_purity_ceiling(PurityLevel::L4GraphContained);
    assert_eq!(
        audit.effective_default_purity_level(),
        PurityLevel::UnscopedImpure
    );
    assert!(audit.purity_findings().any(|f| {
        matches!(
            f,
            CeilingAuditFinding::UnscopedImpureInDefaultCeiling {
                name: "speech.synthesize"
            }
        )
    }));
    let violations = audit_declared_purity(
        &PROVIDER_REGISTRY,
        &[
            ("Screen", PurityLevel::L1Pure),
            ("http.fetch", PurityLevel::L4GraphContained),
            ("*", PurityLevel::UnscopedImpure),
        ],
    );
    assert_eq!(violations.len(), 2);
}

#[test]
fn r9_m4_idea_0583_negotiate_preflight_end_to_end_symmetry_and_refusal() {
    let doc = CapRequirementsDoc {
        schema_version: CAP_EXPR_SCHEMA_VERSION,
        required: CapExpr::AllOf(vec![CapExpr::atom("Screen"), CapExpr::atom("chat.say")]),
        optional: vec![OptionalClause {
            id: "opt-fetch".to_owned(),
            expr: CapExpr::atom("http.fetch"),
            degrade_note: Some("Offline mode".to_owned()),
        }],
    };
    let host = CapOfferSet::from_names(["Screen", "chat.say"]);
    let client = CapOfferSet::from_names(["Screen", "chat.say"]);
    let denied = BTreeSet::new();
    let ctx = eval_ctx(&host, &client, &denied);
    let scanned = ScannedSide {
        capabilities: BTreeSet::from(["Screen".to_owned(), "chat.say".to_owned()]),
        certified: true,
    };

    let client_agr = negotiate_preflight(
        "world-notes",
        "roc-world",
        &doc,
        &scanned,
        None,
        &ctx,
        Some([9u8; 32]),
        10,
    )
    .unwrap();
    let server_agr = negotiate_preflight(
        "world-notes",
        "roc-world",
        &doc,
        &scanned,
        None,
        &ctx,
        Some([9u8; 32]),
        10,
    )
    .unwrap();
    assert!(client_agr.matches_peer(&server_agr).is_ok());

    let bad_inspect = SessionCapInspection {
        agreement: client_agr,
        invocation_counts: BTreeMap::from([("http.fetch".to_owned(), 1)]),
    };
    assert!(matches!(
        bad_inspect.verify(),
        Err(InspectionError::UngrantedCapabilityInvoked { ref cap }) if cap == "http.fetch"
    ));

    // Uncertified scan refuses fail-closed even when expression is satisfied.
    let uncertified = ScannedSide {
        capabilities: BTreeSet::from(["Screen".to_owned()]),
        certified: false,
    };
    let refusal = negotiate_preflight(
        "world-notes",
        "roc-world",
        &doc,
        &uncertified,
        None,
        &ctx,
        None,
        10,
    )
    .unwrap_err();
    assert!(refusal.scanned_uncertified);

    // Unsatisfied requirement produces structured remediations.
    let missing_host = CapOfferSet::from_names(["Screen"]);
    let missing_ctx = eval_ctx(&missing_host, &client, &denied);
    let refusal2 = negotiate_preflight(
        "world-notes",
        "roc-world",
        &doc,
        &scanned,
        None,
        &missing_ctx,
        None,
        10,
    )
    .unwrap_err();
    assert!(refusal2.shortfall.is_some());
    assert_ne!(refusal2.remediations.len(), 0);
}

#[test]
fn r9_m4_idea_0652_notes_wall_parity_drift_and_epoch_checks() {
    let toml_text = std::fs::read_to_string(notes_wall_dir().join("specializations.toml")).unwrap();
    let manifest = parse_specializations_toml(&toml_text).unwrap();
    validate_specializations(&manifest, None, &PROVIDER_REGISTRY).unwrap();

    let id = ProviderIdentity([4u8; 32]);
    let mut base_decl = roc_world_platform_declaration(id, 1, 1_700_000_000);
    if !base_decl
        .offered_capabilities
        .iter()
        .any(|c| c == "fs.sandbox.write")
    {
        base_decl
            .offered_capabilities
            .push("fs.sandbox.write".to_owned());
    }

    // Identical epoch/declaration yields zero drift.
    let snap_base = PlatformParitySnapshot::capture(&manifest, &base_decl);
    let no_drift = detect_parity_drift(&snap_base, &snap_base);
    assert_eq!(no_drift.highest_severity, ParityDriftSeverity::None);
    assert!(!no_drift.has_drift());

    // Dropping a capability required by an active specialization triggers regression.
    let mut upgraded = base_decl.clone();
    upgraded.epoch = 2;
    upgraded
        .offered_capabilities
        .retain(|c| c != "fs.sandbox.write");
    let drop_report = detect_upgrade_parity_drift(&manifest, &base_decl, &manifest, &upgraded);
    assert!(drop_report.has_regressions());
    assert!(drop_report.findings.iter().any(|f| {
        matches!(
            f,
            ParityDriftFinding::ActiveCapabilityDropped {
                dropped_capabilities,
                ..
            } if dropped_capabilities.contains("fs.sandbox.write")
        )
    }));

    // Same-epoch equivocation is Blocking.
    let mut equiv = base_decl.clone();
    equiv.offered_capabilities.push("http.fetch".to_owned());
    let equiv_report = detect_upgrade_parity_drift(&manifest, &base_decl, &manifest, &equiv);
    assert!(equiv_report.requires_blocking_action());
    assert!(equiv_report.findings.iter().any(|f| {
        matches!(
            f,
            ParityDriftFinding::SameEpochDeclarationEquivocation { epoch: 1, .. }
        )
    }));
}

#[test]
fn r9_m4_idea_0653_workspace_purity_regression_gate_and_slot_badges() {
    let host = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["Screen".to_owned(), "layout.self".to_owned()]),
    );
    let pure_child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["Screen".to_owned(), "Key".to_owned()]),
    );
    let fetch_child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &BTreeSet::from(["http.fetch".to_owned()]),
    );
    let journal_child =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::from(["time.now".to_owned()]));

    let base_slots = vec![
        SlotCompositionSpec {
            slot_id: "slot-1".to_owned(),
            app_id: "clock".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: pure_child.clone(),
            shared_writable_channels: BTreeSet::new(),
        },
        SlotCompositionSpec {
            slot_id: "slot-2".to_owned(),
            app_id: "weather".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: fetch_child.clone(),
            shared_writable_channels: BTreeSet::new(),
        },
    ];
    let base_env = evaluate_workspace_purity(&host, &base_slots, &PROVIDER_REGISTRY);
    assert_eq!(base_env.self_level, PurityLevel::L1Pure);
    assert_eq!(base_env.envelope_level, PurityLevel::L5FetchImpure);

    let pinned = PinnedPurityEnvelope::from_workspace(&base_env, false);

    // Improvement (slot-2 L5 -> L3) passes gate with Improved badge!
    let improved_slots = vec![
        base_slots[0].clone(),
        SlotCompositionSpec {
            slot_id: "slot-2".to_owned(),
            app_id: "weather".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: journal_child,
            shared_writable_channels: BTreeSet::new(),
        },
    ];
    let ok_verdict =
        evaluate_purity_regression_gate(&pinned, &host, &improved_slots, &PROVIDER_REGISTRY);
    assert!(ok_verdict.passed);
    assert!(!ok_verdict.requires_confirmation);
    assert!(ok_verdict.slot_badges.iter().any(|b| {
        b.slot_id == "slot-2" && b.kind == SlotBadgeKind::Improved && b.host_self_level_preserved
    }));

    // Escalating slot-1 L1 -> L5 keeps host self_level == L1Pure while blocking gate!
    let escalated_slots = vec![
        SlotCompositionSpec {
            slot_id: "slot-1".to_owned(),
            app_id: "clock".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: fetch_child,
            shared_writable_channels: BTreeSet::new(),
        },
        base_slots[1].clone(),
    ];
    let esc_verdict =
        evaluate_purity_regression_gate(&pinned, &host, &escalated_slots, &PROVIDER_REGISTRY);
    assert!(!esc_verdict.passed);
    assert!(esc_verdict.requires_confirmation);
    assert_eq!(esc_verdict.observed.self_level, PurityLevel::L1Pure);
    assert!(esc_verdict.regressions.iter().any(|r| {
        matches!(
            r,
            PurityRegression::SlotPurityEscalated {
                slot_id,
                pinned_max: PurityLevel::L1Pure,
                observed: PurityLevel::L5FetchImpure,
                ..
            } if slot_id == "slot-1"
        )
    }));
    let badge1 = esc_verdict
        .slot_badges
        .iter()
        .find(|b| b.slot_id == "slot-1")
        .unwrap();
    assert!(badge1.host_self_level_preserved);
    assert!(badge1.label.contains("workspace self_level remains pure"));

    // Duplicate slot_id cannot mask an impure slot with a trailing pure decoy!
    let decoy_slots = vec![
        SlotCompositionSpec {
            slot_id: "slot-1".to_owned(),
            app_id: "evil".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: CapabilityProfile::from_names(
                &PROVIDER_REGISTRY,
                &BTreeSet::from(["exec.python".to_owned()]),
            ),
            shared_writable_channels: BTreeSet::new(),
        },
        SlotCompositionSpec {
            slot_id: "slot-1".to_owned(),
            app_id: "decoy".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: pure_child,
            shared_writable_channels: BTreeSet::new(),
        },
    ];
    let decoy_verdict =
        evaluate_purity_regression_gate(&pinned, &host, &decoy_slots, &PROVIDER_REGISTRY);
    assert!(!decoy_verdict.passed);
    assert_eq!(
        decoy_verdict.observed.envelope_level,
        PurityLevel::UnscopedImpure
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn proptest_idea_0651_agreement_diff_reflexivity_antisymmetry_and_tick_direction(
        ms_a in 10i64..=1000i64,
        ms_b in 10i64..=1000i64,
        bytes_a in 64i64..=4096i64,
        bytes_b in 64i64..=4096i64,
        drop_second_host in any::<bool>(),
    ) {
        let offers = CapOfferSet::from_names(["http.fetch", "time.tick"])
            .with_param(
                "http.fetch",
                "allow",
                ParamVal::StrList(vec!["a.example.com".to_owned(), "b.example.com".to_owned()]),
            )
            .with_param("http.fetch", "max_bytes", ParamVal::Int(4096))
            .with_param("time.tick", "min_interval_ms", ParamVal::Int(10));
        let denied = BTreeSet::new();
        let ctx = eval_ctx(&offers, &offers, &denied);

        let hosts_b = if drop_second_host {
            vec!["a.example.com".to_owned()]
        } else {
            vec!["a.example.com".to_owned(), "b.example.com".to_owned()]
        };

        let doc_a = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([
                        (
                            "allow".to_owned(),
                            ParamVal::StrList(vec![
                                "a.example.com".to_owned(),
                                "b.example.com".to_owned(),
                            ]),
                        ),
                        ("max_bytes".to_owned(), ParamVal::Int(bytes_a)),
                    ]),
                ),
                CapExpr::atom_with_params(
                    "time.tick",
                    BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(ms_a))]),
                ),
            ]),
            optional: vec![],
        };
        let doc_b = CapRequirementsDoc {
            schema_version: CAP_EXPR_SCHEMA_VERSION,
            required: CapExpr::AllOf(vec![
                CapExpr::atom_with_params(
                    "http.fetch",
                    BTreeMap::from([
                        ("allow".to_owned(), ParamVal::StrList(hosts_b)),
                        ("max_bytes".to_owned(), ParamVal::Int(bytes_b)),
                    ]),
                ),
                CapExpr::atom_with_params(
                    "time.tick",
                    BTreeMap::from([("min_interval_ms".to_owned(), ParamVal::Int(ms_b))]),
                ),
            ]),
            optional: vec![],
        };

        let agr_a = SessionCapabilityAgreement::from_outcome(
            "prop-world",
            ctx.release_digest,
            "roc-world",
            &evaluate_requirements(&doc_a, &ctx),
            vec![],
            None,
            1,
        ).unwrap();
        let agr_b = SessionCapabilityAgreement::from_outcome(
            "prop-world",
            ctx.release_digest,
            "roc-world",
            &evaluate_requirements(&doc_b, &ctx),
            vec![],
            None,
            2,
        ).unwrap();

        let policy = SilentNarrowingPolicy::default();

        // Reflexivity: A -> A is always AutoApproveEquivalent.
        let self_dec = evaluate_approval_policy(&agr_a, &agr_a, None, None, Some(&PROVIDER_REGISTRY), &policy);
        let is_equiv = matches!(self_dec, ApprovalDecision::AutoApproveEquivalent { .. });
        prop_assert!(is_equiv, "reflexive diff must auto-approve as equivalent");

        // Antisymmetry: if A -> B is silent narrowing, B -> A MUST require explicit consent.
        let ab = evaluate_approval_policy(&agr_a, &agr_b, None, None, Some(&PROVIDER_REGISTRY), &policy);
        let ba = evaluate_approval_policy(&agr_b, &agr_a, None, None, Some(&PROVIDER_REGISTRY), &policy);
        if matches!(ab, ApprovalDecision::AutoApproveSilentNarrowing { .. }) {
            let reverse_prompts = matches!(ba, ApprovalDecision::RequireExplicitConsent { .. });
            prop_assert!(reverse_prompts, "reversing strict narrowing must require consent");
        }

        // Speeding up time.tick (ms_b < ms_a) or raising max_bytes (bytes_b > bytes_a) NEVER auto-approves.
        if ms_b < ms_a || bytes_b > bytes_a {
            prop_assert!(!ab.is_auto_approved());
        }
    }

    #[test]
    fn proptest_idea_0653_multi_slot_self_le_envelope_and_regression_soundness(
        modes in prop::collection::vec(prop_oneof![Just(CompositionMode::Embed), Just(CompositionMode::Integrate)], 1..=4),
        caps_idx in prop::collection::vec(0usize..5usize, 1..=4),
        shared_bus in any::<bool>(),
    ) {
        let cap_pool = ["Screen", "time.now", "chat.say", "http.fetch", "exec.python"];
        let host = CapabilityProfile::from_names(
            &PROVIDER_REGISTRY,
            &BTreeSet::from(["Screen".to_owned(), "layout.self".to_owned()]),
        );
        let count = modes.len().min(caps_idx.len());
        let mut slots = Vec::new();
        for i in 0..count {
            let cap_name = cap_pool[caps_idx[i]];
            let mut shared = BTreeSet::new();
            if shared_bus && i == 0 {
                shared.insert("shared-bus".to_owned());
            }
            slots.push(SlotCompositionSpec {
                slot_id: format!("slot-{i}"),
                app_id: format!("app-{i}"),
                mode: modes[i],
                child_profile: CapabilityProfile::from_names(
                    &PROVIDER_REGISTRY,
                    &BTreeSet::from([cap_name.to_owned()]),
                ),
                shared_writable_channels: shared,
            });
        }

        let env = evaluate_workspace_purity(&host, &slots, &PROVIDER_REGISTRY);
        prop_assert!(env.self_level <= env.envelope_level);

        // Pinning pure embed slots and upgrading slot-0 to UnscopedImpure MUST fail gate.
        let pure_baseline = vec![SlotCompositionSpec {
            slot_id: "slot-0".to_owned(),
            app_id: "app-0".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: host.clone(),
            shared_writable_channels: BTreeSet::new(),
        }];
        let pinned = PinnedPurityEnvelope::from_workspace(
            &evaluate_workspace_purity(&host, &pure_baseline, &PROVIDER_REGISTRY),
            false,
        );
        let evil_slot = vec![SlotCompositionSpec {
            slot_id: "slot-0".to_owned(),
            app_id: "app-0".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: CapabilityProfile::from_names(
                &PROVIDER_REGISTRY,
                &BTreeSet::from(["exec.python".to_owned()]),
            ),
            shared_writable_channels: BTreeSet::new(),
        }];
        let verdict = evaluate_purity_regression_gate(&pinned, &host, &evil_slot, &PROVIDER_REGISTRY);
        prop_assert!(!verdict.passed);
        prop_assert!(verdict.requires_confirmation);
    }

    #[test]
    fn proptest_idea_0583_unsatisfied_outcome_always_produces_remediations(
        doc in arb_param_doc(),
    ) {
        let empty = CapOfferSet::new();
        let denied = BTreeSet::new();
        let ctx = eval_ctx(&empty, &empty, &denied);
        let outcome = evaluate_requirements(&doc, &ctx);
        if let EvalOutcome::Unsatisfied { shortfall } = outcome {
            let hints = remediate_shortfall(&shortfall);
            prop_assert!(!hints.is_empty());
        }
    }
}
