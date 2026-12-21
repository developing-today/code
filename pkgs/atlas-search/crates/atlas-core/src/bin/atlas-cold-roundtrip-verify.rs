//! atlas-cold-roundtrip-verify — the standalone `cold-roundtrip-verify`
//! tool: the §7 round-trip integrity check of the #6042 cold-tier
//! shard format (design
//! `doc/2026-11-10T20-06-24Z_design_atlas_cold_tier_shard_format/`,
//! follow-on 4 in #8230).
//!
//! Command-line contract (operator-script argument contract, #3352):
//! the whole command line is declared here —
//!
//!   atlas-cold-roundtrip-verify
//!
//! The tool takes NO arguments. Anything on the command line is a
//! usage error (exit 2) reported before any work happens. The check
//! itself: pack the tool's sample hot corpus hot → cold with the
//! shard writer, restore it cold → hot into a scratch store with
//! the restore importer, and compare spans, content hashes,
//! vectors, and manifest fields per §7, once per span codec the
//! format spells (`none`, `zstd`). Exit 0 with a per-version report
//! when every comparison holds; exit 1 with the failure — naming
//! the version and the first divergent span — otherwise. The check
//! never degrades to a warning.

use std::process::ExitCode;

use atlas_core::cold_roundtrip::{RoundtripRun, cold_roundtrip_verify, sample_pack_request};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        eprintln!("usage: atlas-cold-roundtrip-verify");
        eprintln!(
            "this tool declares its whole command line (#3352): it takes no arguments, \
             got {}",
            args.join(" ")
        );
        return ExitCode::from(2);
    }

    for codec in ["none", "zstd"] {
        let req = sample_pack_request(codec);
        let run = RoundtripRun {
            restore_run_id: "cold-roundtrip-verify".to_string(),
            restored_at: "1970-01-01T00:00:00Z".to_string(),
            current_vector_model: req.vector_model.clone(),
        };
        match cold_roundtrip_verify(&req, &run) {
            Ok(report) => {
                println!(
                    "shard {} (span codec {codec}): {} versions verified, \
                     {} spans by content hash, {} vectors bit-identical",
                    report.shard_id,
                    report.versions.len(),
                    report.spans_checked(),
                    report.vectors_checked(),
                );
                for version in &report.versions {
                    println!(
                        "  version ({}, {}): content_hash {} — {} spans, {} vectors",
                        version.file_id,
                        version.version_seq,
                        version.content_hash,
                        version.spans_checked,
                        version.vectors_checked,
                    );
                }
            }
            Err(e) => {
                eprintln!("cold-roundtrip-verify: FAIL (span codec {codec}): {e}");
                return ExitCode::from(1);
            }
        }
    }
    println!("cold-roundtrip-verify: OK");
    ExitCode::SUCCESS
}
