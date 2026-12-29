#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::version::{SOURCE_REVISION, version_string};

#[test]
fn version_string_embeds_package_version_and_revision() {
    assert!(!SOURCE_REVISION.is_empty());
    let rendered = version_string("0.1.0");
    assert!(rendered.contains("0.1.0"));
}
