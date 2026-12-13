//! Find and search command handlers for locating blobs by pattern matching.
//!
//! This module provides fuzzy search capabilities for the blob store, allowing
//! users to locate files by partial name or hash matches. It supports both
//! local and remote searching.
//!
//! # Commands
//!
//! - **find**: Retrieve the best match by name, or write to stdout with `--stdout`
//! - **search**: Search and list matches (metadata only, optionally retrieve)
//! - **show/view**: Find and output content to stdout (cat over find)
//! - **peek**: Preview files with head/tail display
//!
//! # Match Types
//!
//! The search algorithm recognizes three types of matches, in priority order:
//!
//! 1. **Exact**: Query exactly matches the name or hash
//! 2. **Prefix**: Name or hash starts with the query
//! 3. **Contains**: Name or hash contains the query anywhere
//!
//! # Output Formats
//!
//! Both commands support multiple output formats via `--format`:
//!
//! - **tag**: Default format, shows query tag with each match
//! - **group**: Groups matches by query
//! - **union**: Shows all matches with query suffix
//!
//! # Filtering and Limiting
//!
//! - `--first N`: Return only the first N matches
//! - `--last N`: Return only the last N matches
//! - `--count`: Print count instead of matches
//! - `--exclude PATTERN`: Exclude matches containing pattern (repeatable)
//!
//! # Architecture
//!
//! ```text
//! ┌────────────────────────────────────────────────────────────────┐
//! │                    cmd_find / cmd_search                       │
//! │            (CLI handlers with output formatting)               │
//! └────────────────────────────────────────────────────────────────┘
//!                               │
//!                               ▼
//! ┌────────────────────────────────────────────────────────────────┐
//! │                     cmd_find_matches                           │
//! │     (core search logic, works locally or via remote node)      │
//! └────────────────────────────────────────────────────────────────┘
//!                    │                        │
//!                    ▼                        ▼
//!            ┌──────────────┐         ┌──────────────┐
//!            │ Local Store  │         │ Remote Node  │
//!            │ (tags list)  │         │ (MetaRequest)│
//!            └──────────────┘         └──────────────┘
//! ```
//!
//! # Examples
//!
//! Find files matching "config":
//! ```bash
//! id find config
//! ```
//!
//! Search for multiple patterns, output all to a directory:
//! ```bash
//! id search .json .toml --all --dir ./configs
//! ```
//!
//! Search on a remote node:
//! ```bash
//! id find config --node <NODE_ID>
//! ```

use anyhow::{Context, Result, bail};
use futures_lite::{Stream, StreamExt};
use iroh_base::EndpointId;
use iroh_blobs::api::tags::TagInfo;

use crate::{
    FindMatch, META_ALPN, MetaRequest, MetaResponse, TaggedMatch, cmd_get_one, cmd_get_one_remote,
    create_local_client_endpoint, get_serve_info,
    helpers::download_output_path,
    match_kind,
    meta_client::{MetaClient, MetaRequester, expect_ok},
    open_store, print_match_cli, print_matches_cli,
};

/// Options for filtering and limiting search results.
#[derive(Debug, Clone, Default)]
pub struct SearchOptions {
    /// Return only the first N matches.
    pub first: Option<usize>,
    /// Return only the last N matches.
    pub last: Option<usize>,
    /// Print count instead of matches.
    pub count: bool,
    /// Exclude matches where name or hash contains any of these patterns.
    pub exclude: Vec<String>,
}

impl SearchOptions {
    /// Creates a new `SearchOptions` with the given parameters.
    pub const fn new(
        first: Option<usize>,
        last: Option<usize>,
        count: bool,
        exclude: Vec<String>,
    ) -> Self {
        Self {
            first,
            last,
            count,
            exclude,
        }
    }

    /// Checks if a match should be excluded based on the exclude patterns.
    pub fn should_exclude(&self, name: &str, hash_str: &str) -> bool {
        let name_lower = name.to_lowercase();
        let hash_lower = hash_str.to_lowercase();
        for pattern in &self.exclude {
            let pattern_lower = pattern.to_lowercase();
            if name_lower.contains(&pattern_lower) || hash_lower.contains(&pattern_lower) {
                return true;
            }
        }
        false
    }

    /// Applies filtering and limiting to a list of matches.
    pub fn apply(&self, matches: Vec<TaggedMatch>) -> Vec<TaggedMatch> {
        // First, apply exclusions
        let filtered: Vec<TaggedMatch> = matches
            .into_iter()
            .filter(|m| !self.should_exclude(&m.name, &m.hash.to_string()))
            .collect();

        // Then apply first/last limiting

        if let Some(n) = self.first {
            filtered.into_iter().take(n).collect()
        } else if let Some(n) = self.last {
            let len = filtered.len();
            if n >= len {
                filtered
            } else {
                filtered.into_iter().skip(len - n).collect()
            }
        } else {
            filtered
        }
    }
}

/// Plan all bulk-download destinations before creating directories or writing files.
///
/// Match names are deduplicated the same way as the output loops. Distinct matches
/// that flatten to the same final-component path are rejected as a batch so a
/// later download cannot silently overwrite an earlier one.
fn plan_download_paths<'a>(
    dir: &str,
    matches: &'a [TaggedMatch],
) -> Result<Vec<(&'a TaggedMatch, String)>> {
    let mut seen_matches = std::collections::HashSet::new();
    let mut destinations = std::collections::HashMap::new();
    let mut plan = Vec::new();

    for m in matches {
        let key = format!("{}:{}", m.hash, m.name);
        if !seen_matches.insert(key) {
            continue;
        }

        let output_path = download_output_path(Some(dir), &m.name)?;
        if let Some(previous_name) = destinations.insert(output_path.clone(), m.name.as_str()) {
            bail!(
                "refusing bulk download: destination collision between matches {:?} and {:?} at {:?}",
                previous_name,
                m.name,
                output_path
            );
        }
        plan.push((m, output_path));
    }

    Ok(plan)
}

