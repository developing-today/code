//! Helper functions for command parsing and output formatting.
//!
//! This module provides utilities used across the CLI and REPL commands:
//!
//! - **Spec parsing**: Parse `source:dest` path specifications
//! - **Match printing**: Format search results for CLI and REPL output
//! - **Match logic**: Determine match quality for search operations
//!
//! # Path Specifications
//!
//! Many commands support a `source:destination` syntax for renaming:
//!
//! ```rust
//! use id_cli::helpers::parse_put_spec;
//!
//! // Simple path (no rename)
//! let (path, name) = parse_put_spec("file.txt");
//! assert_eq!(path, "file.txt");
//! assert!(name.is_none());
//!
//! // Path with rename
//! let (path, name) = parse_put_spec("local.txt:remote.txt");
//! assert_eq!(path, "local.txt");
//! assert_eq!(name, Some("remote.txt"));
//! ```
//!
//! # Output Formats
//!
//! Search results can be displayed in three formats:
//!
//! - **tag**: Each match with its originating query (default)
//! - **group**: Matches grouped under their query headers
//! - **union**: Deduplicated matches by hash

use crate::commands::text::{plain_field, tsv_row};
use crate::protocol::{FindMatch, MatchKind, TaggedMatch};
use anyhow::{Result, bail};

/// Parses a put specification into path and optional name.
///
/// The put spec format is `path[:name]` where:
/// - `path` is the source file path
/// - `name` is the optional tag name (defaults to filename)
///
/// # Arguments
///
/// * `spec` - The specification string to parse
///
/// # Returns
///
/// A tuple of `(path, Option<name>)`.
///
/// # Examples
///
/// ```rust
/// use id_cli::helpers::parse_put_spec;
///
/// // Simple path
/// let (path, name) = parse_put_spec("file.txt");
/// assert_eq!(path, "file.txt");
/// assert!(name.is_none());
///
/// // Path with custom name
/// let (path, name) = parse_put_spec("./data/config.json:app-config");
/// assert_eq!(path, "./data/config.json");
/// assert_eq!(name, Some("app-config"));
///
/// // Empty name is treated as None
/// let (path, name) = parse_put_spec("file.txt:");
/// assert_eq!(path, "file.txt");
/// assert!(name.is_none());
///
/// // A drive-letter colon is part of a Windows path; a later colon is the override.
/// let (path, name) = parse_put_spec(r"C:\docs\report.txt:remote-name");
/// assert_eq!(path, r"C:\docs\report.txt");
/// assert_eq!(name, Some("remote-name"));
///
/// // Multiple non-drive colons: the first colon is the separator.
/// let (path, name) = parse_put_spec("path:name:extra");
/// assert_eq!(path, "path");
/// assert_eq!(name, Some("name:extra"));
/// ```
pub fn parse_put_spec(spec: &str) -> (&str, Option<&str>) {
    let separator_start = if spec.as_bytes().get(1) == Some(&b':')
        && spec.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
    {
        2
    } else {
        0
    };
    if let Some(relative_pos) = spec[separator_start..].find(':') {
        let pos = separator_start + relative_pos;
        let path = &spec[..pos];
        let name = &spec[pos + 1..];
        if name.is_empty() {
            (path, None)
        } else {
            (path, Some(name))
        }
    } else {
        (spec, None)
    }
}

/// Parses a get specification into source and optional output path.
///
/// The get spec format is `source[:output]` where:
/// - `source` is the tag name or hash to retrieve
/// - `output` is the optional output path (`-` for stdout)
///
/// # Arguments
///
/// * `spec` - The specification string to parse
///
/// # Returns
///
/// A tuple of `(source, Option<output>)`.
///
/// # Examples
///
/// ```rust
/// use id_cli::helpers::parse_get_spec;
///
/// // Simple source
/// let (source, output) = parse_get_spec("config.json");
/// assert_eq!(source, "config.json");
/// assert!(output.is_none());
///
/// // Source with output path
/// let (source, output) = parse_get_spec("config.json:local-config.json");
/// assert_eq!(source, "config.json");
/// assert_eq!(output, Some("local-config.json"));
///
/// // Output to stdout
/// let (source, output) = parse_get_spec("config.json:-");
/// assert_eq!(source, "config.json");
/// assert_eq!(output, Some("-"));
/// ```
pub fn parse_get_spec(spec: &str) -> (&str, Option<&str>) {
    // Same logic as put spec for now
    parse_put_spec(spec)
}

