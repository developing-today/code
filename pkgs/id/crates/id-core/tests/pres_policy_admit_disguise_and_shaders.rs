#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, Permit, PresentationPolicy, ReferenceFacts, Rung, ShaderFormat,
};

#[test]
fn disguise_and_shader_denials_and_opt_in_admission() {
    let filter_ref = "fx/cloak@1".parse().unwrap();
    let reference = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: filter_ref,
            disguise: true,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };

    let mut policy = PresentationPolicy::default();
    assert_eq!(
        policy.admit(&reference),
        Admission::Falls {
            to: Rung::Static,
            because: vec![
                Denial::Disguise("fx/cloak@1".parse().unwrap()),
                Denial::ShadersDisabled("fx/cloak@1".parse().unwrap()),
            ],
        }
    );

    policy.filters.disguise = Permit::Allow;
    policy.shaders.enabled = true;
    assert_eq!(
        policy.admit(&reference),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::ShaderFormatNotEnabled(
                "fx/cloak@1".parse().unwrap(),
                ShaderFormat::ShadertoyGlslFragmentV1,
            )],
        }
    );

    policy
        .shaders
        .formats
        .push(ShaderFormat::ShadertoyGlslFragmentV1);
    assert_eq!(policy.admit(&reference), Admission::Rich);
}
