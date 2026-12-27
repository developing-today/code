//! Read-only preview of the packaged Checklist localization catalog.

use std::collections::BTreeSet;
use std::error::Error;
use std::fmt::Write as _;

use id_core::localization::{
    CommunityOverlay, MessageArgument, MessageArguments, MessageCatalog, MessageProvenance,
};
use serde::Deserialize;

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

fn preview(locale: &str, use_demo: bool) -> Result<String, Box<dyn Error>> {
    let meta: Catalogue = serde_json::from_str(META)?;
    let catalog = MessageCatalog::new(
        meta.app_id,
        meta.app_release.clone(),
        meta.format_version.clone(),
        &meta.base_locale,
        BASE,
        meta.translatable_ids,
        meta.protected_ids,
    )?;
    let overlay = if use_demo {
        Some(catalog.validate_overlay(CommunityOverlay {
            overlay_id: meta.example_overlay.overlay_id,
            publisher_id: meta.example_overlay.publisher_id,
            locale: meta.example_overlay.locale,
            app_release: meta.app_release,
            format_version: meta.format_version,
            source: ARABIC.to_owned(),
        })?)
    } else {
        None
    };
    let args = MessageArguments::from([
        ("name".to_owned(), MessageArgument::Text("Example list".to_owned())),
        ("count".to_owned(), MessageArgument::Number(2)),
    ]);
    let mut output = String::new();
    for id in [
        "checklist-title",
        "checklist-item-count",
        "checklist-empty-state",
        "checklist-command-hint",
    ] {
        let message = catalog.resolve(locale, overlay.as_ref(), id, &args)?;
        let source = match message.provenance {
            MessageProvenance::Packaged { app_id, app_release, locale, .. } => {
                format!("packaged {app_id} {app_release}, {locale}")
            }
            MessageProvenance::Community { overlay_id, publisher_id, locale, .. } => {
                format!("demo overlay {overlay_id} by {publisher_id}, {locale}")
            }
        };
        writeln!(output, "{id}: {} [{source}; {:?}]", message.text, message.status)?;
    }
    Ok(output)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let locale = args.next().unwrap_or_else(|| "en-US".to_owned());
    let use_demo = match args.next() {
        None => false,
        Some(flag) if flag == "--demo-overlay" && args.next().is_none() => true,
        _ => return Err("Usage: checklist_locale [LOCALE] [--demo-overlay]".into()),
    };
    print!("{}", preview(&locale, use_demo)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::preview;

    #[test]
    fn demo_locale_requires_selection_and_preserves_packaged_fallbacks() -> Result<(), Box<dyn std::error::Error>> {
        let unselected = preview("ar", false)?;
        assert!(unselected.contains("UnsupportedLocaleFallback"));
        assert!(!unselected.contains("عنصران"));

        let selected = preview("ar", true)?;
        assert!(selected.contains("عنصران"));
        assert!(selected.contains("example:checklist-translations"));
        assert!(selected.contains("No items yet [packaged checklist"));
        assert!(selected.contains("MissingMessageFallback"));
        assert!(selected.contains("Commands: add, tick, edit [packaged checklist"));
        assert!(selected.contains("Example list"));

        let unsupported = preview("fr-CA", true)?;
        assert!(unsupported.contains("UnsupportedLocaleFallback"));
        assert!(!unsupported.contains("عنصران"));
        Ok(())
    }
}