/// Prints a single tagged match in CLI format.
///
/// The output format depends on the `format` argument:
///
/// - `"group"`: Prints query header followed by indented match
/// - `"union"`: Prints hash and name only (no query info)
/// - `"tag"` (default): Prints hash, name, and query in parentheses
///
/// # Arguments
///
/// * `m` - The tagged match to print
/// * `format` - Output format: "tag", "group", or "union"
///
/// # Output Examples
///
/// ```text
/// # tag format (default)
/// abc123...  config.json  (config)
///
/// # group format
/// [config]
///   abc123...  config.json
///
/// # union format
/// abc123...  config.json
/// ```
pub fn print_match_cli(m: &TaggedMatch, format: &str) {
    println!("{}", format_match_cli(m, format));
}

fn format_match_cli(m: &TaggedMatch, format: &str) -> String {
    match format {
        "group" => format!(
            "[{}]\n  {}",
            plain_field(&m.query),
            tsv_row(&m.hash, &m.name)
        ),
        "union" => tsv_row(&m.hash, &m.name),
        // "tag" format (default)
        _ => format!(
            "{}\t{}\t({})",
            m.hash,
            plain_field(&m.name),
            plain_field(&m.query)
        ),
    }
}

/// Prints multiple tagged matches in CLI format.
///
/// Handles batching and deduplication based on the format:
///
/// - `"group"`: Groups consecutive matches by query with headers
/// - `"union"`: Deduplicates by hash, showing each blob once
/// - `"tag"` (default): Shows each match with its query
///
/// # Arguments
///
/// * `matches` - Slice of tagged matches to print
/// * `format` - Output format: "tag", "group", or "union"
///
/// # Example
///
/// ```text
/// use id_cli::helpers::print_matches_cli;
///
/// // Print results grouped by query
/// print_matches_cli(&matches, "group");
/// ```
pub fn print_matches_cli(matches: &[TaggedMatch], format: &str) {
    for line in format_matches_cli(matches, format) {
        println!("{line}");
    }
}

fn format_matches_cli(matches: &[TaggedMatch], format: &str) -> Vec<String> {
    let mut lines = Vec::new();
    match format {
        "group" => {
            // Group by query
            let mut current_query: Option<&str> = None;
            for m in matches {
                if current_query != Some(&m.query) {
                    if current_query.is_some() {
                        lines.push(String::new()); // Blank line between groups
                    }
                    lines.push(format!("[{}]", plain_field(&m.query)));
                    current_query = Some(&m.query);
                }
                lines.push(format!("  {}", tsv_row(&m.hash, &m.name)));
            }
        }
        "union" => {
            // Deduplicated by hash
            let mut seen = std::collections::HashSet::new();
            for m in matches {
                if seen.insert(m.hash) {
                    lines.push(tsv_row(&m.hash, &m.name));
                }
            }
        }
        _ => {
            // "tag" format (default)
            for m in matches {
                lines.push(format!(
                    "{}\t{}\t({})",
                    m.hash,
                    plain_field(&m.name),
                    plain_field(&m.query)
                ));
            }
        }
    }
    lines
}

/// Prints a single match in REPL format with match kind details.
///
/// REPL output includes more detail than CLI output, showing the
/// match kind (exact/prefix/contains) for debugging.
///
/// # Arguments
///
/// * `query` - The search query that produced this match
/// * `m` - The match to print
/// * `format` - Output format: "tag", "group", or "union"
///
/// # Output Example
///
/// ```text
/// # tag format
///   abc123...  config.json  [exact, config]
///
/// # group/union format
///   abc123...  config.json
/// ```
pub fn print_match_repl(query: &str, m: &FindMatch, format: &str) {
    println!("{}", format_match_repl(query, m, format));
}

