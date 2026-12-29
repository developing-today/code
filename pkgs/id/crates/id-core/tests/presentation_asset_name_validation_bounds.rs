//! Integration oracle verifying `AssetId::new` and `PartName::new` enforce
//! `[a-z0-9._-]`, leading alphanumeric, and `MAX_NAME_LEN == 64`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::presentation_asset::{AssetId, AssetRefError, MAX_NAME_LEN, PartName};

#[test]
fn asset_id_and_part_name_enforce_character_and_length_bounds() {
    assert_eq!(MAX_NAME_LEN, 64);
    let max_ok = "a".repeat(MAX_NAME_LEN);
    assert_eq!(AssetId::new(&max_ok).expect("64-char ok").as_str(), max_ok);
    assert!(PartName::new("cape_01.v-2").is_ok());

    let too_long = "a".repeat(MAX_NAME_LEN + 1);
    for bad in [
        "",
        "Upper",
        "-lead",
        ".lead",
        "a/b",
        "has space",
        too_long.as_str(),
    ] {
        assert_eq!(
            AssetId::new(bad),
            Err(AssetRefError::InvalidName(String::from(bad)))
        );
    }
}