/// Find files matching queries and output their content.
///
/// This is the main handler for the `id find` command. It searches for blobs
/// matching the given queries. By default it saves the first match by name.
/// Use `--stdout` to print it, or `--all --dir` to save all matches.
///
/// # Behavior
///
/// - **Single match**: Outputs directly to stdout or file
/// - **Multiple matches**: Lists all matches with details, uses first match
/// - **`--all` mode**: Outputs all matching files (deduplicated by hash+name)
///
/// # Arguments
///
/// * `queries` - One or more search patterns to match against names/hashes
/// * `prefer_name` - If true, prioritize name matches over hash matches
/// * `to_stdout` - If true, always output content to stdout
/// * `all` - If true, output all matches (not just the first)
/// * `dir` - Optional directory to save all matching files
/// * `format` - Output format: "tag", "group", or "union"
/// * `options` - Search options for filtering and limiting
/// * `node` - Optional remote node ID to search on
/// * `no_relay` - If true, disable relay servers for remote connections
///
/// # Errors
///
/// No matches is an error unless `--count` was requested.
///

/// # Example
///
/// ```bash
/// id find config              # Find and output first match
/// id find config --all        # Output all matches to stdout
/// id find .json --all --dir ./ # Save matches containing .json
/// id find --first 3 config    # First 3 matches
/// id find --count config      # Count matches
/// ```
pub async fn cmd_find(
    queries: Vec<String>,
    prefer_name: bool,
    to_stdout: bool,
    all: bool,
    dir: Option<String>,
    format: &str,
    options: SearchOptions,
    node: Option<String>,
    no_relay: bool,
) -> Result<()> {
    // Collect matches for all queries
    let mut all_matches: Vec<TaggedMatch> = Vec::new();
    for query in &queries {
        let matches = cmd_find_matches(query, prefer_name, node.clone(), no_relay).await?;
        for m in matches {
            all_matches.push(TaggedMatch {
                query: query.clone(),
                hash: m.hash,
                name: m.name,
                kind: m.kind,
                is_hash_match: m.is_hash_match,
            });
        }
    }

    // Apply filtering and limiting
    let all_matches = options.apply(all_matches);

    // An empty filtered set is a successful count, even for retrieval commands.
    if options.count {
        println!("{}", all_matches.len());
        return Ok(());
    }

    if all_matches.is_empty() {
        bail!("no matches found for: {}", queries.join(", "));
    }

    // --all mode: output all matches
    if all {
        if let Some(ref dir_path) = dir {
            let plan = plan_download_paths(dir_path, &all_matches)?;
            std::fs::create_dir_all(dir_path)?;
            for (m, output_path) in plan {
                if let Some(ref node_str) = node {
                    let node_id: EndpointId = node_str.parse()?;
                    cmd_get_one_remote(node_id, &m.name, &output_path, no_relay).await?;
                } else {
                    cmd_get_one(&m.name, &output_path, false, false).await?;
                }
                print_match_cli(m, format);
            }
        } else {
            // Output all to stdout (concatenated)
            let mut seen = std::collections::HashSet::new();
            for m in &all_matches {
                let key = format!("{}:{}", m.hash, m.name);
                if seen.insert(key) {
                    if let Some(ref node_str) = node {
                        let node_id: EndpointId = node_str.parse()?;
                        cmd_get_one_remote(node_id, &m.name, "-", no_relay).await?;
                    } else {
                        cmd_get_one(&m.name, "-", false, false).await?;
                    }
                }
            }
        }
        return Ok(());
    }

    // Single match or first match mode
    if all_matches.len() == 1 {
        let m = &all_matches[0];
        let output = if to_stdout {
            "-".to_owned()
        } else {
            download_output_path(None, &m.name)?
        };
        if let Some(node_str) = node {
            let node_id: EndpointId = node_str.parse()?;
            cmd_get_one_remote(node_id, &m.name, &output, no_relay).await?;
        } else {
            cmd_get_one(&m.name, &output, false, false).await?;
        }
    } else {
        // Multiple matches - print them and use first one
        eprintln!("found {} matches (using first):", all_matches.len());
        print_matches_cli(&all_matches, format);
        let m = &all_matches[0];
        let output = if to_stdout {
            "-".to_owned()
        } else {
            download_output_path(None, &m.name)?
        };
        if let Some(node_str) = node {
            let node_id: EndpointId = node_str.parse()?;
            cmd_get_one_remote(node_id, &m.name, &output, no_relay).await?;
        } else {
            cmd_get_one(&m.name, &output, false, false).await?;
        }
    }
    Ok(())
}

