#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, Permit, PresentationPolicy, ReferenceFacts, Rung, ShaderFormat,
};

#[test]
fn permit_and_shader_flags_gate_independently() {
    let mut policy = PresentationPolicy::default();
    let flagged = FilterFacts {
        filter: "shape@1".parse::<FilterRef>().unwrap(),
        disguise: true,
        shader: None,
    };
    let r = ReferenceFacts {
        user_upload: false,
        filters: vec![flagged],
    };
    assert_eq!(
        policy.admit(&r),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::Disguise("shape@1".parse().unwrap())],
        }
    );

    policy.filters.disguise = Permit::Allow;
    assert_eq!(policy.admit(&r), Admission::Rich);

    let shader_filter = FilterFacts {
        filter: "fx/water@1".parse::<FilterRef>().unwrap(),
        disguise: false,
        shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
    };
    let sr = ReferenceFacts {
        user_upload: false,
        filters: vec![shader_filter],
    };
    assert_eq!(
        policy.admit(&sr),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::ShadersDisabled("fx/water@1".parse().unwrap())],
        }
    );

    policy.shaders.enabled = true;
    assert_eq!(
        policy.admit(&sr),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::ShaderFormatNotEnabled(
                "fx/water@1".parse().unwrap(),
                ShaderFormat::ShadertoyGlslFragmentV1,
            )],
        }
    );

    policy
        .shaders
        .formats
        .push(ShaderFormat::ShadertoyGlslFragmentV1);
    assert_eq!(policy.admit(&sr), Admission::Rich);
}

#[test]
fn single_filter_can_accumulate_multiple_denial_reasons() {
    let policy = PresentationPolicy::from_json(r#"{"filters":{"denied":["fx/*"]}}"#).unwrap();
    let f: FilterRef = "fx/mask@1".parse().unwrap();
    let r = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: f.clone(),
            disguise: true,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };
    assert_eq!(
        policy.admit(&r),
        Admission::Falls {
            to: Rung::Static,
            because: vec![
                Denial::FilterDenied(f.clone()),
                Denial::Disguise(f.clone()),
                Denial::ShadersDisabled(f),
            ],
        }
    );
}
