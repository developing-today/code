#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetRefError, FilterRef};

#[test]
fn filter_ref_parses_family_paths_and_roundtrips_json() {
    let f: FilterRef = "fx/glow/soft@12".parse().unwrap();
    assert_eq!(f.name.as_str(), "fx/glow/soft");
    assert_eq!(f.version, 12);
    assert_eq!(f.to_string(), "fx/glow/soft@12");

    let json = serde_json::to_string(&f).unwrap();
    assert_eq!(json, r#""fx/glow/soft@12""#);
    let decoded: FilterRef = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, f);
}

#[test]
fn filter_ref_rejects_missing_version_bad_version_and_bad_name() {
    assert_eq!(
        "fx/tint".parse::<FilterRef>(),
        Err(AssetRefError::MissingRevision("fx/tint".to_owned()))
    );
    assert_eq!(
        "fx/tint@0".parse::<FilterRef>(),
        Err(AssetRefError::InvalidRevision("0".to_owned()))
    );
    assert_eq!(
        "fx/tint@02".parse::<FilterRef>(),
        Err(AssetRefError::InvalidRevision("02".to_owned()))
    );
    assert_eq!(
        "fx//tint@1".parse::<FilterRef>(),
        Err(AssetRefError::InvalidName("fx//tint".to_owned()))
    );
}
