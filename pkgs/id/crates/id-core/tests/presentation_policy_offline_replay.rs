//! Defensive offline-replay verification suite for `id_core::presentation_policy` (Refs #14731).
//!
//! Validates adapter-side world presentation policy invariants:
//! conservative default denial of disguise filters and shaders, deny-wins-over-allow
//! and `family/*` slash-boundary matching, deterministic fallback rung composition
//! (`UserUploads` -> `Tileset`, filter denial -> `Static`, `max_rung` cap), closed
//! `ShaderFormat` registry and `deny_unknown_fields` JSON refusal, entry-count and
//! control-character validation bounds, and deterministic offline-replay decisions.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, FilterPattern, Glyph, MAX_CELL_KIND_BYTES, MAX_GLYPH_BYTES,
    MAX_POLICY_ENTRIES, Permit, PolicyError, PresentationPolicy, ReferenceFacts, Rung,
    ShaderFormat,
};

fn fref(s: &str) -> FilterRef {
    s.parse().unwrap()
}

#[test]
fn default_policy_is_conservative_and_denies_disguise_and_shaders() {
    let policy = PresentationPolicy::from_json("{}").unwrap();
    assert_eq!(policy.assets.user_uploads, Permit::Allow);
    assert_eq!(policy.assets.max_rung, Rung::Rich);
    assert_eq!(policy.filters.disguise, Permit::Deny);
    assert!(!policy.shaders.enabled);
    assert!(
        !policy
            .shaders
            .allows_format(ShaderFormat::ShadertoyGlslFragmentV1)
    );

    let clean = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: fref("tint@1"),
            disguise: false,
            shader: None,
        }],
    };
    assert_eq!(policy.admit(&clean), Admission::Rich);

    let risky = ReferenceFacts {
        user_upload: false,
        filters: vec![FilterFacts {
            filter: fref("cloak@1"),
            disguise: true,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };
    assert_eq!(
        policy.admit(&risky),
        Admission::Falls {
            to: Rung::Static,
            because: vec![
                Denial::Disguise(fref("cloak@1")),
                Denial::ShadersDisabled(fref("cloak@1")),
            ],
        }
    );
}

#[test]
fn deny_wins_over_allow_and_family_prefix_enforces_slash_boundary() {
    let policy = PresentationPolicy::from_json(
        r#"{
            "filters": {
                "allowed": ["fx/*"],
                "denied": ["fx/strobe@1"]
            }
        }"#,
    )
    .unwrap();

    // `fx/glow@2` is inside the `fx/*` family and allowed.
    let ok = ReferenceFacts {
        user_upload: false,
        filters: vec![FilterFacts {
            filter: fref("fx/glow@2"),
            disguise: false,
            shader: None,
        }],
    };
    assert_eq!(policy.admit(&ok), Admission::Rich);

    // `fx/strobe@1` matches both `allowed` and `denied`; deny wins.
    let denied = ReferenceFacts {
        user_upload: false,
        filters: vec![FilterFacts {
            filter: fref("fx/strobe@1"),
            disguise: false,
            shader: None,
        }],
    };
    assert_eq!(
        policy.admit(&denied),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterDenied(fref("fx/strobe@1"))],
        }
    );

    // `fx-bypass@1` shares string prefix `fx` but not `fx/` so it must NOT match `fx/*`.
    let fam: FilterPattern = "fx/*".parse().unwrap();
    assert!(!fam.matches(&fref("fx-bypass@1")));
    let not_allowed = ReferenceFacts {
        user_upload: false,
        filters: vec![FilterFacts {
            filter: fref("fx-bypass@1"),
            disguise: false,
            shader: None,
        }],
    };
    assert_eq!(
        policy.admit(&not_allowed),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::FilterNotAllowed(fref("fx-bypass@1"))],
        }
    );
}

#[test]
fn fallback_rung_composition_combines_uploads_filters_and_max_rung() {
    let policy = PresentationPolicy::from_json(
        r#"{
            "assets": { "user_uploads": "deny", "max_rung": "glyph" },
            "shaders": { "enabled": true, "formats": [] }
        }"#,
    )
    .unwrap();

    let reference = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: fref("blur@1"),
            disguise: false,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };

    assert_eq!(
        policy.admit(&reference),
        Admission::Falls {
            to: Rung::Glyph,
            because: vec![
                Denial::MaxRung(Rung::Glyph),
                Denial::UserUploads,
                Denial::ShaderFormatNotEnabled(
                    fref("blur@1"),
                    ShaderFormat::ShadertoyGlslFragmentV1,
                ),
            ],
        }
    );
}

