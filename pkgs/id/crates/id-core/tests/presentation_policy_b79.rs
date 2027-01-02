// ABI.md drift audit (2027-01-02T15:09:12Z, base 284e00a3bab9): pure-Rust integration
// test for id_core::presentation_policy (PresentationPolicy, Rung, FilterPattern,
// Glyph, ShaderFormat, Permit). Contains zero C/Roc FFI or ABI symbols;
// no ABI.md drift detected. Refs #20792
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, FilterPattern, Glyph, Permit, PresentationPolicy,
    ReferenceFacts, Rung, ShaderFormat,
};

#[test]
fn rung_poorer_filter_pattern_and_glyph_validation() {
    assert_eq!(Rung::Rich.poorer(Rung::Glyph), Rung::Glyph);
    assert_eq!(Rung::Tileset.poorer(Rung::Static), Rung::Tileset);

    let exact: FilterPattern = "blur@2".parse().unwrap();
    let any_ver: FilterPattern = "blur".parse().unwrap();
    let f2: FilterRef = "blur@2".parse().unwrap();
    let f3: FilterRef = "blur@3".parse().unwrap();
    assert!(exact.matches(&f2));
    assert!(!exact.matches(&f3));
    assert!(any_ver.matches(&f2));
    assert!(any_ver.matches(&f3));

    assert_eq!(Glyph::new("@").unwrap().as_str(), "@");
    assert!(Glyph::new("").is_err());
    assert_eq!(
        ShaderFormat::ShadertoyGlslFragmentV1.as_str(),
        ShaderFormat::ALL[0].as_str()
    );
}

#[test]
fn policy_admit_enforces_user_uploads_and_denied_filters() -> Result<(), &'static str> {
    let mut policy = PresentationPolicy::default();
    policy.validate().unwrap();
    policy.assets.user_uploads = Permit::Deny;
    policy.filters.denied.push("glitch".parse().unwrap());

    let f: FilterRef = "glitch@1".parse().unwrap();
    let facts = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: f.clone(),
            disguise: false,
            shader: None,
        }],
    };
    match policy.admit(&facts) {
        Admission::Falls { because, .. } => {
            assert!(because.contains(&Denial::UserUploads));
            assert!(because.contains(&Denial::FilterDenied(f)));
        }
        Admission::Rich => return Err("expected admission to step down"),
    }

    let parsed = PresentationPolicy::from_json("{}").unwrap();
    parsed.validate().unwrap();

    Ok(())
}
