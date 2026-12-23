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

use std::collections::HashSet;
use std::process::ExitCode;

use atlas_core::cold_roundtrip::{
    RoundtripReport, RoundtripRun, cold_roundtrip_verify, sample_pack_request,
};

type VersionFingerprint = (String, u64, String, usize, usize);

fn validate_cli_args(args: &[String]) -> Result<(), String> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "this tool declares its whole command line (#3352): it takes no arguments, got {}",
            args.join(" ")
        ))
    }
}

fn validate_report_invariants(
    codec: &str,
    report: &RoundtripReport,
) -> Result<Vec<VersionFingerprint>, String> {
    if report.shard_id.trim().is_empty() {
        return Err(format!("span codec {codec}: empty shard_id in report"));
    }
    if report.versions.is_empty() {
        return Err(format!("span codec {codec}: zero versions verified"));
    }
    if report.spans_checked() == 0 {
        return Err(format!("span codec {codec}: zero spans checked"));
    }
    let mut seen_versions: HashSet<(&str, u64)> = HashSet::new();
    let mut fingerprints: Vec<VersionFingerprint> = Vec::with_capacity(report.versions.len());
    for v in &report.versions {
        if v.file_id.trim().is_empty() {
            return Err(format!("span codec {codec}: empty file_id in report"));
        }
        if v.content_hash.trim().is_empty() {
            return Err(format!(
                "span codec {codec}: empty content_hash for ({}, {})",
                v.file_id, v.version_seq
            ));
        }
        if v.vector_model_mismatch {
            return Err(format!(
                "span codec {codec}: unexpected vector_model_mismatch for ({}, {})",
                v.file_id, v.version_seq
            ));
        }
        if !seen_versions.insert((v.file_id.as_str(), v.version_seq)) {
            return Err(format!(
                "span codec {codec}: duplicate version ({}, {}) in report",
                v.file_id, v.version_seq
            ));
        }
        fingerprints.push((
            v.file_id.clone(),
            v.version_seq,
            v.content_hash.clone(),
            v.spans_checked,
            v.vectors_checked,
        ));
    }
    fingerprints.sort();
    Ok(fingerprints)
}

fn verify_cross_codec_parity(
    baseline_codec: &str,
    baseline: &[VersionFingerprint],
    codec: &str,
    candidate: &[VersionFingerprint],
) -> Result<(), String> {
    if baseline != candidate {
        return Err(format!(
            "cross-codec divergence between '{baseline_codec}' and '{codec}':              restored version fingerprints do not match"
        ));
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(msg) = validate_cli_args(&args) {
        eprintln!("usage: atlas-cold-roundtrip-verify");
        eprintln!("{msg}");
        return ExitCode::from(2);
    }

    let mut baseline: Option<(&str, Vec<VersionFingerprint>)> = None;

    for codec in ["none", "zstd"] {
        let req = sample_pack_request(codec);
        let run = RoundtripRun {
            restore_run_id: "cold-roundtrip-verify".to_string(),
            restored_at: "1970-01-01T00:00:00Z".to_string(),
            current_vector_model: req.vector_model.clone(),
        };
        match cold_roundtrip_verify(&req, &run) {
            Ok(report) => {
                let fingerprints = match validate_report_invariants(codec, &report) {
                    Ok(fp) => fp,
                    Err(e) => {
                        eprintln!("cold-roundtrip-verify: FAIL ({e})");
                        return ExitCode::from(1);
                    }
                };
                if let Some((base_codec, base_fp)) = &baseline {
                    if let Err(e) =
                        verify_cross_codec_parity(base_codec, base_fp, codec, &fingerprints)
                    {
                        eprintln!("cold-roundtrip-verify: FAIL ({e})");
                        return ExitCode::from(1);
                    }
                } else {
                    baseline = Some((codec, fingerprints));
                }
                println!(
                    "shard {} (span codec {codec}): {} versions verified,                      {} spans by content hash, {} vectors bit-identical",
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

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_core::cold_roundtrip::VerifiedVersion;

    fn sample_version(file_id: &str, seq: u64, hash: &str) -> VerifiedVersion {
        VerifiedVersion {
            file_id: file_id.to_string(),
            version_seq: seq,
            content_hash: hash.to_string(),
            spans_checked: 2,
            vectors_checked: 1,
            vector_model_mismatch: false,
        }
    }

    #[test]
    fn cli_contract_rejects_any_argument() {
        assert!(validate_cli_args(&[]).is_ok());
        let err = validate_cli_args(&["--codec".to_string()]).expect_err("args must fail");
        assert!(err.contains("#3352"), "{err}");
    }

    #[test]
    fn report_invariants_reject_empty_duplicate_and_vector_mismatch() {
        let empty = RoundtripReport {
            shard_id: "shard-1".to_string(),
            versions: Vec::new(),
        };
        assert!(validate_report_invariants("none", &empty).is_err());

        let dup = RoundtripReport {
            shard_id: "shard-1".to_string(),
            versions: vec![
                sample_version("f1", 1, "abc"),
                sample_version("f1", 1, "abc"),
            ],
        };
        assert!(validate_report_invariants("none", &dup).is_err());

        let mut mismatch_v = sample_version("f1", 1, "abc");
        mismatch_v.vector_model_mismatch = true;
        let mismatch = RoundtripReport {
            shard_id: "shard-1".to_string(),
            versions: vec![mismatch_v],
        };
        assert!(validate_report_invariants("zstd", &mismatch).is_err());
    }

    #[test]
    fn cross_codec_parity_rejects_divergent_hashes() {
        let a = validate_report_invariants(
            "none",
            &RoundtripReport {
                shard_id: "s1".to_string(),
                versions: vec![sample_version("f1", 1, "hash-a")],
            },
        )
        .expect("valid report");
        let b = validate_report_invariants(
            "zstd",
            &RoundtripReport {
                shard_id: "s2".to_string(),
                versions: vec![sample_version("f1", 1, "hash-b")],
            },
        )
        .expect("valid report");
        assert!(verify_cross_codec_parity("none", &a, "zstd", &a).is_ok());
        assert!(verify_cross_codec_parity("none", &a, "zstd", &b).is_err());
    }
}
