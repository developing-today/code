//! Read-only preview of the packaged Checklist localization catalog.
//! Pass LOCALE --coverage-json to inspect IDs and fallback without text.
//! Pass LOCALE --sample-count N in a preview to exercise another plural branch.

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

#[cfg(test)]
fn preview(locale: &str, use_demo: bool, html: bool) -> Result<String, Box<dyn Error>> {
    render(locale, use_demo, html, false)
}

#[cfg(test)]
fn render(
    locale: &str,
    use_demo: bool,
    html: bool,
    coverage: bool,
) -> Result<String, Box<dyn Error>> {
    render_sample(locale, use_demo, html, coverage, 2)
}

fn render_sample(
    locale: &str,
    use_demo: bool,
    html: bool,
    coverage: bool,
    sample_count: u32,
) -> Result<String, Box<dyn Error>> {
    let meta: Catalogue = serde_json::from_str(META)?;
    let translatable_ids = meta.translatable_ids.clone();
    let protected_ids = meta.protected_ids.clone();
    let app_id = meta.app_id.clone();
    let release = meta.app_release.clone();
    let base_locale = meta.base_locale.clone();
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
        (
            "name".to_owned(),
            MessageArgument::Text("Example list".to_owned()),
        ),
        ("count".to_owned(), MessageArgument::Number(sample_count)),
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
    let mut rows = Vec::new();
    let ids: Vec<&str> = if coverage {
        translatable_ids
            .union(&protected_ids)
            .map(String::as_str)
            .collect()
    } else {
        vec![
            "checklist-title",
            "checklist-item-count",
            "checklist-empty-state",
            "checklist-command-hint",
        ]
    };
    for id in ids {
        let message = catalog.resolve(locale, overlay.as_ref(), id, &args)?;
        if coverage {
            rows.push(serde_json::json!({
                "id": id,
                "protected": protected_ids.contains(id),
                "resolved_locale": message.resolved_locale,
                "status": message.status,
            }));
            continue;
        }
        let (language, source) = match message.provenance {
            MessageProvenance::Packaged {
                app_id,
                app_release,
                locale,
                ..
            } => {
                let source = format!("packaged {app_id} {app_release}, {locale}");
                (locale, source)
            }
            MessageProvenance::Community {
                overlay_id,
                publisher_id,
                locale,
                ..
            } => {
                let source = format!("demo overlay {overlay_id} by {publisher_id}, {locale}");
                (locale, source)
            }
        };
        if html {
            writeln!(
                output,
                concat!(
                    "<dt>{}</dt><dd><span lang=\"{}\" dir=\"auto\">{}</span> ",
                    "<small>[{}; {:?}]</small></dd>",
                ),
                id,
                html_escape(&language),
                html_escape(&message.text),
                html_escape(&source),
                message.status
            )?;
        } else {
            writeln!(
                output,
                "{id}: {} [{source}; {:?}]",
                message.text, message.status
            )?;
        }
    }
    if html {
        output.push_str("</dl></main></body></html>\n");
    }
    if coverage {
        let report = serde_json::json!({
            "format": "id.checklist-locale-coverage.v1",
            "app_id": app_id,
            "app_release": release,
            "requested_locale": locale,
            "base_locale": base_locale,
            "demo_overlay_selected": use_demo,
            "messages": rows,
        });
        return Ok(serde_json::to_string_pretty(&report)? + "\n");
    }
    Ok(output)
}

struct Options {
    locale: String,
    use_demo: bool,
    html: bool,
    coverage: bool,
    count: u32,
}

