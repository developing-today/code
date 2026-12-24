#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_filter::{Capability, Tier};
use id_core::presentation_policy::ShaderFormat;

#[test]
fn all_capability_variants_format_predictably() {
    assert_eq!(Capability::Raster.to_string(), "raster");
    assert_eq!(Capability::GpuFragment.to_string(), "gpu-fragment");
    assert_eq!(Capability::Animation.to_string(), "animation");
    assert_eq!(
        Capability::BlendMode("multiply".to_owned()).to_string(),
        "blend-mode:multiply"
    );
    assert_eq!(
        Capability::MinTier(Tier::Tier2).to_string(),
        "min-tier:Tier2"
    );
    assert_eq!(
        Capability::Shader(ShaderFormat::ShadertoyGlslFragmentV1).to_string(),
        "shader:shadertoy.glsl.fragment/v1"
    );
}
