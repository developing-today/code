//! Preview a capacity forecast from caller-supplied observations only.
//!
//! Usage: cargo run -p id-worlds --example capacity_preview -- FIXTURE.json
//! The fixture supplies `now_secs`, and `curves` with `dimension`, `cap`,
//! and `samples` of `at_unix` and `value`. A dimension with no measured
//! values can be included with an empty samples array. No data is collected.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use id_worlds::capacity_honesty::{
    CapacityCurve, CapacityDimension, CapacitySample, HonestyThresholds, capacity_report,
};
use serde::Deserialize;
use serde_json::json;

const MAX_INPUT_BYTES: u64 = 256 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    now_secs: u64,
    curves: Vec<InputCurve>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputCurve {
    dimension: String,
    cap: u64,
    samples: Vec<InputSample>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputSample {
    at_unix: u64,
    value: u64,
}

fn load(path: &Path) -> Result<Input> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "fixture must be a named regular file"
    );
    let mut raw = Vec::new();
    File::open(path)?
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut raw)?;
    ensure!(
        raw.len() as u64 <= MAX_INPUT_BYTES,
        "fixture must fit in 256 KiB"
    );
    serde_json::from_slice(&raw).context("invalid capacity fixture")
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).take(2).collect();
    ensure!(args.len() == 1, "usage: capacity_preview FIXTURE.json");
    let fixture = load(Path::new(&args[0]))?;
    ensure!(
        (1..=3).contains(&fixture.curves.len()),
        "provide one to three curves"
    );
    let mut seen = BTreeSet::new();
    let mut curves = Vec::with_capacity(fixture.curves.len());
    for curve in fixture.curves {
        let dimension = match curve.dimension.as_str() {
            "members" => CapacityDimension::Members,
            "storage_bytes" => CapacityDimension::StorageBytes,
            "fan_out" => CapacityDimension::FanOut,
            _ => bail!("unknown capacity dimension {:?}", curve.dimension),
        };
        ensure!(
            seen.insert(dimension),
            "duplicate capacity dimension {}",
            dimension.as_str()
        );
        curves.push(CapacityCurve {
            dimension,
            cap: curve.cap,
            samples: curve
                .samples
                .into_iter()
                .map(|sample| CapacitySample {
                    at_unix: sample.at_unix,
                    value: sample.value,
                })
                .collect(),
        });
    }
    let report = capacity_report(&curves, fixture.now_secs, &HonestyThresholds::default());
    println!(
        "{}",
        json!({
            "observations": "caller_supplied",
            "most_urgent": report.most_urgent().map(|entry| entry.dimension),
            "report": report,
        })
    );
    Ok(())
}
