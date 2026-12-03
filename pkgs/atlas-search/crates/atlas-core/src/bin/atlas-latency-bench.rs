//! atlas-latency-bench — the local latency harness for the
//! Atlas search benchmark protocol (#18632, design §4).
//!
//! Usage: `atlas-latency-bench <golden.json> [--heldout <path>]
//! [--shards 8,16,29,64] [--repetitions 5] [--hardware <label>]`
//! or `--help` / `--version`.
//!
//! Runs the monolith arm and the requested local fan-out arms
//! over the golden eval set and prints the
//! `atlas-latency-report/v1` JSON report to stdout. Fully
//! offline: no model, no database, no network, no cloud arms.
//!
//! Honesty boundary (Part C): no local timing is a performance
//! result. This runner proves the WorkloadSpec type, the §4.3
//! table shape, the §4.1 corpus-digest naming and the §4.4
//! eligibility recompute; the Turso/D1 arms and the dated §4
//! report remain gated on the published corpus snapshot and
//! approved credentials with a cost cap. See
//! `atlas_core::latency` for the full contract.
//!
//! Exit status: 0 on a completed report, 1 when a set fails to
//! parse/validate or the bench errors, 2 on usage errors.

use std::process::ExitCode;

use atlas_core::eval::EvalData;
use atlas_core::latency::{run_bench, BenchArms, CacheMode, WorkloadSpec};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut golden_path: Option<String> = None;
    let mut heldout_path: Option<String> = None;
    let mut shards: Vec<usize> = vec![8, 16, 29, 64];
    let mut repetitions: u32 = 5;
    let mut hardware = "local".to_string();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_usage();
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!(
                    "atlas-latency-bench {}",
                    atlas_core::version::version_string(env!("CARGO_PKG_VERSION"))
                );
                return ExitCode::SUCCESS;
            }
            "--heldout" => {
                i += 1;
                let Some(path) = args.get(i) else {
                    eprintln!("atlas-latency-bench: --heldout needs a path");
                    return ExitCode::from(2);
                };
                heldout_path = Some(path.clone());
            }
            "--shards" => {
                i += 1;
                let Some(list) = args.get(i) else {
                    eprintln!("atlas-latency-bench: --shards needs a comma list");
                    return ExitCode::from(2);
                };
                let mut parsed = Vec::new();
                for part in list.split(',') {
                    match part.trim().parse::<usize>() {
                        Ok(n) => parsed.push(n),
                        Err(_) => {
                            eprintln!(
                                "atlas-latency-bench: invalid shard count {part:?}"
                            );
                            return ExitCode::from(2);
                        }
                    }
                }
                shards = parsed;
            }
            "--repetitions" => {
                i += 1;
                let Some(n) = args.get(i).and_then(|v| v.parse::<u32>().ok()) else {
                    eprintln!("atlas-latency-bench: --repetitions needs a count ≥ 1");
                    return ExitCode::from(2);
                };
                repetitions = n;
            }
            "--hardware" => {
                i += 1;
                let Some(label) = args.get(i) else {
                    eprintln!("atlas-latency-bench: --hardware needs a label");
                    return ExitCode::from(2);
                };
                hardware = label.clone();
            }
            other if !other.starts_with('-') && golden_path.is_none() => {
                golden_path = Some(other.to_string());
            }
            other => {
                eprintln!("atlas-latency-bench: unexpected argument {other:?}");
                print_usage();
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    let Some(golden_path) = golden_path else {
        print_usage();
        return ExitCode::from(2);
    };

    let golden = match load_set(&golden_path) {
        Ok(set) => set,
        Err(e) => {
            eprintln!("atlas-latency-bench: {golden_path}: {e}");
            return ExitCode::from(1);
        }
    };
    let heldout = match &heldout_path {
        Some(path) => match load_set(path) {
            Ok(set) => Some(set),
            Err(e) => {
                eprintln!("atlas-latency-bench: {path}: {e}");
                return ExitCode::from(1);
            }
        },
        None => None,
    };

    let spec = WorkloadSpec {
        schema_version: 1,
        workload_id: "atlas-search-latency-v1".to_string(),
        operation: "search".to_string(),
        seed: 18632,
        tenants: 1,
        storage_shard_count: 1,
        db_bytes_target: 0,
        object_size_bytes: 0,
        concurrency: 1,
        cache_mode: CacheMode::Both,
        duration_seconds: 0,
        repetitions,
        region: "local".to_string(),
        hardware,
        dataset_digest: None,
    };
    let arms = BenchArms {
        fanout_shard_counts: shards,
    };

    match run_bench(&spec, &arms, &golden, heldout.as_ref()) {
        Ok(report) => {
            match serde_json::to_string_pretty(&report) {
                Ok(json) => println!("{json}"),
                Err(e) => {
                    eprintln!("atlas-latency-bench: cannot serialise report: {e}");
                    return ExitCode::from(1);
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("atlas-latency-bench: {e}");
            ExitCode::from(1)
        }
    }
}

fn load_set(path: &str) -> Result<EvalData, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    EvalData::from_json(&text).map_err(|e| e.to_string())
}

fn print_usage() {
    eprintln!(
        "usage: atlas-latency-bench <golden.json> [--heldout <path>] \
         [--shards 8,16,29,64] [--repetitions 5] [--hardware <label>]"
    );
}
