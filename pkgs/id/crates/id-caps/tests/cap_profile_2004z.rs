//! Integration tests for `id_caps::cap_profile`.
//!
//! Verifies boundary-checked `CapName` invariants, `TypedCapProfile` TOML
//! round-tripping, optional clause lookup, and typed profile diff semantics
//! for app-update consent surfaces.

use std::collections::BTreeSet;

use id_caps::cap_expr::{CapExpr, CapExprParseError, CapRequirementsDoc, OptionalClause};
use id_caps::cap_profile::{CapName, CapProfileError, TypedCapExpr, TypedCapProfile};

fn make_doc(required: CapExpr, optional: Vec<OptionalClause>) -> CapRequirementsDoc {
    CapRequirementsDoc {
        schema_version: 1,
        required,
        optional,
    }
}

#[test]
fn cap_name_parse_ordering_and_boundary_rejections() {
    let time_now = CapName::parse("time.now");
    let chat_history = CapName::parse("chat.history");
    assert!(time_now.is_ok());
    assert!(chat_history.is_ok());

    if let (Ok(t), Ok(c)) = (time_now, chat_history) {
        assert_eq!(t.as_str(), "time.now");
        assert_eq!(t.to_string(), "time.now");
        assert_eq!(t.manifest().name, "time.now");
        assert!(c < t);
    }

    assert_eq!(
        CapName::parse("RegistryProbe"),
        Err(CapProfileError::TestOnlyCapability)
    );
    for invalid in ["*", "<unknown>", "", "time.now ", "nonexistent.cap"] {
        assert_eq!(
            CapName::parse(invalid),
            Err(CapProfileError::UnknownCapability {
                name: invalid.to_owned(),
            })
        );
    }
}

#[test]
fn typed_profile_parses_toml_round_trips_and_indexes_clauses() {
    let toml_input = r#"
        [capabilities.requirements]
        schema_version = 1
        required = { op = "all_of", items = [
            { cap = "time.now" },
            { op = "prefer", items = [
                { cap = "random.u64" },
                { cap = "world.info" },
            ] },
        ] }

        [[capabilities.requirements.optional]]
        id = "scrollback"
        degrade_note = "runs without chat history"
        expr = { cap = "chat.history" }
    "#;

    let profile = TypedCapProfile::parse_toml(toml_input);
    assert!(profile.is_ok());

    if let Ok(p) = profile {
        assert_eq!(p.schema_version, 1);
        assert!(!p.required.is_empty());
        assert!(p.has_optional());

        let all_names: Vec<&str> = p.names().iter().map(|n| n.as_str()).collect();
        assert_eq!(
            all_names,
            vec!["chat.history", "random.u64", "time.now", "world.info"]
        );

        let req_names: Vec<&str> = p.required_names().iter().map(|n| n.as_str()).collect();
        assert_eq!(req_names, vec!["random.u64", "time.now", "world.info"]);

        let opt_names: Vec<&str> = p.optional_names().iter().map(|n| n.as_str()).collect();
        assert_eq!(opt_names, vec!["chat.history"]);

        if let (Ok(chat_history), Ok(http_fetch)) =
            (CapName::parse("chat.history"), CapName::parse("http.fetch"))
        {
            assert!(p.contains(chat_history));
            assert!(!p.contains(http_fetch));
        }

        let clause = p.optional_clause("scrollback");
        assert!(clause.is_some());
        if let Some(c) = clause {
            assert_eq!(c.degrade_note.as_deref(), Some("runs without chat history"));
        }
        assert!(p.optional_clause("missing").is_none());

        // Round-trip through CapRequirementsDoc preserves exact structure.
        let doc = p.to_doc();
        assert_eq!(TypedCapProfile::from_doc(&doc), Ok(p));
    }

    // Empty composite expression reports is_empty() == true.
    let nested_empty = TypedCapExpr::AllOf(vec![TypedCapExpr::AnyOf(Vec::new())]);
    assert!(nested_empty.is_empty());
    assert!(nested_empty.names().is_empty());
}

#[test]
fn profile_diff_distinguishes_new_required_from_new_optional_capabilities() {
    let base_doc = make_doc(
        CapExpr::atom("time.now"),
        vec![OptionalClause {
            id: "hist".to_owned(),
            expr: CapExpr::atom("chat.history"),
            degrade_note: None,
        }],
    );
    let update_doc = make_doc(
        CapExpr::AllOf(vec![CapExpr::atom("time.now"), CapExpr::atom("random.u64")]),
        vec![
            OptionalClause {
                id: "hist".to_owned(),
                expr: CapExpr::atom("chat.history"),
                degrade_note: None,
            },
            OptionalClause {
                id: "net".to_owned(),
                expr: CapExpr::atom("http.fetch"),
                degrade_note: Some("offline fallback".to_owned()),
            },
        ],
    );

    if let (Ok(base), Ok(update)) = (
        TypedCapProfile::from_doc(&base_doc),
        TypedCapProfile::from_doc(&update_doc),
    ) {
        let to_strs = |set: BTreeSet<CapName>| -> Vec<&str> {
            set.iter().map(|n| n.as_str()).collect()
        };

        assert!(base.is_subset_of(&update));
        assert!(!update.is_subset_of(&base));
        assert_eq!(
            to_strs(update.names_not_in(&base)),
            vec!["http.fetch", "random.u64"]
        );
        // Only random.u64 is required; http.fetch is optional and merely degrades.
        assert_eq!(
            to_strs(update.required_names_not_in(&base)),
            vec!["random.u64"]
        );
        assert!(base.names_not_in(&update).is_empty());
        assert!(base.required_names_not_in(&update).is_empty());
    }

    // Structural schema errors surface as CapProfileError::Document.
    let mut bad_schema = base_doc;
    bad_schema.schema_version = 42;
    assert_eq!(
        TypedCapProfile::from_doc(&bad_schema),
        Err(CapProfileError::Document(
            CapExprParseError::UnsupportedSchemaVersion(42)
        ))
    );
}