/// Search for files matching queries and list the results.
///
/// This is the main handler for the `id search` command. Unlike `find`, it
/// defaults to listing matches (metadata only) without outputting file content.
/// Use `--all` to also retrieve the matching files.
///
/// # Behavior
///
/// - **Default**: Lists all matches with hash, name, match type, and query
/// - **`--all` mode**: Output content to stdout or save files with `--dir`
///
/// # Arguments
///
/// * `queries` - One or more search patterns to match against names/hashes
/// * `prefer_name` - If true, prioritize name matches over hash matches
/// * `all` - If true, also output file content for all matches
/// * `dir` - Optional directory to save all matching files
/// * `format` - Output format: "tag", "group", or "union"
/// * `options` - Search options for filtering and limiting
/// * `node` - Optional remote node ID to search on
/// * `no_relay` - If true, disable relay servers for remote connections
///
/// # Example
///
/// ```bash
/// id search config            # List all matches
/// id search config --all      # Output content of all matches
/// id search .json --all --dir ./ # Save matches containing .json
/// id search --count config    # Count matches
/// ```
pub async fn cmd_search(
    queries: Vec<String>,
    prefer_name: bool,
    all: bool,
    dir: Option<String>,
    format: &str,
    options: SearchOptions,
    node: Option<String>,
    no_relay: bool,
) -> Result<()> {
    // Collect matches for all queries
    let mut all_matches: Vec<TaggedMatch> = Vec::new();
    for query in &queries {
        let matches = cmd_find_matches(query, prefer_name, node.clone(), no_relay).await?;
        for m in matches {
            all_matches.push(TaggedMatch {
                query: query.clone(),
                hash: m.hash,
                name: m.name,
                kind: m.kind,
                is_hash_match: m.is_hash_match,
            });
        }
    }

    // Apply filtering and limiting
    let all_matches = options.apply(all_matches);

    // An empty filtered set is a successful count, even for retrieval commands.
    if options.count {
        println!("{}", all_matches.len());
        return Ok(());
    }

    if all_matches.is_empty() {
        println!("no matches found for: {}", queries.join(", "));
        return Ok(());
    }

    // --all mode: output all files (like find --all)
    if all {
        if let Some(ref dir_path) = dir {
            let plan = plan_download_paths(dir_path, &all_matches)?;
            std::fs::create_dir_all(dir_path)?;
            for (m, output_path) in plan {
                if let Some(ref node_str) = node {
                    let node_id: EndpointId = node_str.parse()?;
                    cmd_get_one_remote(node_id, &m.name, &output_path, no_relay).await?;
                } else {
                    cmd_get_one(&m.name, &output_path, false, false).await?;
                }
                print_match_cli(m, format);
            }
        } else {
            // Output all to stdout (concatenated)
            let mut seen = std::collections::HashSet::new();
            for m in &all_matches {
                let key = format!("{}:{}", m.hash, m.name);
                if seen.insert(key) {
                    if let Some(ref node_str) = node {
                        let node_id: EndpointId = node_str.parse()?;
                        cmd_get_one_remote(node_id, &m.name, "-", no_relay).await?;
                    } else {
                        cmd_get_one(&m.name, "-", false, false).await?;
                    }
                }
            }
        }
        return Ok(());
    }

    // Default: just list matches
    print_matches_cli(&all_matches, format);
    Ok(())
}

/// Show file content by searching for matches (cat over find).
///
/// This is the handler for the `id show` and `id view` commands. It finds
/// files matching the query and outputs their content to stdout (or a file).
///
/// # Arguments
///
/// * `queries` - Search patterns to match against names/hashes
/// * `prefer_name` - If true, prioritize name matches over hash matches
/// * `all` - If true, output all matches (not just the first)
/// * `output` - Output destination (None = stdout)
/// * `options` - Search options for filtering and limiting
/// * `node` - Optional remote node ID to search on
/// * `no_relay` - If true, disable relay servers for remote connections
///
/// # Example
///
/// ```bash
/// id show config              # Show first match
/// id show --all config        # Show all matches
/// id show -o out.txt config   # Write to file
/// ```
pub async fn cmd_show(
    queries: Vec<String>,
    prefer_name: bool,
    all: bool,
    output: Option<String>,
    options: SearchOptions,
    node: Option<String>,
    no_relay: bool,
) -> Result<()> {
    // Collect matches for all queries
    let mut all_matches: Vec<TaggedMatch> = Vec::new();
    for query in &queries {
        let matches = cmd_find_matches(query, prefer_name, node.clone(), no_relay).await?;
        for m in matches {
            all_matches.push(TaggedMatch {
                query: query.clone(),
                hash: m.hash,
                name: m.name,
                kind: m.kind,
                is_hash_match: m.is_hash_match,
            });
        }
    }

    // Apply filtering and limiting
    let all_matches = options.apply(all_matches);

    if all_matches.is_empty() {
        bail!("no matches found for: {}", queries.join(", "));
    }

    let out_path = output.as_deref().unwrap_or("-");

    if all {
        // Output all matches
        let mut seen = std::collections::HashSet::new();
        for m in &all_matches {
            let key = format!("{}:{}", m.hash, m.name);
            if seen.insert(key) {
                if let Some(ref node_str) = node {
                    let node_id: EndpointId = node_str.parse()?;
                    cmd_get_one_remote(node_id, &m.name, out_path, no_relay).await?;
                } else {
                    cmd_get_one(&m.name, out_path, false, false).await?;
                }
            }
        }
    } else {
        // Output first match only
        let m = &all_matches[0];
        if let Some(ref node_str) = node {
            let node_id: EndpointId = node_str.parse()?;
            cmd_get_one_remote(node_id, &m.name, out_path, no_relay).await?;
        } else {
            cmd_get_one(&m.name, out_path, false, false).await?;
        }
    }

    Ok(())
}

/// Options for the peek command.
#[derive(Debug, Clone)]
pub struct PeekOptions {
    /// Number of lines to show from head and tail.
    pub lines: usize,
    /// Show only head lines (no tail).
    pub head_only: bool,
    /// Show only tail lines (no head).
    pub tail_only: bool,
    /// Count by characters instead of lines.
    pub chars: bool,
    /// Count by words instead of lines.
    pub words: bool,
    /// Quiet mode: no header banner.
    pub quiet: bool,
}

impl Default for PeekOptions {
    fn default() -> Self {
        Self {
            lines: 5,
            head_only: false,
            tail_only: false,
            chars: false,
            words: false,
            quiet: false,
        }
    }
}

