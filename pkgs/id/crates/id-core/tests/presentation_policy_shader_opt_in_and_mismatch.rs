#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, PresentationPolicy, ReferenceFacts, Rung, ShaderFormat,
};

#[test]
fn shader_opt_in_admits_enabled_format_and_denies_missing_format() {
    let shader_filter: FilterRef = "fx/wave@1".parse().unwrap();
    let reference = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: shader_filter.clone(),
            disguise: false,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };

    let opted_in = PresentationPolicy::from_json(
        r#"{"shaders":{"enabled":true,"formats":["shadertoy.glsl.fragment/v1"]}}"#,
    )
    .unwrap();
    assert_eq!(opted_in.admit(&reference), Admission::Rich);

    let enabled_without_format =
        PresentationPolicy::from_json(r#"{"shaders":{"enabled":true}}"#).unwrap();
    assert_eq!(
        enabled_without_format.admit(&reference),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::ShaderFormatNotEnabled(
                shader_filter,
                ShaderFormat::ShadertoyGlslFragmentV1,
            )],
        }
    );
}
