//! Host-side Rust validation tests for `id_core::presentation_asset::PartName`.
//! Operates above the Wasm32 guest ABI (`pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::presentation_asset::{AssetRefError, MAX_NAME_LEN, PartName};

#[test]
fn part_name_validates_orders_and_roundtrips_json() {
    let cape = PartName::new("cape").unwrap();
    let aura = PartName::new("aura.glow_1-a").unwrap();
    let set: BTreeSet<PartName> = [cape.clone(), aura].into_iter().collect();
    let ordered: Vec<&str> = set.iter().map(PartName::as_str).collect();
    assert_eq!(ordered, vec!["aura.glow_1-a", "cape"]);

    let json = serde_json::to_string(&cape).unwrap();
    assert_eq!(json, r#""cape""#);
    let parsed: PartName = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, cape);
}

#[test]
fn part_name_rejects_invalid_and_overlong_names() {
    let over = "p".repeat(MAX_NAME_LEN + 1);
    for bad in ["", "Cape", "a/b", ".part", over.as_str()] {
        assert_eq!(
            PartName::new(bad),
            Err(AssetRefError::InvalidName(bad.to_owned()))
        );
        let json = serde_json::to_string(bad).unwrap();
        assert!(serde_json::from_str::<PartName>(&json).is_err());
    }
}