/// Preview file content with head/tail display.
///
/// This is the handler for the `id peek` command. It shows a preview of
/// matching files with configurable head and tail lines.
///
/// # Arguments
///
/// * `queries` - Search patterns to match against names/hashes
/// * `prefer_name` - If true, prioritize name matches over hash matches
/// * `all` - If true, peek all matches (not just the first per query)
/// * `output` - Output destination (None = stdout)
/// * `peek_opts` - Peek-specific options (lines, `head_only`, etc.)
/// * `search_opts` - Search options for filtering and limiting
/// * `node` - Optional remote node ID to search on
/// * `no_relay` - If true, disable relay servers for remote connections
///
/// # Example
///
/// ```bash
/// id peek readme              # Preview readme with 5 head + 5 tail
/// id peek --lines 10 readme   # 10 head + 10 tail lines
/// id peek --head-only readme  # Only head lines
/// ```
pub async fn cmd_peek(
    queries: Vec<String>,
    prefer_name: bool,
    all: bool,
    output: Option<String>,
    peek_opts: PeekOptions,
    search_opts: SearchOptions,
    node: Option<String>,
    no_relay: bool,
) -> Result<()> {
    // Collect matches for all queries
    let mut all_matches: Vec<TaggedMatch> = Vec::new();
    for query in &queries {
        let matches = cmd_find_matches(query, prefer_name, node.clone(), no_relay).await?;
        for m in matches {
            all_matches.push(TaggedMatch {
                query: query.clone(),
                hash: m.hash,
                name: m.name,
                kind: m.kind,
                is_hash_match: m.is_hash_match,
            });
        }
    }

    // Apply filtering and limiting
    let all_matches = search_opts.apply(all_matches);

    if all_matches.is_empty() {
        bail!("no matches found for: {}", queries.join(", "));
    }

    // Determine which matches to process (deduplicated)
    let mut seen = std::collections::HashSet::new();
    let matches_to_peek: Vec<&TaggedMatch> = if all {
        all_matches
            .iter()
            .filter(|m| seen.insert(format!("{}:{}", m.hash, m.name)))
            .collect()
    } else {
        // Just first match per unique hash+name
        all_matches
            .iter()
            .filter(|m| seen.insert(format!("{}:{}", m.hash, m.name)))
            .take(1)
            .collect()
    };

    // Use a writer for output
    let mut out: Box<dyn std::io::Write> = if let Some(ref path) = output {
        Box::new(std::fs::File::create(path)?)
    } else {
        Box::new(std::io::stdout())
    };

    for (idx, m) in matches_to_peek.iter().enumerate() {
        if idx > 0 {
            writeln!(out)?;
        }

        // Fetch content to a temp buffer
        let content = fetch_content_to_string(m, node.clone(), no_relay).await?;

        // Print the peek
        print_peek(
            &mut out,
            &m.name,
            &m.hash.to_string(),
            &content,
            &peek_opts,
            matches_to_peek.len(),
        )?;
    }

    Ok(())
}

/// Fetches blob content as a string.
async fn fetch_content_to_string(
    m: &TaggedMatch,
    node: Option<String>,
    no_relay: bool,
) -> Result<String> {
    use tempfile::NamedTempFile;

    // Create a temp file to fetch into
    let temp_file = NamedTempFile::new()?;
    let temp_path = temp_file.path().to_string_lossy().to_string();

    if let Some(ref node_str) = node {
        let node_id: EndpointId = node_str.parse()?;
        cmd_get_one_remote(node_id, &m.name, &temp_path, no_relay).await?;
    } else {
        cmd_get_one(&m.name, &temp_path, false, false).await?;
    }

    // Read content
    let content = std::fs::read_to_string(&temp_path)?;

    Ok(content)
}

/// Prints a peek preview of content.
fn print_peek(
    out: &mut dyn std::io::Write,
    name: &str,
    hash: &str,
    content: &str,
    opts: &PeekOptions,
    total_files: usize,
) -> Result<()> {
    if opts.chars {
        print_peek_chars(out, name, hash, content, opts, total_files)
    } else if opts.words {
        print_peek_words(out, name, hash, content, opts, total_files)
    } else {
        print_peek_lines(out, name, hash, content, opts, total_files)
    }
}

/// Print peek by lines.
fn print_peek_lines(
    out: &mut dyn std::io::Write,
    name: &str,
    hash: &str,
    content: &str,
    opts: &PeekOptions,
    total_files: usize,
) -> Result<()> {
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();
    let n = opts.lines;
    let hash_short = if hash.len() >= 12 { &hash[..12] } else { hash };

    // Print header if not quiet
    if !opts.quiet {
        writeln!(out, "─── {name} ───")?;
        writeln!(
            out,
            "hash: {}  lines: {}  files: {}",
            hash_short, total_lines, total_files
        )?;
        writeln!(out, "───────────────────────────────────────")?;
    }

    // If small enough, show all
    if total_lines <= n.saturating_mul(2) {
        for line in &lines {
            writeln!(out, "{line}")?;
        }
    } else if opts.head_only {
        // Show only head
        for line in lines.iter().take(n) {
            writeln!(out, "{line}")?;
        }
        if total_lines > n && !opts.quiet {
            writeln!(out, "... ({} more lines)", total_lines - n)?;
        }
    } else if opts.tail_only {
        // Show only tail
        if total_lines > n && !opts.quiet {
            writeln!(out, "... ({} lines above)", total_lines - n)?;
        }
        for line in lines.iter().skip(total_lines.saturating_sub(n)) {
            writeln!(out, "{line}")?;
        }
    } else {
        // Show head + tail
        for line in lines.iter().take(n) {
            writeln!(out, "{line}")?;
        }
        writeln!(out, "...")?;
        writeln!(
            out,
            "... ({} lines omitted)",
            total_lines.saturating_sub(n.saturating_mul(2))
        )?;
        writeln!(out, "...")?;
        for line in lines.iter().skip(total_lines.saturating_sub(n)) {
            writeln!(out, "{line}")?;
        }
    }

    Ok(())
}

