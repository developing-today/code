//! Contract tests for signed localization bundles and BCP-47 fallback chains (`#22934`, `#21857`).
//!
//! Exercises `id_core::localization_bundle`: Ed25519 publisher binding,
//! `SignedL10nBundle::sign` / `verify`, tamper refusal, schema/empty checks,
//! and `locale_fallback_chain` specificity ordering.

use ed25519_dalek::SigningKey;
use id_core::localization::CommunityOverlay;
use id_core::localization_bundle::{
    BundleError, L10N_BUNDLE_SCHEMA, SignedL10nBundle, locale_fallback_chain, publisher_id_for,
};

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn overlay_for(key: &SigningKey, locale: &str) -> CommunityOverlay {
    CommunityOverlay {
        overlay_id: "ov-1".to_owned(),
        publisher_id: publisher_id_for(&key.verifying_key()),
        locale: locale.to_owned(),
        app_release: "1.0.0".to_owned(),
        format_version: "fluent/1".to_owned(),
        source: "hello = Bonjour\n".to_owned(),
    }
}

#[test]
fn signed_bundle_verifies_and_detects_tampering_or_publisher_mismatch() -> Result<(), String> {
    let key = signing_key(7);
    let other_key = signing_key(9);

    let pub_id = publisher_id_for(&key.verifying_key());
    assert!(pub_id.starts_with("ed25519:"));
    assert_eq!(pub_id.len(), "ed25519:".len() + 64);

    let overlay = overlay_for(&key, "fr-CA");
    let bundle = SignedL10nBundle::sign("checklist", overlay.clone(), &key)
        .map_err(|err| format!("sign failed: {err}"))?;
    assert_eq!(bundle.schema, L10N_BUNDLE_SCHEMA);

    let verified = bundle
        .verify()
        .map_err(|err| format!("verify failed: {err}"))?;
    assert_eq!(verified.app_id, "checklist");
    assert_eq!(verified.publisher_key, *key.verifying_key().as_bytes());
    assert!(verified.bundle_id.starts_with("l10n:"));
    assert_eq!(verified.bundle_id.len(), "l10n:".len() + 64);

    // Tampering with overlay content invalidates signature.
    let mut tampered = bundle.clone();
    tampered.overlay.source = "hello = Salut\n".to_owned();
    assert_eq!(tampered.verify(), Err(BundleError::Signature));

    // Wrong schema refused.
    let mut bad_schema = bundle.clone();
    bad_schema.schema = "id.l10n.bundle/99".to_owned();
    assert_eq!(
        bad_schema.verify(),
        Err(BundleError::Schema("id.l10n.bundle/99".to_owned()))
    );

    // Empty app_id refused at sign time.
    assert_eq!(
        SignedL10nBundle::sign("   ", overlay.clone(), &key),
        Err(BundleError::Empty("app_id"))
    );

    // Signing an overlay whose publisher_id belongs to another key is refused.
    assert!(matches!(
        SignedL10nBundle::sign("checklist", overlay, &other_key),
        Err(BundleError::PublisherMismatch { .. })
    ));
    Ok(())
}

#[test]
fn locale_fallback_chain_strips_variants_region_and_script_in_order() -> Result<(), String> {
    let chain = locale_fallback_chain("sr-Latn-RS")
        .map_err(|err| format!("locale_fallback_chain failed: {err}"))?;
    let tags: Vec<String> = chain.iter().map(|id| format!("{id}")).collect();
    assert_eq!(tags, vec!["sr-Latn-RS", "sr-Latn", "sr"]);

    let simple = locale_fallback_chain("en-US")
        .map_err(|err| format!("en-US chain failed: {err}"))?;
    let simple_tags: Vec<String> = simple.iter().map(|id| format!("{id}")).collect();
    assert_eq!(simple_tags, vec!["en-US", "en"]);

    let bare = locale_fallback_chain("ja")
        .map_err(|err| format!("ja chain failed: {err}"))?;
    let bare_tags: Vec<String> = bare.iter().map(|id| format!("{id}")).collect();
    assert_eq!(bare_tags, vec!["ja"]);

    assert!(locale_fallback_chain("not a locale!!!").is_err());
    Ok(())
}