fn format_match_repl(query: &str, m: &FindMatch, format: &str) -> String {
    let kind_str = match m.kind {
        MatchKind::Exact => "exact",
        MatchKind::Prefix => "prefix",
        MatchKind::Contains => "contains",
    };
    match format {
        "group" | "union" => format!("  {}", tsv_row(&m.hash, &m.name)),
        _ => format!(
            "  {}\t{}\t[{}, {}]",
            m.hash,
            plain_field(&m.name),
            kind_str,
            plain_field(query)
        ),
    }
}

/// Re-export of the canonical [`crate::match_kind`].
///
/// The single definition lives at the crate root so the CLI, REPL and
/// protocol find paths can never diverge; this path is kept only for
/// backwards compatibility.
pub use crate::match_kind;

/// Build the local write path for a downloaded find/search match.
///
/// A match name is untrusted input: in remote mode both the name and the
/// blob content come from the queried node, so the name must never be used
/// as a filesystem path verbatim (`../` and absolute names would overwrite
/// arbitrary local files — issues #1614, #2307). The write path is derived
/// from the name's final path component only (`Path::file_name` ruling),
/// optionally under a nonempty `dir`. A name with no final component
/// (`..`, `/`, a trailing separator, empty) is refused and nothing is
/// written. Ordinary single-segment names produce byte-identical paths to
/// the previous verbatim behaviour.
///
/// This is the single shared implementation used by both the CLI
/// (`commands/find.rs`) and the REPL (`repl/runner.rs`); do not copy this
/// rule elsewhere.
pub fn download_output_path(dir: Option<&str>, name: &str) -> Result<String> {
    if dir == Some("") {
        bail!("output directory cannot be empty; use --dir . for the current directory");
    }
    if name.is_empty() || name.ends_with('/') {
        bail!(
            "refusing download of match with unsafe name {:?}: no final path component",
            name
        );
    }
    let Some(file_name) = std::path::Path::new(name)
        .file_name()
        .and_then(|c| c.to_str())
    else {
        bail!(
            "refusing download of match with unsafe name {:?}: no final path component",
            name
        );
    };
    Ok(match dir {
        Some(dir) => format!("{}/{}", dir, file_name),
        // A derived bare "-" would collide with the stdout sentinel in
        // export_blob ("-" means stdout there); write the file as "./-"
        // instead. An explicit user-supplied "-" is untouched and still
        // means stdout (Codex review on PR #4472).
        None if file_name == "-" => "./-".to_owned(),
        None => file_name.to_owned(),
    })
}

