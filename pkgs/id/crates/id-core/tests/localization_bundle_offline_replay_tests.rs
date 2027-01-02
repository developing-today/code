//! Offline-replay verification tests for [`id_core::localization_bundle`]
//! (Refs #22934, Refs #21857).
//!
//! Covers defensive wire-replay invariants for [`SignedL10nBundle`],
//! [`admit_bundle`], [`locale_fallback_chain`], and [`resolve_with_fallback`]:
//! unknown-field JSON smuggling rejection, length-prefixed preimage boundary
//! separation, strict lowercase hex and empty `app_id` enforcement, cross-release
//! and undeclared-variable admission gates, deterministic `bundle_id` invariance
//! across re-serialization, and locale fallback isolation.

use std::collections::BTreeSet;
use std::error::Error;

use ed25519_dalek::SigningKey;
use id_core::localization::{
    CommunityOverlay, FLUENT_FORMAT_VERSION, LocalizationError, MessageArguments, MessageCatalog,
    MessageProvenance, ResolutionStatus,
};
use id_core::localization_bundle::{
    BundleError, L10N_BUNDLE_SCHEMA, SignedL10nBundle, admit_bundle, locale_fallback_chain,
    publisher_id_for, resolve_with_fallback,
};

type TestResult = Result<(), Box<dyn Error>>;

fn sample_catalog() -> Result<MessageCatalog, LocalizationError> {
    MessageCatalog::new(
        "checklist",
        "0.1.0",
        FLUENT_FORMAT_VERSION,
        "en",
        "empty-state = No items yet\ndone-label = Done\nadd-action = Add item\n",
        BTreeSet::from(["empty-state".to_owned(), "done-label".to_owned()]),
        BTreeSet::from(["add-action".to_owned()]),
    )
}

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_overlay(
    key: &SigningKey,
    overlay_id: &str,
    locale: &str,
    app_release: &str,
    source: &str,
) -> CommunityOverlay {
    CommunityOverlay {
        overlay_id: overlay_id.to_owned(),
        publisher_id: publisher_id_for(&key.verifying_key()),
        locale: locale.to_owned(),
        app_release: app_release.to_owned(),
        format_version: FLUENT_FORMAT_VERSION.to_owned(),
        source: source.to_owned(),
    }
}

#[test]
fn offline_replay_rejects_smuggled_unknown_json_fields_in_signed_bundle() -> TestResult {
    let key = signing_key(11);
    let overlay = make_overlay(
        &key,
        "checklist-fr",
        "fr",
        "0.1.0",
        "empty-state = Aucun element\n",
    );
    let signed = SignedL10nBundle::sign("checklist", overlay, &key)?;
    let mut value = serde_json::to_value(&signed)?;
    let Some(obj) = value.as_object_mut() else {
        return Err("serialized SignedL10nBundle was not a JSON object".into());
    };

    for smuggled_key in ["replay_nonce", "skip_signature", "trusted_publisher"] {
        let mut tampered = obj.clone();
        tampered.insert(smuggled_key.to_owned(), serde_json::Value::Bool(true));
        let json = serde_json::to_string(&tampered)?;
        let decoded = serde_json::from_str::<SignedL10nBundle>(&json);
        assert!(
            decoded.is_err(),
            "SignedL10nBundle must reject smuggled field {smuggled_key:?}"
        );
    }
    Ok(())
}

#[test]
fn offline_replay_preimage_length_prefix_prevents_field_boundary_ambiguity() -> TestResult {
    let key = signing_key(12);
    let overlay_a = make_overlay(&key, "a:b", "fr", "0.1.0", "empty-state = Aucun\n");
    let overlay_b = make_overlay(&key, ":b", "fr", "0.1.0", "empty-state = Aucun\n");

    let bundle_a = SignedL10nBundle::sign("app", overlay_a, &key)?;
    let bundle_b = SignedL10nBundle::sign("appa", overlay_b, &key)?;

    let verified_a = bundle_a.verify()?;
    let verified_b = bundle_b.verify()?;
    assert_ne!(
        verified_a.bundle_id, verified_b.bundle_id,
        "length-prefixed preimage must separate adjacent fields"
    );

    let mut replayed = bundle_b;
    replayed.signature = bundle_a.signature;
    assert_eq!(replayed.verify(), Err(BundleError::Signature));
    Ok(())
}

#[test]
fn offline_replay_enforces_strict_lowercase_hex_and_empty_app_id_guards() -> TestResult {
    let key = signing_key(13);
    let overlay = make_overlay(&key, "ov-1", "fr", "0.1.0", "empty-state = Vide\n");

    assert_eq!(
        SignedL10nBundle::sign("   ", overlay.clone(), &key),
        Err(BundleError::Empty("app_id"))
    );

    let signed = SignedL10nBundle::sign("checklist", overlay, &key)?;

    let mut blank_app = signed.clone();
    blank_app.app_id = "\t \n".to_owned();
    assert_eq!(blank_app.verify(), Err(BundleError::Empty("app_id")));

    let mut upper_key = signed.clone();
    upper_key.publisher_key = upper_key.publisher_key.to_uppercase();
    assert_eq!(
        upper_key.verify(),
        Err(BundleError::Malformed("publisher_key"))
    );

    let mut upper_sig = signed.clone();
    upper_sig.signature = upper_sig.signature.to_uppercase();
    assert_eq!(upper_sig.verify(), Err(BundleError::Malformed("signature")));

    let mut wrong_schema = signed;
    wrong_schema.schema = format!("{L10N_BUNDLE_SCHEMA}-tampered");
    assert_eq!(
        wrong_schema.verify(),
        Err(BundleError::Schema(format!(
            "{L10N_BUNDLE_SCHEMA}-tampered"
        )))
    );
    Ok(())
}

