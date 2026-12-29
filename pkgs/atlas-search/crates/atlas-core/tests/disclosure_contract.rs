//! Contract tests for `atlas_core::disclosure`.

use atlas_core::disclosure::{DisclosureContext, EXCLUDED_PERSONAL_LIFE_LABEL};
use atlas_core::filters::Sensitivity;

#[test]
fn disclosure_context_all_and_name_roundtrip() {
    assert_eq!(EXCLUDED_PERSONAL_LIFE_LABEL, "excluded_personal_life");
    let all = DisclosureContext::all();
    assert_eq!(all.len(), 4);

    for ctx in all {
        let name = ctx.name();
        assert_eq!(DisclosureContext::from_name(name), Some(ctx));
    }
    assert_eq!(DisclosureContext::from_name("unknown-context"), None);
}

#[test]
fn outbound_defaults_and_effective_ceiling_clamping() {
    assert_eq!(
        DisclosureContext::for_outbound(None),
        DisclosureContext::PublicSurface
    );
    assert_eq!(
        DisclosureContext::for_outbound(Some("unknown")),
        DisclosureContext::PublicSurface
    );
    assert_eq!(
        DisclosureContext::PublicSurface.effective_ceiling(Sensitivity::Private),
        DisclosureContext::PublicSurface.ceiling()
    );
}
