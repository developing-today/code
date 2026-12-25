//! Contract tests pinning `id_caps::session_synth::wire_serde` strict wire
//! DTOs, AST/optional-clause limits, `deny_unknown_fields` enforcement, hex
//! identity validation, and consent/approval tagged wire conversions.
//!
//! Drift-check anchor: `WANTS_PROTOCOL.md` (`## 2. Enforced Limits`) vs
//! `pkgs/id/crates/id-caps/src/session_synth/wire_serde.rs`.
//!
//! Refs #20792, #20785, #28216.

use std::collections::BTreeMap;

use id_caps::cap_agreement::{AgreementDiff, ApprovalDecision, ConsentTrigger};
use id_caps::cap_diff::CapDiff;
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, CapExpr, CapExprParseError, CapOfferSet, MAX_EXPR_DEPTH,
    MAX_OPTIONAL_CLAUSES, ParamVal,
};
use id_caps::declaration::ContractVersion;
use id_caps::session_synth::{
    AgreementDiffWire, ApprovalDecisionWire, BuiltinSurface, CapDiffWire, CapExprToml,
    CapOfferSetWire, CapRequirementsToml, ConsentTriggerWire, ContractVersionWire,
    OptionalClauseToml, PlatformDeclarationWire, PreflightManifestError, default_surface_identity,
    web_html_platform_declaration,
};

#[test]
fn cap_expr_toml_roundtrips_atom_and_combinators_and_rejects_malformed_nodes() {
    let mut params = BTreeMap::new();
    params.insert(
        String::from("max_bytes"),
        ParamVal::Int(4096),
    );
    params.insert(
        String::from("allow_tls"),
        ParamVal::Bool(true),
    );

    let expr = CapExpr::AllOf(vec![
        CapExpr::Atom {
            cap: String::from("http.fetch"),
            params,
        },
        CapExpr::AnyOf(vec![
            CapExpr::Atom {
                cap: String::from("Ui"),
                params: BTreeMap::new(),
            },
            CapExpr::Prefer(vec![CapExpr::Atom {
                cap: String::from("Line"),
                params: BTreeMap::new(),
            }]),
        ]),
    ]);

    let wire = CapExprToml::from_cap_expr(&expr);
    let decoded = wire.to_cap_expr();
    assert_eq!(decoded, Ok(expr));

    // Reject both `cap` and `op`.
    let both = CapExprToml {
        cap: Some(String::from("Ui")),
        params: None,
        op: Some(String::from("all_of")),
        items: Some(Vec::new()),
    };
    assert!(matches!(
        both.to_cap_expr(),
        Err(CapExprParseError::MalformedNode(_))
    ));

    // Reject neither `cap` nor `op`.
    let neither = CapExprToml {
        cap: None,
        params: None,
        op: None,
        items: None,
    };
    assert!(matches!(
        neither.to_cap_expr(),
        Err(CapExprParseError::MalformedNode(_))
    ));

    // Reject atom with `items`.
    let atom_with_items = CapExprToml {
        cap: Some(String::from("Ui")),
        params: None,
        op: None,
        items: Some(Vec::new()),
    };
    assert!(matches!(
        atom_with_items.to_cap_expr(),
        Err(CapExprParseError::MalformedNode(_))
    ));

    // Reject combinator with `params`.
    let op_with_params = CapExprToml {
        cap: None,
        params: Some(BTreeMap::new()),
        op: Some(String::from("all_of")),
        items: Some(Vec::new()),
    };
    assert!(matches!(
        op_with_params.to_cap_expr(),
        Err(CapExprParseError::MalformedNode(_))
    ));

    // Reject combinator missing `items`.
    let op_missing_items = CapExprToml {
        cap: None,
        params: None,
        op: Some(String::from("any_of")),
        items: None,
    };
    assert!(matches!(
        op_missing_items.to_cap_expr(),
        Err(CapExprParseError::MalformedNode(_))
    ));

    // Reject unknown operator.
    let unknown_op = CapExprToml {
        cap: None,
        params: None,
        op: Some(String::from("xor")),
        items: Some(Vec::new()),
    };
    assert_eq!(
        unknown_op.to_cap_expr(),
        Err(CapExprParseError::UnknownOperator(String::from("xor")))
    );
}