/// Print peek by characters.
fn print_peek_chars(
    out: &mut dyn std::io::Write,
    name: &str,
    hash: &str,
    content: &str,
    opts: &PeekOptions,
    total_files: usize,
) -> Result<()> {
    let total_chars = content.chars().count();
    let n = opts.lines; // reuse lines as char count
    let hash_short = if hash.len() >= 12 { &hash[..12] } else { hash };

    if !opts.quiet {
        writeln!(out, "─── {name} ───")?;
        writeln!(
            out,
            "hash: {}  chars: {}  files: {}",
            hash_short, total_chars, total_files
        )?;
        writeln!(out, "───────────────────────────────────────")?;
    }

    if total_chars <= n.saturating_mul(2) {
        write!(out, "{content}")?;
    } else if opts.head_only {
        let head: String = content.chars().take(n).collect();
        write!(out, "{head}")?;
        if !opts.quiet {
            writeln!(out, "\n... ({} more chars)", total_chars - n)?;
        }
    } else if opts.tail_only {
        if !opts.quiet {
            writeln!(out, "... ({} chars above)", total_chars - n)?;
        }
        let tail: String = content
            .chars()
            .skip(total_chars.saturating_sub(n))
            .collect();
        write!(out, "{tail}")?;
    } else {
        let head: String = content.chars().take(n).collect();
        let tail: String = content
            .chars()
            .skip(total_chars.saturating_sub(n))
            .collect();
        write!(out, "{head}")?;
        writeln!(
            out,
            "\n... ({} chars omitted)",
            total_chars.saturating_sub(n.saturating_mul(2))
        )?;
        write!(out, "{tail}")?;
    }
    writeln!(out)?;

    Ok(())
}

/// Print peek by words.
fn print_peek_words(
    out: &mut dyn std::io::Write,
    name: &str,
    hash: &str,
    content: &str,
    opts: &PeekOptions,
    total_files: usize,
) -> Result<()> {
    let words: Vec<&str> = content.split_whitespace().collect();
    let total_words = words.len();
    let n = opts.lines; // reuse lines as word count
    let hash_short = if hash.len() >= 12 { &hash[..12] } else { hash };

    if !opts.quiet {
        writeln!(out, "─── {name} ───")?;
        writeln!(
            out,
            "hash: {}  words: {}  files: {}",
            hash_short, total_words, total_files
        )?;
        writeln!(out, "───────────────────────────────────────")?;
    }

    if total_words <= n.saturating_mul(2) {
        writeln!(out, "{}", words.join(" "))?;
    } else if opts.head_only {
        let head: Vec<&str> = words.iter().take(n).copied().collect();
        writeln!(out, "{}", head.join(" "))?;
        if !opts.quiet {
            writeln!(out, "... ({} more words)", total_words - n)?;
        }
    } else if opts.tail_only {
        if !opts.quiet {
            writeln!(out, "... ({} words above)", total_words - n)?;
        }
        let tail: Vec<&str> = words
            .iter()
            .skip(total_words.saturating_sub(n))
            .copied()
            .collect();
        writeln!(out, "{}", tail.join(" "))?;
    } else {
        let head: Vec<&str> = words.iter().take(n).copied().collect();
        let tail: Vec<&str> = words
            .iter()
            .skip(total_words.saturating_sub(n))
            .copied()
            .collect();
        writeln!(out, "{}", head.join(" "))?;
        writeln!(
            out,
            "... ({} words omitted)",
            total_words.saturating_sub(n.saturating_mul(2))
        )?;
        writeln!(out, "{}", tail.join(" "))?;
    }

    Ok(())
}

/// Get matching entries for a query, either locally or from a remote node.
///
/// This is the core search function used by both `cmd_find` and `cmd_search`.
/// It performs case-insensitive matching against both tag names and blob hashes.
///
/// # Search Algorithm
///
/// For each stored blob:
/// 1. Convert name to lowercase
/// 2. Check if query matches name (exact → prefix → contains)
/// 3. If no name match, check if query matches hash string
/// 4. Collect all matches with their match type and source (name vs hash)
///
/// Results are sorted by:
/// 1. Match kind (Exact > Prefix > Contains)
/// 2. Match source (name vs hash, controlled by `prefer_name`)
///
/// # Arguments
///
/// * `query` - The search pattern (case-insensitive)
/// * `prefer_name` - If true, name matches sort before hash matches
/// * `node` - Optional remote node ID; if None, search locally
/// * `no_relay` - If true, disable relay servers for remote connections
///
/// # Returns
///
/// A vector of [`FindMatch`] entries, sorted by relevance. Each entry contains:
/// - `hash`: The blob's content hash
/// - `name`: The blob's tag name
/// - `kind`: Match type (Exact, Prefix, or Contains)
/// - `is_hash_match`: Whether the query matched the hash (vs name)
///
/// # Remote Protocol
///
/// When `node` is Some, sends `MetaRequest::Find { query, prefer_name }`
/// and receives `MetaResponse::Find { matches }`.
pub async fn cmd_find_matches(
    query: &str,
    prefer_name: bool,
    node: Option<String>,
    no_relay: bool,
) -> Result<Vec<FindMatch>> {
    let mut client = if let Some(node_str) = node {
        MetaClient::connect_node(node_str.parse()?, no_relay).await?
    } else if let Some(info) = get_serve_info().await {
        // Use the same store as list and put. A running server can hold the
        // database lock or serve an entirely different, ephemeral collection.
        let (endpoint, addr) = create_local_client_endpoint(&info).await?;
        let conn = id_core::connectivity::connect(&endpoint, addr, META_ALPN).await?;
        MetaClient::Remote { endpoint, conn }
    } else {
        let store = open_store(false).await?;
        let matches = collect_local_find_matches(
            store
                .as_store()
                .tags()
                .list()
                .await
                .map_err(anyhow::Error::from),
            query,
            prefer_name,
        )
        .await;
        // The list is dropped by the collector before shutting down the store.
        let shutdown = store.shutdown().await;
        let matches = matches?;
        shutdown?;
        return Ok(matches);
    };

    let response = client
        .request(MetaRequest::Find {
            query: query.to_owned(),
            prefer_name,
        })
        .await;
    let closed = client.close().await;
    let matches = find_response(response?)?;
    closed?;
    Ok(matches)
}

fn find_response(response: MetaResponse) -> Result<Vec<FindMatch>> {
    match expect_ok(response)? {
        MetaResponse::Find { matches } => Ok(matches),
        _ => bail!("unexpected response to Find"),
    }
}