#[test]
fn shader_format_closed_registry_and_unknown_json_fields_fail_closed() {
    assert_eq!(
        "wgsl.untrusted/v1".parse::<ShaderFormat>(),
        Err(PolicyError::UnregisteredShaderFormat(
            "wgsl.untrusted/v1".to_owned()
        ))
    );
    assert!(
        PresentationPolicy::from_json(
            r#"{"shaders": {"enabled": true, "formats": ["wgsl.untrusted/v1"]}}"#
        )
        .is_err()
    );

    // Unknown top-level and nested fields are rejected by deny_unknown_fields.
    assert!(PresentationPolicy::from_json(r#"{"extra_section": {}}"#).is_err());
    assert!(PresentationPolicy::from_json(r#"{"assets": {"allow_all": true}}"#).is_err());
    assert!(PresentationPolicy::from_json(r#"{"filters": {"wildcard": true}}"#).is_err());
}

#[test]
fn validation_rejects_oversized_lists_and_control_chars_in_glyphs_and_cell_kinds() {
    assert!(matches!(Glyph::new(""), Err(PolicyError::InvalidGlyph(_))));
    assert!(matches!(
        Glyph::new(&"x".repeat(MAX_GLYPH_BYTES + 1)),
        Err(PolicyError::InvalidGlyph(_))
    ));
    assert!(matches!(
        Glyph::new("a\x1bb"),
        Err(PolicyError::InvalidGlyph(_))
    ));

    // Control characters or over-length cell kind keys fail validate().
    let mut bad_kind = PresentationPolicy::default();
    bad_kind
        .fallback
        .world_glyphs
        .insert("tree\n".to_owned(), Glyph::new("*").unwrap());
    assert!(matches!(
        bad_kind.validate(),
        Err(PolicyError::InvalidCellKind(_))
    ));

    let mut long_kind = PresentationPolicy::default();
    long_kind.fallback.world_glyphs.insert(
        "k".repeat(MAX_CELL_KIND_BYTES + 1),
        Glyph::new("*").unwrap(),
    );
    assert!(matches!(
        long_kind.validate(),
        Err(PolicyError::InvalidCellKind(_))
    ));

    // Exceeding MAX_POLICY_ENTRIES in filters.denied fails closed.
    let mut too_many = PresentationPolicy::default();
    for i in 0..=MAX_POLICY_ENTRIES {
        too_many
            .filters
            .denied
            .push(format!("f{i}@1").parse().unwrap());
    }
    assert_eq!(
        too_many.validate(),
        Err(PolicyError::TooManyEntries("filters.denied"))
    );
}

#[test]
fn policy_json_roundtrip_and_admit_ordering_are_deterministic() {
    let raw = r##"{
        "assets": { "user_uploads": "allow", "max_rung": "rich" },
        "filters": { "allowed": ["tint@1", "fx/*"], "denied": ["fx/strobe@1"], "disguise": "deny" },
        "shaders": { "enabled": true, "formats": ["shadertoy.glsl.fragment/v1"] },
        "fallback": { "world_glyphs": { "tree": "#" } }
    }"##;
    let parsed = PresentationPolicy::from_json(raw).unwrap();
    let serialized = serde_json::to_string(&parsed).unwrap();
    let reparsed = PresentationPolicy::from_json(&serialized).unwrap();
    assert_eq!(parsed, reparsed);
    assert!(reparsed.fallback.has_world_glyph("tree"));
    assert!(!reparsed.fallback.has_tileset());

    // Duplicate denied filters in reversed order yield identical sorted/deduped denials.
    let ref_a = ReferenceFacts {
        user_upload: false,
        filters: vec![
            FilterFacts {
                filter: fref("z@1"),
                disguise: true,
                shader: None,
            },
            FilterFacts {
                filter: fref("fx/strobe@1"),
                disguise: false,
                shader: None,
            },
            FilterFacts {
                filter: fref("z@1"),
                disguise: true,
                shader: None,
            },
        ],
    };
    let ref_b = ReferenceFacts {
        user_upload: false,
        filters: vec![
            FilterFacts {
                filter: fref("fx/strobe@1"),
                disguise: false,
                shader: None,
            },
            FilterFacts {
                filter: fref("z@1"),
                disguise: true,
                shader: None,
            },
        ],
    };
    assert_eq!(reparsed.admit(&ref_a), reparsed.admit(&ref_b));
}
