//! Print a restore-drill plan from a local fixture; do not run any drills.
//!
//! Usage: cargo run -p id-worlds --example drill_plan_preview -- FIXTURE.json
//! The fixture names `now_secs`, `worlds`, `records` (drill receipt objects),
//! and optional positive `max_per_run`. `next_run_at_secs` is a recommendation,
//! or JSON null with nothing to schedule. This never opens a host data root.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use id_worlds::host_drill::DrillRecord;
use id_worlds::host_drill_schedule::{DrillCadence, plan_drills};
use serde::Deserialize;
use serde_json::json;

const MAX_INPUT_BYTES: u64 = 256 * 1024;
const MAX_WORLDS: usize = 256;
const MAX_RECORDS: usize = 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    now_secs: u64,
    worlds: Vec<String>,
    records: Vec<DrillRecord>,
    max_per_run: Option<usize>,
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
    serde_json::from_slice(&raw).context("invalid drill plan fixture")
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).take(2).collect();
    ensure!(args.len() == 1, "usage: drill_plan_preview FIXTURE.json");
    let fixture = load(Path::new(&args[0]))?;
    ensure!(
        fixture.worlds.len() <= MAX_WORLDS,
        "fixture exceeds world limit"
    );
    ensure!(
        fixture.records.len() <= MAX_RECORDS,
        "fixture exceeds record limit"
    );
    ensure!(
        fixture.worlds.iter().all(|world| !world.is_empty()
            && world.trim() == world
            && !world.chars().any(char::is_control)),
        "world names must be nonempty, unpadded text"
    );
    ensure!(
        fixture
            .max_per_run
            .is_none_or(|limit| (1..=MAX_WORLDS).contains(&limit)),
        "max_per_run must be between 1 and {MAX_WORLDS}"
    );
    let cadence = DrillCadence {
        max_per_run: fixture.max_per_run,
        ..DrillCadence::default()
    };
    let plan = plan_drills(
        &fixture.records,
        &fixture.worlds,
        fixture.now_secs,
        &cadence,
    );
    println!(
        "{}",
        json!({
            "mode": "plan_only",
            "drills_started": 0,
            "next_run_at_secs": plan.next_run_at_secs(),
            "plan": plan,
        })
    );
    Ok(())
}