fn parse_options(args: impl Iterator<Item = String>) -> Result<Options, Box<dyn Error>> {
    let mut args = args.peekable();
    let locale = if args.peek().is_some_and(|first| !first.starts_with("--")) {
        args.next().unwrap_or_default()
    } else {
        "en-US".to_owned()
    };
    let mut use_demo = false;
    let mut html = false;
    let mut coverage = false;
    let mut sample = None;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--demo-overlay" if !use_demo => use_demo = true,
            "--html" if !html && !coverage => html = true,
            "--coverage-json" if !coverage && !html && sample.is_none() => coverage = true,
            "--sample-count" if sample.is_none() && !coverage => {
                sample = Some(args.next().ok_or("--sample-count needs an integer")?.parse::<u32>()?);
            }
            _ => return Err("Usage: checklist_locale [LOCALE] [--demo-overlay] [--html|--coverage-json] [--sample-count N (preview only)]".into()),
        }
    }
    Ok(Options {
        locale,
        use_demo,
        html,
        coverage,
        count: sample.unwrap_or(2),
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let options = parse_options(std::env::args().skip(1))?;
    let output = render_sample(
        &options.locale,
        options.use_demo,
        options.html,
        options.coverage,
        options.count,
    )?;
    print!("{output}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{html_escape, parse_options, preview, render, render_sample};

    #[test]
    fn demo_locale_requires_selection_and_preserves_packaged_fallbacks()
    -> Result<(), Box<dyn std::error::Error>> {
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
    fn coverage_lists_translated_missing_and_protected_ids_without_text()
    -> Result<(), Box<dyn std::error::Error>> {
        let raw = render("ar", true, false, true)?;
        let report: serde_json::Value = serde_json::from_str(&raw)?;
        let rows = report["messages"].as_array().unwrap();
        assert_eq!(rows.len(), 4);
        let find = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(find("checklist-title")["status"], "community_overlay");
        assert_eq!(find("checklist-item-count")["resolved_locale"], "ar");
        assert_eq!(
            find("checklist-empty-state")["status"],
            "missing_message_fallback"
        );
        assert_eq!(find("checklist-command-hint")["protected"], true);
        assert_eq!(find("checklist-command-hint")["resolved_locale"], "en-US");
        assert!(rows.iter().all(|row| row.get("text").is_none()));
        assert!(!raw.contains("Example list") && !raw.contains("Commands:"));
        let unselected: serde_json::Value =
            serde_json::from_str(&render("ar", false, false, true)?)?;
        assert!(
            unselected["messages"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["resolved_locale"] == "en-US")
        );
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
        assert_eq!(
            html_escape("<tag a=\"'\">&"),
            "&lt;tag a=&quot;&#39;&quot;&gt;&amp;"
        );
        Ok(())
    }

    #[test]
    fn synthetic_counts_show_all_arabic_plural_categories() -> Result<(), Box<dyn std::error::Error>>
    {
        for (count, words) in [
            (0, "لا عناصر"),
            (1, "عنصر واحد"),
            (2, "عنصران"),
            (3, "عناصر"),
            (11, "عنصرًا"),
            (100, "عنصر"),
        ] {
            let html = render_sample("ar", true, true, false, count)?;
            let count_line = html
                .lines()
                .find(|line| line.contains("checklist-item-count"))
                .ok_or("missing item-count row")?;
            assert!(count_line.contains(words), "{count_line}");
            if count == 100 {
                assert!(!count_line.contains("عناصر") && !count_line.contains("عنصرًا"));
            }
        }
        Ok(())
    }

    #[test]
    fn sample_count_is_optional_and_not_part_of_coverage() -> Result<(), Box<dyn std::error::Error>>
    {
        let parse = |parts: &[&str]| parse_options(parts.iter().map(|part| (*part).to_owned()));
        let default = parse(&["--html"])?;
        assert_eq!(default.locale, "en-US");
        assert_eq!(default.count, 2);
        assert_eq!(parse(&["ar", "--sample-count", "0"])?.count, 0);
        for invalid in [
            &["--sample-count"][..],
            &["--sample-count", "-1"],
            &["--sample-count", "4", "--sample-count", "5"],
            &["--coverage-json", "--sample-count", "4"],
            &["--sample-count", "4", "--coverage-json"],
        ] {
            assert!(parse(invalid).is_err());
        }
        Ok(())
    }
}
