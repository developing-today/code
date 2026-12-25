//! The packaged Checklist texts exercise the public, release-bound resolver.
#![allow(clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::localization::{
    CommunityOverlay, FLUENT_FORMAT_VERSION, LocalizationError, MessageArgument, MessageArguments,
    MessageCatalog, MessageProvenance, ResolutionStatus,
};
use serde::Deserialize;

const MANIFEST: &str = include_str!("../../../apps/checklist/app.toml");
const META: &str = include_str!("../../../apps/checklist/locales/catalogue.json");
const BASE: &str = include_str!("../../../apps/checklist/locales/en-US.ftl");
const ARABIC: &str = include_str!("../../../apps/checklist/locales/ar.example.ftl");

#[derive(Deserialize)]
struct Catalogue {
    app_id: String,
    app_release: String,
    format_version: String,
    base_locale: String,
    translatable_ids: BTreeSet<String>,
    protected_ids: BTreeSet<String>,
    example_overlay: ExampleOverlay,
}

#[derive(Deserialize)]
struct ExampleOverlay {
    overlay_id: String,
    publisher_id: String,
    locale: String,
}

fn catalogue() -> (MessageCatalog, CommunityOverlay) {
    let metadata: Catalogue = serde_json::from_str(META).expect("packaged catalogue metadata");
    let app = MANIFEST
        .split("[program]")
        .next()
        .expect("packaged app header");
    assert!(
        app.lines()
            .any(|line| line == format!("id = {:?}", metadata.app_id))
    );
    assert!(
        app.lines()
            .any(|line| line == format!("version = {:?}", metadata.app_release))
    );
    assert_eq!(metadata.format_version, FLUENT_FORMAT_VERSION);

    let overlay = CommunityOverlay {
        overlay_id: metadata.example_overlay.overlay_id,
        publisher_id: metadata.example_overlay.publisher_id,
        locale: metadata.example_overlay.locale,
        app_release: metadata.app_release.clone(),
        format_version: metadata.format_version.clone(),
        source: ARABIC.to_owned(),
    };
    let catalog = MessageCatalog::new(
        metadata.app_id,
        metadata.app_release,
        metadata.format_version,
        &metadata.base_locale,
        BASE,
        metadata.translatable_ids,
        metadata.protected_ids,
    )
    .expect("packaged Checklist catalog");
    (catalog, overlay)
}

#[test]
fn checklist_package_formats_the_selected_locale_and_preserves_fallbacks() {
    let (catalog, example) = catalogue();
    let overlay = catalog
        .validate_overlay(example.clone())
        .expect("Arabic example");
    let args = MessageArguments::from([
        ("count".to_owned(), MessageArgument::Number(2)),
        (
            "name".to_owned(),
            MessageArgument::Text("Long #1 / café".to_owned()),
        ),
    ]);
    let count = catalog
        .resolve("ar", Some(&overlay), "checklist-item-count", &args)
        .expect("Arabic plural");
    assert_eq!(count.text, "عنصران");
    assert_eq!(
        count.provenance,
        MessageProvenance::Community {
            overlay_id: example.overlay_id,
            publisher_id: example.publisher_id,
            app_release: example.app_release,
            format_version: example.format_version,
            locale: "ar".to_owned(),
        }
    );
    let title = catalog
        .resolve("ar", Some(&overlay), "checklist-title", &args)
        .expect("Arabic title");
    assert!(title.text.contains("Long #1 / café"));

    for (locale, overlay, expected) in [
        (
            "ar",
            Some(&overlay),
            ResolutionStatus::MissingMessageFallback,
        ),
        ("fr-CA", None, ResolutionStatus::UnsupportedLocaleFallback),
    ] {
        let empty = catalog
            .resolve(
                locale,
                overlay,
                "checklist-empty-state",
                &MessageArguments::new(),
            )
            .expect("explicit packaged fallback");
        assert_eq!(empty.text, "No items yet");
        assert_eq!(empty.status, expected);
    }
}

#[test]
fn checklist_package_keeps_protocol_help_out_of_the_overlay() {
    let (catalog, demo) = catalogue();
    let overlay = CommunityOverlay {
        source: "checklist-command-hint = Other commands".to_owned(),
        ..demo
    };
    assert!(matches!(
        catalog.validate_overlay(overlay),
        Err(LocalizationError::ProtectedMessage(id)) if id == "checklist-command-hint"
    ));
}

#[test]
fn checklist_package_covers_english_and_arabic_plural_categories() {
    let (catalog, demo) = catalogue();
    let overlay = catalog.validate_overlay(demo).expect("Arabic example");

    for (count, arabic_ending, english) in [
        (0, "لا عناصر", "0 items"),
        (1, "عنصر واحد", "1 item"),
        (2, "عنصران", "2 items"),
        (3, "عناصر", "3 items"),
        (11, "عنصرًا", "11 items"),
        (100, "عنصر", "100 items"),
    ] {
        let args = MessageArguments::from([("count".to_owned(), MessageArgument::Number(count))]);
        let arabic = catalog
            .resolve("ar", Some(&overlay), "checklist-item-count", &args)
            .expect("selected Arabic overlay");
        assert!(
            arabic.text.ends_with(arabic_ending),
            "Arabic count {count}: {:?}",
            arabic.text,
        );
        assert!(matches!(
            arabic.provenance,
            MessageProvenance::Community { .. }
        ));

        for locale in ["en-US", "ar"] {
            let packaged = catalog
                .resolve(locale, None, "checklist-item-count", &args)
                .expect("packaged English with no selected overlay");
            let visible: String = packaged
                .text
                .chars()
                .filter(|c| !matches!(c, '\u{2068}' | '\u{2069}'))
                .collect();
            assert_eq!(visible, english, "count {count} with locale {locale}");
            assert!(matches!(
                packaged.provenance,
                MessageProvenance::Packaged { .. }
            ));
        }
    }
    let help = catalog
        .resolve(
            "ar",
            Some(&overlay),
            "checklist-command-hint",
            &MessageArguments::new(),
        )
        .expect("protected help with a selected overlay");
    assert_eq!(help.text, "Commands: add, tick, edit");
    assert!(matches!(
        help.provenance,
        MessageProvenance::Packaged { .. }
    ));
}
