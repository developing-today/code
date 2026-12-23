#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::FilterRef;
use id_core::presentation_policy::{
    Admission, Denial, FilterFacts, Permit, PresentationPolicy, ReferenceFacts, Rung, ShaderFormat,
};

fn filter_ref(text: &str) -> FilterRef {
    text.parse().unwrap()
}

#[test]
fn default_policy_admits_plain_and_denies_shader_and_disguise() {
    let policy = PresentationPolicy::default();
    assert_eq!(policy.assets.user_uploads, Permit::Allow);
    assert_eq!(policy.assets.max_rung, Rung::Rich);
    assert_eq!(policy.filters.disguise, Permit::Deny);
    assert!(!policy.shaders.enabled);

    let plain = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: filter_ref("tint@1"),
            disguise: false,
            shader: None,
        }],
    };
    assert_eq!(policy.admit(&plain), Admission::Rich);

    let shader = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: filter_ref("fx/sparkle@1"),
            disguise: false,
            shader: Some(ShaderFormat::ShadertoyGlslFragmentV1),
        }],
    };
    assert_eq!(
        policy.admit(&shader),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::ShadersDisabled(filter_ref("fx/sparkle@1"))],
        }
    );

    let disguise = ReferenceFacts {
        user_upload: true,
        filters: vec![FilterFacts {
            filter: filter_ref("cloak@2"),
            disguise: true,
            shader: None,
        }],
    };
    assert_eq!(
        policy.admit(&disguise),
        Admission::Falls {
            to: Rung::Static,
            because: vec![Denial::Disguise(filter_ref("cloak@2"))],
        }
    );
}
