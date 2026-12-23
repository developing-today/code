#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, PresentationPolicy, ReferenceFacts, Rung, ShaderFormat,
};

#[test]
fn disguise_allow_admits_plain_disguise_but_still_denies_disabled_shader() {
    let policy =
        PresentationPolicy::from_json(r#"{"filters":{"disguise":"allow"}}"#).unwrap();

    let plain_disguise = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: "mask@1".parse().unwrap(),
            disguise: true,
            shader: None,
        }],
    };
    assert_eq!(policy.admit(&plain_disguise), Admission::Rich);

    let shader_disguise_ref: FilterRef = "cloak-fx@1".parse().unwrap();
    let shader_disguise = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: shader_disguise_ref.clone(),
            disguise: true,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };
    assert_eq!(
        policy.admit(&shader_disguise),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::ShadersDisabled(shader_disguise_ref)],
        }
    );
}