/// Parse a duration such as `45s`, `90m`, `12h` or `3d` into seconds.
///
/// # Errors
///
/// Fails without a whole-number amount and one of the units `s`, `m`, `h`, `d`,
/// or when the result does not fit in a `u64`.
pub fn parse_duration_secs(text: &str) -> Result<u64, String> {
    let digits_end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, unit) = text.split_at(digits_end);
    if digits.is_empty() {
        return Err(format!("`{text}` is not a duration; try 12h or 3d"));
    }
    let amount: u64 = digits
        .parse()
        .map_err(|error| format!("`{text}` is too long: {error}"))?;
    let unit_secs: u64 = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3_600,
        "d" => 86_400,
        _ => return Err(format!("`{text}` needs a unit: s, m, h or d")),
    };
    amount
        .checked_mul(unit_secs)
        .ok_or_else(|| format!("`{text}` is too long"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use iroh_blobs::Hash;

    #[test]
    fn download_path_rejects_empty_explicit_directory() {
        let error = download_output_path(Some(""), "report.txt")
            .err()
            .map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            Some("output directory cannot be empty; use --dir . for the current directory"),
        );
    }

    #[test]
    fn download_path_preserves_nonempty_directories_and_default_names() {
        assert_eq!(
            download_output_path(Some("/home/example/downloads"), "report.txt").unwrap(),
            "/home/example/downloads/report.txt",
        );
        assert_eq!(
            download_output_path(Some("."), "report.txt").unwrap(),
            "./report.txt",
        );
        assert_eq!(
            download_output_path(None, "report.txt").unwrap(),
            "report.txt"
        );
        assert_eq!(download_output_path(None, "-").unwrap(), "./-");
    }

    #[test]
    fn test_parse_duration_secs_units() {
        assert_eq!(parse_duration_secs("45s"), Ok(45));
        assert_eq!(parse_duration_secs("90m"), Ok(5_400));
        assert_eq!(parse_duration_secs("12h"), Ok(43_200));
        assert_eq!(parse_duration_secs("3d"), Ok(259_200));
        assert_eq!(parse_duration_secs("0h"), Ok(0));
    }

    #[test]
    fn test_parse_duration_secs_refuses_malformed_input() {
        for text in ["", "h", "12", "3.5d", "3w", "-1d", "2 d"] {
            assert!(parse_duration_secs(text).is_err(), "{text}");
        }
        assert!(
            parse_duration_secs("99999999999999999999d")
                .unwrap_err()
                .contains("too long")
        );
        assert!(
            parse_duration_secs("18446744073709551615d")
                .unwrap_err()
                .contains("too long")
        );
    }

    #[test]
    fn test_parse_put_spec_simple() {
        let (path, name) = parse_put_spec("file.txt");
        assert_eq!(path, "file.txt");
        assert!(name.is_none());
    }

    #[test]
    fn test_parse_put_spec_with_name() {
        let (path, name) = parse_put_spec("local.txt:remote.txt");
        assert_eq!(path, "local.txt");
        assert_eq!(name, Some("remote.txt"));
    }

    #[test]
    fn test_parse_put_spec_empty_name() {
        let (path, name) = parse_put_spec("file.txt:");
        assert_eq!(path, "file.txt");
        assert!(name.is_none());
    }

    #[test]
    fn test_parse_put_spec_multiple_colons() {
        let (path, name) = parse_put_spec("path:name:extra");
        assert_eq!(path, "path");
        assert_eq!(name, Some("name:extra"));
    }

    #[test]
    fn test_parse_put_spec_windows_drive_paths() {
        let (path, name) = parse_put_spec(r"C:\docs\report.txt");
        assert_eq!(path, r"C:\docs\report.txt");
        assert!(name.is_none());

        let (path, name) = parse_put_spec("C:report.txt");
        assert_eq!(path, "C:report.txt");
        assert!(name.is_none());

        let (path, name) = parse_put_spec(r"C:\docs\report.txt:remote-name");
        assert_eq!(path, r"C:\docs\report.txt");
        assert_eq!(name, Some("remote-name"));
    }

    #[test]
    fn test_parse_get_spec_simple() {
        let (source, output) = parse_get_spec("file.txt");
        assert_eq!(source, "file.txt");
        assert!(output.is_none());
    }

    #[test]
    fn test_parse_get_spec_windows_drive_path_and_output() {
        let (source, output) = parse_get_spec(r"C:\docs\report.txt");
        assert_eq!(source, r"C:\docs\report.txt");
        assert!(output.is_none());

        let (source, output) = parse_get_spec(r"C:\docs\report.txt:D:\out\report.txt");
        assert_eq!(source, r"C:\docs\report.txt");
        assert_eq!(output, Some(r"D:\out\report.txt"));
    }

    #[test]
    fn test_parse_get_spec_with_output() {
        let (source, output) = parse_get_spec("source.txt:output.txt");
        assert_eq!(source, "source.txt");
        assert_eq!(output, Some("output.txt"));
    }

    #[test]
    fn test_parse_get_spec_stdout() {
        let (source, output) = parse_get_spec("file.txt:-");
        assert_eq!(source, "file.txt");
        assert_eq!(output, Some("-"));
    }

    #[test]
    fn test_print_match_cli_formats() {
        let hash_bytes = [0u8; 32];
        let m = TaggedMatch {
            query: "test".to_owned(),
            hash: Hash::from_bytes(hash_bytes),
            name: "file.txt".to_owned(),
            kind: MatchKind::Exact,
            is_hash_match: false,
        };

        // Just verify no panic - actual output goes to stdout
        print_match_cli(&m, "tag");
        print_match_cli(&m, "group");
        print_match_cli(&m, "union");
    }

    #[test]
    fn test_print_matches_cli_group_format() {
        let hash_bytes = [0u8; 32];
        let matches = vec![
            TaggedMatch {
                query: "q1".to_owned(),
                hash: Hash::from_bytes(hash_bytes),
                name: "file1.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q1".to_owned(),
                hash: Hash::from_bytes([1u8; 32]),
                name: "file2.txt".to_owned(),
                kind: MatchKind::Prefix,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q2".to_owned(),
                hash: Hash::from_bytes([2u8; 32]),
                name: "file3.txt".to_owned(),
                kind: MatchKind::Contains,
                is_hash_match: true,
            },
        ];

        // Just verify no panic
        print_matches_cli(&matches, "group");
        print_matches_cli(&matches, "union");
        print_matches_cli(&matches, "tag");
    }

    #[test]
    fn test_print_match_repl_formats() {
        let hash_bytes = [0u8; 32];
        let m = FindMatch {
            hash: Hash::from_bytes(hash_bytes),
            name: "file.txt".to_owned(),
            kind: MatchKind::Exact,
            is_hash_match: false,
        };

        // Just verify no panic
        print_match_repl("query", &m, "tag");
        print_match_repl("query", &m, "group");
        print_match_repl("query", &m, "union");
    }

    #[test]
    fn match_renderers_quote_control_characters_in_names_and_queries() {
        let hash = Hash::from_bytes([0u8; 32]);
        let name = format!("x\n{}\tforged", "0".repeat(64));
        let query = "find\nquery";
        let tagged = TaggedMatch {
            query: query.to_owned(),
            hash,
            name: name.clone(),
            kind: MatchKind::Exact,
            is_hash_match: false,
        };

        let tag = format_match_cli(&tagged, "tag");
        assert_eq!(tag.matches('\t').count(), 2);
        assert!(!tag.contains('\n'));
        assert!(tag.contains(r#""x\n"#));
        assert!(tag.ends_with(r#"("find\nquery")"#));

        let group = format_match_cli(&tagged, "group");
        let group_lines: Vec<_> = group.lines().collect();
        assert_eq!(group_lines.len(), 2);
        assert!(group_lines[0].contains(r#""find\nquery""#));
        assert_eq!(group_lines[1].matches('\t').count(), 1);
        assert!(group_lines[1].contains(r#""x\n"#));

        let matches = format_matches_cli(&[tagged], "group");
        assert_eq!(matches.len(), 2);
        assert!(matches[0].contains(r#""find\nquery""#));
        assert_eq!(matches[1].matches('\t').count(), 1);

        let found = FindMatch {
            hash,
            name,
            kind: MatchKind::Exact,
            is_hash_match: false,
        };
        let repl = format_match_repl(query, &found, "tag");
        assert_eq!(repl.matches('\t').count(), 2);
        assert!(!repl.contains('\n'));
        assert!(repl.contains(r#""x\n"#));
        assert!(repl.ends_with(r#"[exact, "find\nquery"]"#));

        let plain = TaggedMatch {
            query: "simple query".to_owned(),
            hash,
            name: "ordinary name".to_owned(),
            kind: MatchKind::Exact,
            is_hash_match: false,
        };
        assert_eq!(
            format_match_cli(&plain, "tag"),
            format!("{hash}\tordinary name\t(simple query)")
        );
    }
}
