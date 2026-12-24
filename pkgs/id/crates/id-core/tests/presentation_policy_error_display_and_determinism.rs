#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use id_core::presentation_policy::{
    FilterFacts, PolicyError, PresentationPolicy, ReferenceFacts, ShaderFormat,
};

#[test]
fn policy_error_display_and_std_error_cover_all_variants() {
    let errors: Vec<(PolicyError, &str)> = vec![
        (
            PolicyError::UnregisteredShaderFormat("wgsl/v1".to_owned()),
            "not registered",
        ),
        (
            PolicyError::InvalidFilterPattern("bad".to_owned()),
            "filter pattern",
        ),
        (PolicyError::InvalidGlyph(String::new()), "glyph override"),
        (PolicyError::TooManyEntries("filters.denied"), "more than"),
        (PolicyError::InvalidCellKind(String::new()), "cell kind"),
    ];
    for (err, needle) in errors {
        let msg = err.to_string();
        assert!(msg.contains(needle), "{msg} missing {needle}");
        let dyn_err: &dyn Error = &err;
        assert!(dyn_err.source().is_none());
    }
}

#[test]
fn admit_is_order_invariant_and_deduplicates_repeated_filters() {
    let policy = PresentationPolicy::from_json(r#"{"filters":{"denied":["b@1"]}}"#).unwrap();
    let f_a = FilterFacts {
        filter: "a@1".parse().unwrap(),
        disguise: true,
        shader: None,
    };
    let f_b = FilterFacts {
        filter: "b@1".parse().unwrap(),
        disguise: false,
        shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
    };
    let r1 = ReferenceFacts {
        user_upload: true,
        filters: vec![f_a.clone(), f_b.clone(), f_a.clone()],
    };
    let r2 = ReferenceFacts {
        user_upload: true,
        filters: vec![f_b, f_a],
    };
    assert_eq!(policy.admit(&r1), policy.admit(&r2));
}
