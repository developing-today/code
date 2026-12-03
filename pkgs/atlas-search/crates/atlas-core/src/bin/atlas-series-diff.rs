//! atlas-series-diff — the cross-time comparison report over
//! the query archive (design
//! `doc/2026-12-02T22-57-34Z_design_atlas_query_as_data_9099`
//! section 4.3; slice G6, #18612).
//!
//! Usage: `atlas-series-diff <archive.jsonl>...`
//! (`--help` prints the usage line, `--version` the version;
//! both exit 0.)
//!
//! Each argument is one daily query-archive file (section 4.2:
//! `atlas-query-archive-YYYY-MM-DD.jsonl`, decompressed from its
//! `.zst` cold-tier form by the caller). Every line is one
//! archived answer; lines that are not archived answers are
//! skipped by the report builder, never fatal. The report —
//! every series, its `served_set_hash` changes, the rank diff at
//! each change, and the `versions` fields that changed — is
//! printed to stdout as canonical JSON (sorted keys, no
//! whitespace), so two runs over the same archive diff clean.
//!
//! Declared command line (operator contract #3352): only the
//! archive file paths above, plus `--help` / `--version` as the
//! sole argument. Anything else is a usage error, exit 2, before
//! any file is read.

use std::process::ExitCode;

use serde_json::Value as Json;

const USAGE: &str = "usage: atlas-series-diff <archive.jsonl>...";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--help") if args.len() == 1 => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some("--version") if args.len() == 1 => {
            println!("atlas-series-diff {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    if args.is_empty() || args.iter().any(|a| a.starts_with("--")) {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let mut values: Vec<Json> = Vec::new();
    for path in &args {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) => {
                eprintln!("atlas-series-diff: cannot read {path}: {e}");
                return ExitCode::FAILURE;
            }
        };
        for (i, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            match serde_json::from_str::<Json>(line) {
                Ok(value) => values.push(value),
                Err(e) => {
                    eprintln!(
                        "atlas-series-diff: {path}:{}: invalid JSON: {e}",
                        i + 1
                    );
                    return ExitCode::FAILURE;
                }
            }
        }
    }
    println!("{}", atlas_core::series_diff::report_text(&values));
    ExitCode::SUCCESS
}