#[test]
fn cap_expr_toml_enforces_max_expr_depth_bound() {
    let build_nested = |depth: usize| {
        let mut node = CapExprToml {
            cap: Some(String::from("Ui")),
            params: None,
            op: None,
            items: None,
        };
        for _ in 1..depth {
            node = CapExprToml {
                cap: None,
                params: None,
                op: Some(String::from("all_of")),
                items: Some(vec![node]),
            };
        }
        node
    };

    assert!(build_nested(MAX_EXPR_DEPTH).to_cap_expr().is_ok());
    assert_eq!(
        build_nested(MAX_EXPR_DEPTH + 1).to_cap_expr(),
        Err(CapExprParseError::DepthLimitExceeded {
            depth: MAX_EXPR_DEPTH + 1,
            max: MAX_EXPR_DEPTH,
        })
    );
}

#[test]
fn cap_requirements_toml_empty_v1_roundtrips_and_enforces_optional_clause_limit() {
    let empty = CapRequirementsToml::empty_v1();
    assert_eq!(empty.schema_version, CAP_EXPR_SCHEMA_VERSION);
    assert!(empty.optional.is_empty());

    let doc_res = empty.to_requirements_doc();
    assert!(doc_res.is_ok());
    if let Ok(doc) = doc_res {
        assert_eq!(CapRequirementsToml::from_requirements_doc(&doc), empty);
    }

    let mut oversized = CapRequirementsToml::empty_v1();
    for idx in 0..=MAX_OPTIONAL_CLAUSES {
        oversized.optional.push(OptionalClauseToml {
            id: format!("opt_{idx}"),
            expr: CapExprToml {
                cap: Some(String::from("Ui")),
                params: None,
                op: None,
                items: None,
            },
            degrade_note: None,
        });
    }

    assert_eq!(
        oversized.to_requirements_doc(),
        Err(CapExprParseError::TooManyOptionalClauses {
            count: MAX_OPTIONAL_CLAUSES + 1,
            max: MAX_OPTIONAL_CLAUSES,
        })
    );
}

