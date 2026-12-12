#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetRef, AssetRefError};

#[test]
fn asset_ref_parses_min_and_max_revisions_and_roundtrips() {
    let r1: AssetRef = "hero@1".parse().unwrap();
    assert_eq!(r1.id.as_str(), "hero");
    assert_eq!(r1.revision, 1);
    assert_eq!(r1.to_string(), "hero@1");
    let s: String = r1.clone().into();
    assert_eq!(AssetRef::try_from(s).unwrap(), r1);

    let max_text = format!("hero@{}", u32::MAX);
    let rmax: AssetRef = max_text.parse().unwrap();
    assert_eq!(rmax.revision, u32::MAX);
    assert_eq!(rmax.to_string(), max_text);
}

#[test]
fn asset_ref_classifies_missing_invalid_revision_and_invalid_name() {
    assert_eq!(
        "hero".parse::<AssetRef>(),
        Err(AssetRefError::MissingRevision("hero".to_owned()))
    );

    for bad_rev in ["", "0", "01", "+1", "-1", "abc", "4294967296"] {
        let input = format!("hero@{bad_rev}");
        assert_eq!(
            input.parse::<AssetRef>(),
            Err(AssetRefError::InvalidRevision(bad_rev.to_owned())),
            "{input:?}"
        );
    }

    assert_eq!(
        "a@b@1".parse::<AssetRef>(),
        Err(AssetRefError::InvalidName("a@b".to_owned()))
    );
    assert_eq!(
        "fx/glow@1".parse::<AssetRef>(),
        Err(AssetRefError::InvalidName("fx/glow".to_owned()))
    );
}