#[test]
fn offline_replay_blocks_cross_release_and_undeclared_variable_overlays_on_admission() -> TestResult
{
    let catalog = sample_catalog()?;
    let key = signing_key(14);

    let stale_release = SignedL10nBundle::sign(
        "checklist",
        make_overlay(&key, "ov-stale", "fr", "0.0.9", "empty-state = Vide\n"),
        &key,
    )?;
    assert!(matches!(
        admit_bundle(&catalog, &stale_release),
        Err(BundleError::Overlay(LocalizationError::InvalidOverlay(_)))
    ));

    let protected = SignedL10nBundle::sign(
        "checklist",
        make_overlay(&key, "ov-prot", "fr", "0.1.0", "add-action = Ajouter\n"),
        &key,
    )?;
    assert_eq!(
        admit_bundle(&catalog, &protected).err(),
        Some(BundleError::Overlay(LocalizationError::ProtectedMessage(
            "add-action".to_owned()
        )))
    );

    let undeclared_var = SignedL10nBundle::sign(
        "checklist",
        make_overlay(
            &key,
            "ov-var",
            "fr",
            "0.1.0",
            "empty-state = Vide { $injected }\n",
        ),
        &key,
    )?;
    assert_eq!(
        admit_bundle(&catalog, &undeclared_var).err(),
        Some(BundleError::Overlay(
            LocalizationError::UndeclaredVariable {
                message: "empty-state".to_owned(),
                variable: "injected".to_owned(),
            }
        ))
    );
    Ok(())
}

#[test]
fn offline_replay_bundle_id_is_deterministic_across_json_replays_and_key_isolated() -> TestResult {
    let key_a = signing_key(15);
    let key_b = signing_key(16);

    let bundle_a = SignedL10nBundle::sign(
        "checklist",
        make_overlay(&key_a, "ov-det", "fr", "0.1.0", "empty-state = Vide\n"),
        &key_a,
    )?;
    let bundle_b = SignedL10nBundle::sign(
        "checklist",
        make_overlay(&key_b, "ov-det", "fr", "0.1.0", "empty-state = Vide\n"),
        &key_b,
    )?;

    let wire = serde_json::to_string(&bundle_a)?;
    let replayed: SignedL10nBundle = serde_json::from_str(&wire)?;
    let verified_first = bundle_a.verify()?;
    let verified_second = replayed.verify()?;
    assert_eq!(verified_first.bundle_id, verified_second.bundle_id);
    assert!(verified_first.bundle_id.starts_with("l10n:"));
    assert_eq!(verified_first.bundle_id.len(), "l10n:".len() + 64);

    let verified_b = bundle_b.verify()?;
    assert_ne!(
        verified_first.bundle_id, verified_b.bundle_id,
        "distinct publishers must yield distinct bundle IDs"
    );

    let mut cross_signed = bundle_a;
    cross_signed.signature = bundle_b.signature;
    assert_eq!(cross_signed.verify(), Err(BundleError::Signature));
    Ok(())
}

#[test]
fn offline_replay_fallback_chain_isolates_unrelated_locales_and_preserves_provenance() -> TestResult
{
    let catalog = sample_catalog()?;
    let key = signing_key(17);

    let chain: Vec<String> = locale_fallback_chain("sr-Latn-RS")?
        .into_iter()
        .map(|tag| tag.to_string())
        .collect();
    assert_eq!(chain, vec!["sr-Latn-RS", "sr-Latn", "sr"]);

    let fr_bundle = SignedL10nBundle::sign(
        "checklist",
        make_overlay(&key, "ov-fr", "fr", "0.1.0", "empty-state = Aucun\n"),
        &key,
    )?;
    let fr_admitted = admit_bundle(&catalog, &fr_bundle)?;
    let overlays = [&fr_admitted.overlay];
    let empty_args = MessageArguments::new();

    let es_res = resolve_with_fallback(&catalog, "es", &overlays, "empty-state", &empty_args)?;
    assert_eq!(es_res.text, "No items yet");
    assert_eq!(es_res.resolved_locale, "en");
    assert_eq!(es_res.status, ResolutionStatus::UnsupportedLocaleFallback);

    let fr_missing = resolve_with_fallback(&catalog, "fr", &overlays, "done-label", &empty_args)?;
    assert_eq!(fr_missing.text, "Done");
    assert_eq!(fr_missing.resolved_locale, "en");
    assert_eq!(fr_missing.status, ResolutionStatus::MissingMessageFallback);

    let fr_hit = resolve_with_fallback(&catalog, "fr", &overlays, "empty-state", &empty_args)?;
    assert_eq!(fr_hit.text, "Aucun");
    assert_eq!(fr_hit.status, ResolutionStatus::CommunityOverlay);
    assert!(matches!(
        fr_hit.provenance,
        MessageProvenance::Community { ref overlay_id, .. } if overlay_id == "ov-fr"
    ));

    let bad_tag = resolve_with_fallback(&catalog, "!!!", &overlays, "empty-state", &empty_args)?;
    assert_eq!(bad_tag.text, "No items yet");
    assert_eq!(bad_tag.status, ResolutionStatus::UnsupportedLocaleFallback);
    Ok(())
}