#[test]
fn wire_structs_enforce_deny_unknown_fields_in_json() {
    assert!(serde_json::from_str::<CapExprToml>(r#"{"cap":"Ui","extra":1}"#).is_err());
    assert!(
        serde_json::from_str::<OptionalClauseToml>(
            r#"{"id":"a","expr":{"cap":"Ui"},"extra":true}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<CapRequirementsToml>(
            r#"{"schema_version":1,"required":{"cap":"Ui"},"optional":[],"extra":0}"#
        )
        .is_err()
    );
    assert!(serde_json::from_str::<CapOfferSetWire>(r#"{"caps":{},"extra":1}"#).is_err());
    assert!(
        serde_json::from_str::<ContractVersionWire>(r#"{"major":1,"minor":0,"patch":0}"#).is_err()
    );
    assert!(serde_json::from_str::<CapDiffWire>(r#"{"new_classes":[],"extra":1}"#).is_err());

    // Valid offer set and contract version roundtrips succeed.
    let mut offer = CapOfferSet::default();
    offer.caps.insert(String::from("Ui"), BTreeMap::new());
    let offer_wire = CapOfferSetWire::from_offer_set(&offer);
    assert_eq!(offer_wire.to_offer_set(), offer);

    let ver = ContractVersion { major: 2, minor: 3 };
    let ver_wire = ContractVersionWire::from(ver);
    assert_eq!(ContractVersion::from(ver_wire), ver);

    let cap_diff = CapDiff {
        new_classes: vec![String::from("network")],
    };
    let cap_diff_wire = CapDiffWire::from(&cap_diff);
    assert_eq!(cap_diff_wire.new_classes, vec![String::from("network")]);
}

#[test]
fn platform_declaration_wire_roundtrips_and_rejects_malformed_identity_hex() {
    let identity = default_surface_identity(BuiltinSurface::WebHtml);
    let decl = web_html_platform_declaration(identity, 4, 1_700_000_000);
    let wire = PlatformDeclarationWire::from_declaration(&decl);

    assert_eq!(wire.identity_hex.len(), 64);
    assert!(
        wire.identity_hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert_eq!(wire.to_declaration(), Ok(decl));

    // Reject short hex.
    let mut short = wire.clone();
    short.identity_hex = String::from("abcd");
    assert!(matches!(
        short.to_declaration(),
        Err(PreflightManifestError::InvalidField {
            field: "platform_declaration.identity_hex",
            ..
        })
    ));

    // Reject uppercase hex.
    let mut upper = wire.clone();
    upper.identity_hex = wire.identity_hex.to_ascii_uppercase();
    if upper.identity_hex != wire.identity_hex {
        assert!(matches!(
            upper.to_declaration(),
            Err(PreflightManifestError::InvalidField {
                field: "platform_declaration.identity_hex",
                ..
            })
        ));
    }

    // Reject non-hex characters of length 64.
    let mut non_hex = wire;
    non_hex.identity_hex = String::from("g").repeat(64);
    assert!(matches!(
        non_hex.to_declaration(),
        Err(PreflightManifestError::InvalidField {
            field: "platform_declaration.identity_hex",
            ..
        })
    ));
}

#[test]
fn consent_trigger_and_approval_decision_wire_convert_and_serialize_tags() {
    let trigger = ConsentTrigger::IntegrityInvalid { side: "candidate" };
    let trigger_wire = ConsentTriggerWire::from(&trigger);
    assert_eq!(
        trigger_wire,
        ConsentTriggerWire::IntegrityInvalid {
            side: String::from("candidate"),
        }
    );

    let trigger_json = serde_json::to_string(&trigger_wire);
    assert!(trigger_json.is_ok());
    if let Ok(json) = trigger_json {
        assert!(json.contains(r#""trigger":"integrity_invalid""#));
        assert!(json.contains(r#""side":"candidate""#));
    }

    let diff = AgreementDiff {
        baseline_hash: [0x11_u8; 32],
        candidate_hash: [0x22_u8; 32],
        cap_diffs: Vec::new(),
        optional_diffs: Vec::new(),
        doc_changes: Vec::new(),
        disclosure_diff: None,
        compound_escalation_added: Vec::new(),
    };
    let diff_wire = AgreementDiffWire::from(&diff);
    assert_eq!(diff_wire.baseline_hash.len(), 64);
    assert_eq!(diff_wire.candidate_hash.len(), 64);
    assert!(diff_wire.is_equivalent);
    assert!(!diff_wire.has_widening);
    assert!(!diff_wire.has_narrowing);

    let auto_eq = ApprovalDecisionWire::from(&ApprovalDecision::AutoApproveEquivalent {
        diff: diff.clone(),
    });
    assert!(auto_eq.is_auto_approved());

    let auto_narrow = ApprovalDecisionWire::from(&ApprovalDecision::AutoApproveSilentNarrowing {
        diff: diff.clone(),
        must_rebaseline: true,
    });
    assert!(auto_narrow.is_auto_approved());

    let explicit = ApprovalDecisionWire::from(&ApprovalDecision::RequireExplicitConsent {
        triggers: vec![trigger],
        diff,
    });
    assert!(!explicit.is_auto_approved());

    let explicit_json = serde_json::to_string(&explicit);
    assert!(explicit_json.is_ok());
    if let Ok(json) = explicit_json {
        assert!(json.contains(r#""decision":"require_explicit_consent""#));
    }
}
