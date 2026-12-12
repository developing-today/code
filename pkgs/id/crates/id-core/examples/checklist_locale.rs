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

fn html_escape(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn preview(locale: &str, use_demo: bool, html: bool) -> Result<String, Box<dyn Error>> {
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
    if html {
        output.push_str(concat!(
            "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">",
            "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">",
            "<title>Checklist language preview</title></head><body><main>",
            "<h1>Checklist language preview</h1>",
            "<p>Read-only example. This page cannot open or change your checklist.</p><dl>\n",
        ));
    }
    for id in [
        "checklist-title",
        "checklist-item-count",
        "checklist-empty-state",
        "checklist-command-hint",
    ] {
        let message = catalog.resolve(locale, overlay.as_ref(), id, &args)?;
        let (language, source) = match message.provenance {
            MessageProvenance::Packaged { app_id, app_release, locale, .. } => {
                let source = format!("packaged {app_id} {app_release}, {locale}");
                (locale, source)
            }
            MessageProvenance::Community { overlay_id, publisher_id, locale, .. } => {
                let source = format!("demo overlay {overlay_id} by {publisher_id}, {locale}");
                (locale, source)
            }
        };
        if html {
            writeln!(output, concat!(
                "<dt>{}</dt><dd><span lang=\"{}\" dir=\"auto\">{}</span> ",
                "<small>[{}; {:?}]</small></dd>",
            ), id, html_escape(&language), html_escape(&message.text),
                html_escape(&source), message.status)?;
        } else {
            writeln!(output, "{id}: {} [{source}; {:?}]", message.text, message.status)?;
        }
    }
    if html {
        output.push_str("</dl></main></body></html>\n");
    }
    Ok(output)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let locale = args.next().unwrap_or_else(|| "en-US".to_owned());
    let mut use_demo = false;
    let mut html = false;
    for flag in args {
        match flag.as_str() {
            "--demo-overlay" if !use_demo => use_demo = true,
            "--html" if !html => html = true,
            _ => return Err("Usage: checklist_locale [LOCALE] [--demo-overlay] [--html]".into()),
        }
    }
    print!("{}", preview(&locale, use_demo, html)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{html_escape, preview};

    #[test]
    fn demo_locale_requires_selection_and_preserves_packaged_fallbacks() -> Result<(), Box<dyn std::error::Error>> {
        let unselected = preview("ar", false, false)?;
        assert!(unselected.contains("UnsupportedLocaleFallback"));
        assert!(!unselected.contains("عنصران"));

        let selected = preview("ar", true, false)?;
        assert!(selected.contains("عنصران"));
        assert!(selected.contains("example:checklist-translations"));
        assert!(selected.contains("No items yet [packaged checklist"));
        assert!(selected.contains("MissingMessageFallback"));
        assert!(selected.contains("Commands: add, tick, edit [packaged checklist"));
        assert!(selected.contains("Example list"));

        let unsupported = preview("fr-CA", true, false)?;
        assert!(unsupported.contains("UnsupportedLocaleFallback"));
        assert!(!unsupported.contains("عنصران"));
        Ok(())
    }

    #[test]
    fn browser_preview_preserves_message_languages_and_has_no_active_content()
    -> Result<(), Box<dyn std::error::Error>> {
        let html = preview("ar", true, true)?;
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<span lang=\"ar\" dir=\"auto\">عنصران"));
        assert!(html.contains("<span lang=\"en-US\" dir=\"auto\">No items yet"));
        assert!(html.contains("<span lang=\"en-US\" dir=\"auto\">Commands: add, tick, edit"));
        assert!(html.contains("MissingMessageFallback"));
        assert!(!html.contains("<script") && !html.contains("href="));
        let fallback = preview("ar", false, true)?;
        assert!(!fallback.contains("lang=\"ar\""));
        assert!(fallback.contains("UnsupportedLocaleFallback"));
        assert_eq!(html_escape("<tag a=\"'\">&"), "&lt;tag a=&quot;&#39;&quot;&gt;&amp;");
        Ok(())
    }
}
