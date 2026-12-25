#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::presentation_asset::{AssetId, AssetRefError, MAX_NAME_LEN};

#[test]
fn asset_id_accepts_valid_names_and_exact_max_len() {
    assert_eq!(MAX_NAME_LEN, 64);
    for ok in ["a", "0", "hero-sprite_v1.2", "9lives.0_a-b"] {
        let id = AssetId::new(ok).unwrap();
        assert_eq!(id.as_str(), ok);
        assert_eq!(id.to_string(), ok);
        let back: String = id.clone().into();
        assert_eq!(back, ok);
        assert_eq!(AssetId::try_from(back).unwrap(), id);
    }

    let exact = "a".repeat(MAX_NAME_LEN);
    assert!(AssetId::new(&exact).is_ok());
}

#[test]
fn asset_id_rejects_empty_overlong_uppercase_slash_and_leading_punct() {
    let over = "a".repeat(MAX_NAME_LEN + 1);
    let bad_inputs = [
        "",
        over.as_str(),
        "Hero",
        "-hero",
        "_hero",
        ".hero",
        "hero/cape",
        "hero cape",
        "hero@1",
    ];
    for bad in bad_inputs {
        assert_eq!(
            AssetId::new(bad),
            Err(AssetRefError::InvalidName(bad.to_owned())),
            "{bad:?} should be rejected"
        );
    }
}