async fn collect_local_find_matches<E: Into<anyhow::Error>>(
    list: Result<impl Stream<Item = Result<TagInfo, E>> + Unpin>,
    query: &str,
    prefer_name: bool,
) -> Result<Vec<FindMatch>> {
    let mut matches = Vec::new();
    let query_lower = query.to_lowercase();

    let mut list = list.context("failed to list local tags")?;
    while let Some(item) = list.next().await {
        let item = item
            .map_err(Into::into)
            .context("failed to read local tag")?;
        let name = String::from_utf8_lossy(item.name.as_ref()).to_string();
        let hash_str = item.hash.to_string();
        let name_lower = name.to_lowercase();

        if let Some(kind) = match_kind(&name_lower, &query_lower) {
            matches.push(FindMatch {
                hash: item.hash,
                name: name.clone(),
                kind,
                is_hash_match: false,
            });
        } else if let Some(kind) = match_kind(&hash_str, &query_lower) {
            matches.push(FindMatch {
                hash: item.hash,
                name,
                kind,
                is_hash_match: true,
            });
        }
    }

    matches.sort_by(|a, b| match a.kind.cmp(&b.kind) {
        std::cmp::Ordering::Equal => {
            if prefer_name {
                a.is_hash_match.cmp(&b.is_hash_match)
            } else {
                b.is_hash_match.cmp(&a.is_hash_match)
            }
        }
        other => other,
    });

    Ok(matches)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::MatchKind;
    use iroh_blobs::Hash;

    fn search_tag(name: &str) -> TagInfo {
        TagInfo {
            name: name.into(),
            format: iroh_blobs::BlobFormat::Raw,
            hash: Hash::from_bytes([123; 32]),
        }
    }

    #[test]
    fn test_find_response_preserves_peer_error_and_distinguishes_empty_results() {
        // Oracle: only a successful Find frame can mean zero matches.
        let message = "failed to list file tags for Find";
        let error = find_response(MetaResponse::Error {
            message: message.to_owned(),
        })
        .unwrap_err();
        assert_eq!(error.to_string(), message);
        assert!(find_response(MetaResponse::List { items: vec![] }).is_err());
        let empty = find_response(MetaResponse::Find { matches: vec![] }).unwrap();
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn local_find_reports_list_initialization_error() {
        let list = Err::<futures_lite::stream::Empty<Result<TagInfo>>, _>(anyhow::anyhow!(
            "list initialization failed"
        ));
        let error = collect_local_find_matches(list, "report", true)
            .await
            .expect_err("failed initialization must not mean an empty search");
        assert_eq!(error.root_cause().to_string(), "list initialization failed");
    }

    #[tokio::test]
    async fn local_find_reports_stream_error_after_a_match() {
        let list = futures_lite::stream::iter([
            Ok(search_tag("report")),
            Err(anyhow::anyhow!("stream item failed")),
        ]);
        let error = collect_local_find_matches(Ok(list), "report", true)
            .await
            .expect_err("a stream failure after a match must not return partial success");
        assert_eq!(error.root_cause().to_string(), "stream item failed");
    }

    #[tokio::test]
    async fn local_find_preserves_match_filtering_and_order() {
        let list = futures_lite::stream::iter(
            ["weekly report", "unrelated", "REPORT", "report today"]
                .map(|name| Ok::<_, anyhow::Error>(search_tag(name))),
        );
        let matches = collect_local_find_matches(Ok(list), "report", true)
            .await
            .unwrap();
        let names: Vec<_> = matches.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["REPORT", "report today", "weekly report"]);

        let list = futures_lite::stream::iter([Ok::<_, anyhow::Error>(search_tag("unrelated"))]);
        assert!(
            collect_local_find_matches(Ok(list), "report", true)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn test_match_kind_exact() {
        assert_eq!(match_kind("hello", "hello"), Some(MatchKind::Exact));
    }

    #[test]
    fn test_match_kind_prefix() {
        assert_eq!(match_kind("hello world", "hello"), Some(MatchKind::Prefix));
    }

    #[test]
    fn test_match_kind_contains() {
        assert_eq!(
            match_kind("say hello to me", "hello"),
            Some(MatchKind::Contains)
        );
    }

    #[test]
    fn test_match_kind_no_match() {
        assert_eq!(match_kind("goodbye", "hello"), None);
    }

    #[test]
    fn test_download_output_path_ordinary_name_byte_identical() {
        assert_eq!(
            download_output_path(None, "plain.txt").unwrap(),
            "plain.txt"
        );
        assert_eq!(
            download_output_path(Some("out"), "plain.txt").unwrap(),
            "out/plain.txt"
        );
    }

    #[test]
    fn test_download_output_path_confines_traversal_to_final_component() {
        assert_eq!(
            download_output_path(Some("out"), "../victim.txt").unwrap(),
            "out/victim.txt"
        );
        assert_eq!(download_output_path(None, "../../x").unwrap(), "x");
        assert_eq!(
            download_output_path(Some("out"), "/tmp/x").unwrap(),
            "out/x"
        );
        assert_eq!(download_output_path(None, "/tmp/x").unwrap(), "x");
    }

    #[test]
    fn test_download_output_path_dash_name_is_not_the_stdout_sentinel() {
        // A match-derived "-" must name a file, not the stdout sentinel;
        // only an explicit user-supplied "-" means stdout.
        assert_eq!(download_output_path(None, "-").unwrap(), "./-");
        assert_eq!(download_output_path(None, "nested/-").unwrap(), "./-");
        assert_eq!(
            download_output_path(Some("out"), "nested/-").unwrap(),
            "out/-"
        );
    }

    #[test]
    fn test_download_output_path_refuses_names_without_final_component() {
        for name in ["..", "/", "", "foo/", "../", "."] {
            assert!(
                download_output_path(None, name).is_err(),
                "expected refusal for {name:?}"
            );
            assert!(download_output_path(Some("out"), name).is_err());
        }
    }

    #[test]
    fn test_plan_download_paths_rejects_final_component_collisions() {
        let matches = vec![
            TaggedMatch {
                query: "report".to_owned(),
                hash: Hash::from_bytes([0; 32]),
                name: "one/report.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "report".to_owned(),
                hash: Hash::from_bytes([1; 32]),
                name: "two/report.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
        ];

        let error = plan_download_paths("out", &matches)
            .unwrap_err()
            .to_string();
        assert!(error.contains("destination collision"), "{error}");
        assert!(error.contains("one/report.txt"), "{error}");
        assert!(error.contains("two/report.txt"), "{error}");
    }

    #[test]
    fn test_search_options_exclude() {
        let opts = SearchOptions::new(None, None, false, vec![".bak".to_owned()]);
        assert!(opts.should_exclude("file.bak", "abc123"));
        assert!(!opts.should_exclude("file.txt", "abc123"));
    }

    #[test]
    fn test_search_options_exclude_hash() {
        let opts = SearchOptions::new(None, None, false, vec!["abc".to_owned()]);
        assert!(opts.should_exclude("file.txt", "abc123def"));
        assert!(!opts.should_exclude("file.txt", "xyz789"));
    }

    #[test]
    fn test_search_options_first() {
        let opts = SearchOptions::new(Some(2), None, false, vec![]);
        let hash = Hash::from_bytes([0u8; 32]);
        let matches = vec![
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "a.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "b.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "c.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
        ];
        let result = opts.apply(matches);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].name, "a.txt");
        assert_eq!(result[1].name, "b.txt");
    }

    #[test]
    fn test_search_options_last() {
        let opts = SearchOptions::new(None, Some(2), false, vec![]);
        let hash = Hash::from_bytes([0u8; 32]);
        let matches = vec![
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "a.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "b.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "c.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
        ];
        let result = opts.apply(matches);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].name, "b.txt");
        assert_eq!(result[1].name, "c.txt");
    }

    #[test]
    fn test_search_options_combined() {
        // Exclude + first
        let opts = SearchOptions::new(Some(1), None, false, vec![".bak".to_owned()]);
        let hash = Hash::from_bytes([0u8; 32]);
        let matches = vec![
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "a.bak".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "b.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "c.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
        ];
        let result = opts.apply(matches);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].name, "b.txt");
    }

    #[test]
    fn test_search_options_default() {
        let opts = SearchOptions::default();
        assert!(opts.first.is_none());
        assert!(opts.last.is_none());
        assert!(!opts.count);
        assert_eq!(opts.exclude, [] as [String; 0]);
    }

    #[test]
    fn test_search_options_exclude_case_insensitive() {
        let opts = SearchOptions::new(None, None, false, vec!["BAK".to_owned()]);
        // Should exclude .bak even though pattern is uppercase
        assert!(opts.should_exclude("file.bak", "abc123"));
        assert!(opts.should_exclude("FILE.BAK", "abc123"));
    }

    #[test]
    fn test_search_options_multiple_excludes() {
        let opts = SearchOptions::new(
            None,
            None,
            false,
            vec![".bak".to_owned(), ".tmp".to_owned(), "test".to_owned()],
        );
        assert!(opts.should_exclude("file.bak", "abc123"));
        assert!(opts.should_exclude("file.tmp", "abc123"));
        assert!(opts.should_exclude("test_file.txt", "abc123"));
        assert!(!opts.should_exclude("config.json", "xyz789"));
    }

    #[test]
    fn test_search_options_last_greater_than_len() {
        // When last > matches.len(), should return all
        let opts = SearchOptions::new(None, Some(10), false, vec![]);
        let hash = Hash::from_bytes([0u8; 32]);
        let matches = vec![
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "a.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
            TaggedMatch {
                query: "q".to_owned(),
                hash,
                name: "b.txt".to_owned(),
                kind: MatchKind::Exact,
                is_hash_match: false,
            },
        ];
        let result = opts.apply(matches);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn test_search_options_first_zero() {
        let opts = SearchOptions::new(Some(0), None, false, vec![]);
        let hash = Hash::from_bytes([0u8; 32]);
        let matches = vec![TaggedMatch {
            query: "q".to_owned(),
            hash,
            name: "a.txt".to_owned(),
            kind: MatchKind::Exact,
            is_hash_match: false,
        }];
        let result = opts.apply(matches);
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_search_options_empty_matches() {
        let opts = SearchOptions::new(Some(5), None, false, vec![]);
        let matches: Vec<TaggedMatch> = vec![];
        let result = opts.apply(matches);
        assert!(result.is_empty());
    }

    // Tests for PeekOptions
    #[test]
    fn test_peek_options_default() {
        let opts = PeekOptions::default();
        assert_eq!(opts.lines, 5);
        assert!(!opts.head_only);
        assert!(!opts.tail_only);
        assert!(!opts.chars);
        assert!(!opts.words);
        assert!(!opts.quiet);
    }

    #[test]
    fn test_peek_options_custom() {
        let opts = PeekOptions {
            lines: 10,
            head_only: true,
            tail_only: false,
            chars: false,
            words: false,
            quiet: true,
        };
        assert_eq!(opts.lines, 10);
        assert!(opts.head_only);
        assert!(opts.quiet);
    }

    // Test print_peek_lines helper
    #[test]
    fn test_print_peek_lines_small_file() {
        let opts = PeekOptions {
            lines: 5,
            head_only: false,
            tail_only: false,
            chars: false,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3";
        print_peek_lines(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("line1"));
        assert!(result.contains("line2"));
        assert!(result.contains("line3"));
        assert!(!result.contains("...")); // No truncation for small file
    }

    #[test]
    fn test_print_peek_lines_large_file() {
        let opts = PeekOptions {
            lines: 2,
            head_only: false,
            tail_only: false,
            chars: false,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8";
        print_peek_lines(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("line1"));
        assert!(result.contains("line2"));
        assert!(result.contains("line7"));
        assert!(result.contains("line8"));
        assert!(result.contains("...")); // Should show truncation
    }

    #[test]
    fn test_print_peek_lines_head_only() {
        let opts = PeekOptions {
            lines: 2,
            head_only: true,
            tail_only: false,
            chars: false,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3\nline4\nline5";
        print_peek_lines(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("line1"));
        assert!(result.contains("line2"));
        assert!(!result.contains("line5")); // Should not show tail
    }

    #[test]
    fn test_print_peek_lines_tail_only() {
        let opts = PeekOptions {
            lines: 2,
            head_only: false,
            tail_only: true,
            chars: false,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3\nline4\nline5";
        print_peek_lines(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(!result.contains("line1")); // Should not show head
        assert!(result.contains("line4"));
        assert!(result.contains("line5"));
    }

    #[test]
    fn test_print_peek_lines_with_header() {
        let opts = PeekOptions {
            lines: 2,
            head_only: false,
            tail_only: false,
            chars: false,
            words: false,
            quiet: false, // Show header
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3";
        print_peek_lines(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("test.txt")); // Header should include filename
        assert!(result.contains("abcdef123456")); // Header should include hash prefix
        assert!(result.contains("lines:")); // Header should show line count
    }

    // Regression (#1787): lines = usize::MAX/2 + 1 must not overflow the
    // printers' doubling — saturating arithmetic prints short content once,
    // with no omitted-count line and no panic.
    #[test]
    fn test_print_peek_lines_huge_n_no_overflow() {
        let opts = PeekOptions {
            lines: usize::MAX / 2 + 1,
            head_only: false,
            tail_only: false,
            chars: false,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3";
        print_peek_lines(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert_eq!(result.matches("line1").count(), 1);
        assert_eq!(result.matches("line3").count(), 1);
        assert!(!result.contains("omitted"));
    }

    #[test]
    fn test_print_peek_chars_huge_n_no_overflow() {
        let opts = PeekOptions {
            lines: usize::MAX / 2 + 1,
            head_only: false,
            tail_only: false,
            chars: true,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "Hello world";
        print_peek_chars(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert_eq!(result.matches("Hello world").count(), 1);
        assert!(!result.contains("omitted"));
    }

    #[test]
    fn test_print_peek_words_huge_n_no_overflow() {
        let opts = PeekOptions {
            lines: usize::MAX / 2 + 1,
            head_only: false,
            tail_only: false,
            chars: false,
            words: true,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "alpha beta gamma";
        print_peek_words(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert_eq!(result.matches("alpha").count(), 1);
        assert_eq!(result.matches("gamma").count(), 1);
        assert!(!result.contains("omitted"));
    }

    // Test print_peek_chars helper
    #[test]
    fn test_print_peek_chars_small_content() {
        let opts = PeekOptions {
            lines: 100, // Used as char count
            head_only: false,
            tail_only: false,
            chars: true,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "Hello world";
        print_peek_chars(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("Hello world"));
        assert!(!result.contains("omitted")); // No truncation
    }

    #[test]
    fn test_print_peek_chars_large_content() {
        let opts = PeekOptions {
            lines: 5, // Used as char count
            head_only: false,
            tail_only: false,
            chars: true,
            words: false,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "Hello beautiful world!";
        print_peek_chars(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("Hello")); // First 5 chars
        assert!(result.contains("orld!")); // Last 5 chars
        assert!(result.contains("omitted")); // Should show truncation
    }

    // Test print_peek_words helper
    #[test]
    fn test_print_peek_words_small_content() {
        let opts = PeekOptions {
            lines: 10, // Used as word count
            head_only: false,
            tail_only: false,
            chars: false,
            words: true,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "Hello beautiful world";
        print_peek_words(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("Hello beautiful world"));
        assert!(!result.contains("omitted")); // No truncation
    }

    #[test]
    fn test_print_peek_words_large_content() {
        let opts = PeekOptions {
            lines: 2, // Used as word count
            head_only: false,
            tail_only: false,
            chars: false,
            words: true,
            quiet: true,
        };
        let mut output = Vec::new();
        let content = "one two three four five six seven eight";
        print_peek_words(&mut output, "test.txt", "abcdef123456", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("one two")); // First 2 words
        assert!(result.contains("seven eight")); // Last 2 words
        assert!(result.contains("omitted")); // Should show truncation
    }

    #[test]
    fn test_print_peek_lines_short_hash() {
        let opts = PeekOptions {
            lines: 2,
            head_only: false,
            tail_only: false,
            chars: false,
            words: false,
            quiet: false, // Show header, which prints the hash
        };
        let mut output = Vec::new();
        let content = "line1\nline2\nline3";
        print_peek_lines(&mut output, "test.txt", "abc123", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("hash: abc123")); // Whole short hash prints, no panic
        assert!(result.contains("lines:"));
    }

    #[test]
    fn test_print_peek_chars_short_hash() {
        let opts = PeekOptions {
            lines: 100,
            head_only: false,
            tail_only: false,
            chars: true,
            words: false,
            quiet: false, // Show header, which prints the hash
        };
        let mut output = Vec::new();
        let content = "Hello world";
        print_peek_chars(&mut output, "test.txt", "abc123", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("hash: abc123")); // Whole short hash prints, no panic
        assert!(result.contains("chars:"));
    }

    #[test]
    fn test_print_peek_words_short_hash() {
        let opts = PeekOptions {
            lines: 10,
            head_only: false,
            tail_only: false,
            chars: false,
            words: true,
            quiet: false, // Show header, which prints the hash
        };
        let mut output = Vec::new();
        let content = "Hello beautiful world";
        print_peek_words(&mut output, "test.txt", "abc123", content, &opts, 1).unwrap();
        let result = String::from_utf8(output).unwrap();
        assert!(result.contains("hash: abc123")); // Whole short hash prints, no panic
        assert!(result.contains("words:"));
    }
}
