//! ABI.md drift audit (Run 263, 2027-01-02T04:31:11Z, model: Gemini [generic]):
//! Pure Rust host-side spec-derived table tests for `id_core::localization_bundle`.
//! Verified zero FFI exports or Roc platform ABI symbols (`roc-web-wasm`/`roc-world` ABI.md); no code drift.
//!
//! Spec-derived table tests for `id_core::localization_bundle`.
//!
//! Covers `L10N_BUNDLE_SCHEMA`, `publisher_id_for`, `SignedL10nBundle::sign` /
//! `verify`, `admit_bundle`, `locale_fallback_chain`, and `BundleError` matrix.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_core::localization::{CommunityOverlay, FLUENT_FORMAT_VERSION, MessageCatalog};
use id_core::localization_bundle::{
    BundleError, L10N_BUNDLE_SCHEMA, SignedL10nBundle, admit_bundle, locale_fallback_chain,
    publisher_id_for,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sample_catalog() -> MessageCatalog {
    MessageCatalog::new(
        "app.notes",
        "1.0.0",
        FLUENT_FORMAT_VERSION,
        "en-US",
        "greeting = Hello!\n",
        ["greeting".to_owned()].into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::new(),
    )
    .expect("valid catalog")
}

fn sample_overlay(publisher_id: String) -> CommunityOverlay {
    CommunityOverlay {
        overlay_id: "ov-es-mx-1".to_owned(),
        publisher_id,
        locale: "es-MX".to_owned(),
        app_release: "1.0.0".to_owned(),
        format_version: FLUENT_FORMAT_VERSION.to_owned(),
        source: "greeting = Hola!\n".to_owned(),
    }
}

#[test]
fn signed_bundle_sign_verify_and_admit_error_matrix() {
    assert_eq!(L10N_BUNDLE_SCHEMA, "id.l10n.bundle/1");

    let key = signing_key(5);
    let pub_id = publisher_id_for(&key.verifying_key());
    assert!(pub_id.starts_with("ed25519:"));

    let overlay = sample_overlay(pub_id.clone());

    // Empty app_id is refused.
    assert_eq!(
        SignedL10nBundle::sign("  ", overlay.clone(), &key),
        Err(BundleError::Empty("app_id"))
    );

    // Mismatched publisher_id is refused.
    let bad_pub_overlay = sample_overlay("ed25519:wrong".to_owned());
    assert!(matches!(
        SignedL10nBundle::sign("app.notes", bad_pub_overlay, &key),
        Err(BundleError::PublisherMismatch { .. })
    ));

    // Valid signature verifies and admits cleanly into matching catalog.
    let signed = SignedL10nBundle::sign("app.notes", overlay, &key).expect("sign bundle");
    let verified = signed.verify().expect("verify bundle");
    assert_eq!(verified.app_id, "app.notes");
    assert!(verified.bundle_id.starts_with("l10n:"));

    let catalog = sample_catalog();
    let admitted = admit_bundle(&catalog, &signed).expect("admit bundle");
    assert_eq!(admitted.bundle_id, verified.bundle_id);
    assert!(admitted.overlay.has_message("greeting"));

    // Wrong schema fails closed.
    let mut bad_schema = signed.clone();
    bad_schema.schema = "id.l10n.bundle/99".to_owned();
    assert_eq!(
        bad_schema.verify(),
        Err(BundleError::Schema("id.l10n.bundle/99".to_owned()))
    );

    // Tampered payload fails signature verification.
    let mut tampered = signed.clone();
    tampered.overlay.source = "greeting = Tampered!\n".to_owned();
    assert_eq!(tampered.verify(), Err(BundleError::Signature));

    // Bundle signed for a different app fails admission with WrongApp.
    let other_app = SignedL10nBundle::sign("app.other", sample_overlay(pub_id), &key)
        .expect("sign for other app");
    assert_eq!(
        admit_bundle(&catalog, &other_app).unwrap_err(),
        BundleError::WrongApp {
            expected: "app.notes".to_owned(),
            found: "app.other".to_owned(),
        }
    );
}

#[test]
fn locale_fallback_chain_specificity_table() {
    let cases: &[(&str, &[&str])] = &[
        ("es-MX", &["es-MX", "es"]),
        ("zh-Hant-TW", &["zh-Hant-TW", "zh-Hant", "zh"]),
        ("fr", &["fr"]),
    ];

    for &(requested, expected) in cases {
        let chain = locale_fallback_chain(requested).expect("valid locale tag");
        let rendered: Vec<String> = chain.iter().map(ToString::to_string).collect();
        let expected_vec: Vec<String> = expected.iter().map(|s| (*s).to_owned()).collect();
        assert_eq!(rendered, expected_vec, "requested={requested}");
    }

    assert!(locale_fallback_chain("not a valid locale!!!").is_err());
}
