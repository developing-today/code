//! Spec-derived table tests for `id_core::localization`.
//!
//! Covers `FLUENT_FORMAT_VERSION`, `MessageCatalog::new`, `validate_overlay`,
//! `resolve`, `ResolutionStatus`, and `LocalizationError` fail-closed rules.

use std::collections::BTreeSet;

use id_core::localization::{
    CommunityOverlay, FLUENT_FORMAT_VERSION, LocalizationError, MessageArgument, MessageArguments,
    MessageCatalog, ResolutionStatus,
};

fn base_catalog() -> Result<MessageCatalog, String> {
    let base_ftl = "greeting = Hello, { $name }!\nfarewell = Goodbye.\naction-delete = Delete\n";
    let translatable: BTreeSet<String> = ["greeting", "farewell"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let protected: BTreeSet<String> = ["action-delete"].into_iter().map(str::to_owned).collect();

    MessageCatalog::new(
        "app.notes",
        "1.0.0",
        FLUENT_FORMAT_VERSION,
        "en-US",
        base_ftl,
        translatable,
        protected,
    )
    .map_err(|error| format!("valid base catalog: {error:?}"))
}

#[test]
fn resolution_status_helper_table() {
    let cases = [
        (ResolutionStatus::PackagedBase, false, false),
        (ResolutionStatus::CommunityOverlay, false, true),
        (ResolutionStatus::MissingMessageFallback, true, false),
        (ResolutionStatus::UnsupportedLocaleFallback, true, false),
    ];
    for (status, is_fallback, used_overlay) in cases {
        assert_eq!(status.is_fallback(), is_fallback);
        assert_eq!(status.used_overlay(), used_overlay);
    }
}

#[test]
fn catalog_constructor_rejects_conflicting_and_bad_format_inputs() -> Result<(), String> {
    let catalog = base_catalog()?;
    assert_eq!(catalog.app_id(), "app.notes");
    assert_eq!(catalog.app_release(), "1.0.0");
    assert_eq!(catalog.format_version(), FLUENT_FORMAT_VERSION);
    assert_eq!(catalog.translatable_count(), 2);
    assert_eq!(catalog.protected_count(), 1);

    // Overlap between translatable and protected sets fails closed.
    let overlap = MessageCatalog::new(
        "app.notes",
        "1.0.0",
        FLUENT_FORMAT_VERSION,
        "en-US",
        "greeting = Hello\n",
        ["greeting".to_owned()].into_iter().collect(),
        ["greeting".to_owned()].into_iter().collect(),
    );
    let overlap_error = match overlap {
        Err(error) => error,
        Ok(_) => return Err("overlapping message classes were accepted".to_owned()),
    };
    assert_eq!(
        overlap_error,
        LocalizationError::ConflictingMessageClass("greeting".to_owned())
    );

    // Wrong format version fails closed.
    let bad_fmt = MessageCatalog::new(
        "app.notes",
        "1.0.0",
        "fluent/99",
        "en-US",
        "greeting = Hello\n",
        ["greeting".to_owned()].into_iter().collect(),
        BTreeSet::new(),
    );
    assert!(matches!(bad_fmt, Err(LocalizationError::InvalidOverlay(_))));
    Ok(())
}

#[test]
fn overlay_validation_and_resolution_fallback_matrix() -> Result<(), String> {
    let catalog = base_catalog()?;

    // Valid partial Spanish overlay (translates greeting, omits farewell).
    let es_overlay = CommunityOverlay {
        overlay_id: "ov-es-1".to_owned(),
        publisher_id: "ed25519:pub1".to_owned(),
        locale: "es".to_owned(),
        app_release: "1.0.0".to_owned(),
        format_version: FLUENT_FORMAT_VERSION.to_owned(),
        source: "greeting = Hola, { $name }!\n".to_owned(),
    };
    let validated = catalog
        .validate_overlay(es_overlay)
        .map_err(|error| format!("valid partial overlay: {error:?}"))?;
    assert_eq!(validated.message_count(), 1);
    assert!(validated.has_message("greeting"));
    assert!(!validated.has_message("farewell"));

    let mut args = MessageArguments::new();
    args.insert("name".to_owned(), MessageArgument::Text("Ada".to_owned()));

    // Base locale resolves via PackagedBase.
    let base_msg = catalog
        .resolve("en-US", None, "greeting", &args)
        .map_err(|error| format!("resolve base: {error:?}"))?;
    assert_eq!(base_msg.status, ResolutionStatus::PackagedBase);
    assert!(!base_msg.is_fallback());
    assert!(!base_msg.used_overlay());

    // Spanish with matching overlay resolves via CommunityOverlay.
    let es_msg = catalog
        .resolve("es", Some(&validated), "greeting", &args)
        .map_err(|error| format!("resolve es overlay: {error:?}"))?;
    assert_eq!(es_msg.status, ResolutionStatus::CommunityOverlay);
    assert!(es_msg.used_overlay());
    assert!(es_msg.provenance.is_community());

    // Missing key in overlay falls back with MissingMessageFallback.
    let missing_msg = catalog
        .resolve("es", Some(&validated), "farewell", &MessageArguments::new())
        .map_err(|error| format!("resolve missing key fallback: {error:?}"))?;
    assert_eq!(missing_msg.status, ResolutionStatus::MissingMessageFallback);
    assert!(missing_msg.is_fallback());

    // Unsupported locale with no matching overlay uses UnsupportedLocaleFallback.
    let fr_msg = catalog
        .resolve("fr", Some(&validated), "farewell", &MessageArguments::new())
        .map_err(|error| format!("resolve unsupported locale fallback: {error:?}"))?;
    assert_eq!(fr_msg.status, ResolutionStatus::UnsupportedLocaleFallback);

    // Overlay attempting to translate a protected message fails closed.
    let protected_attempt = CommunityOverlay {
        overlay_id: "ov-bad-1".to_owned(),
        publisher_id: "ed25519:pub1".to_owned(),
        locale: "es".to_owned(),
        app_release: "1.0.0".to_owned(),
        format_version: FLUENT_FORMAT_VERSION.to_owned(),
        source: "action-delete = Borrar\n".to_owned(),
    };
    let protected_error = match catalog.validate_overlay(protected_attempt) {
        Err(error) => error,
        Ok(_) => return Err("protected message was accepted from an overlay".to_owned()),
    };
    assert_eq!(
        protected_error,
        LocalizationError::ProtectedMessage("action-delete".to_owned())
    );

    // Unknown message ID fails closed on resolve.
    let unknown_message_error = match catalog.resolve(
        "en-US",
        None,
        "does-not-exist",
        &MessageArguments::new(),
    ) {
        Err(error) => error,
        Ok(_) => return Err("unknown message ID was accepted".to_owned()),
    };
    assert_eq!(
        unknown_message_error,
        LocalizationError::UnknownMessage("does-not-exist".to_owned())
    );
    Ok(())
}
