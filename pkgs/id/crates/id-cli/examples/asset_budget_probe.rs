//! Inspect one app slot offline from caller-supplied costs.
//! cargo run -p id-cli --example asset_budget_probe -- APP_TOML APP_ID SLOT COSTS_JSON [SHELL_CUTOFF_JSON]
//! COSTS_JSON maps slot IDs to object fields blob_bytes, entity_count,
//! audio_sources and complexity. Leave a field out if it was not measured.
//! SHELL_CUTOFF_JSON optionally holds the shell's PerformanceBudget fields,
//! for example {"max_blob_bytes":90}. Omitted fields add no cutoff.

use anyhow::{Context, Result, ensure};
use id_cli::app_manifest::{PerformanceBudget, parse_app_manifest};
use id_cli::asset_performance::{
    MeasuredAssetCost, choose_declared_asset, diagnose, intersect_cutoffs,
};
use serde_json::json;
use std::{collections::BTreeMap, env, fs::File, io::Read, path::Path};

const MAX_INPUT_BYTES: u64 = 256 * 1024;

fn read_input(path: &Path) -> Result<String> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "input must be a named regular file"
    );
    let mut data = Vec::new();
    File::open(path)?
        .take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX_INPUT_BYTES,
        "input must fit in 256 KiB"
    );
    Ok(String::from_utf8(data)?)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).take(6).collect();
    ensure!(
        (4..=5).contains(&args.len()),
        "usage: asset_budget_probe APP_TOML APP_ID SLOT COSTS_JSON [SHELL_CUTOFF_JSON]"
    );
    let app_id = args[1].to_str().context("app ID must be UTF-8")?;
    let slot = args[2].to_str().context("slot ID must be UTF-8")?;
    let app = parse_app_manifest(&read_input(Path::new(&args[0]))?, app_id)?;
    let costs: BTreeMap<String, MeasuredAssetCost> =
        serde_json::from_str(&read_input(Path::new(&args[3]))?)?;
    let shell_cutoff: Option<PerformanceBudget> = args
        .get(4)
        .map(|path| -> Result<PerformanceBudget> {
            serde_json::from_str(&read_input(Path::new(path))?).context("invalid shell cutoff")
        })
        .transpose()?;
    let primary = app
        .assets
        .as_ref()
        .and_then(|assets| assets.slots.iter().find(|candidate| candidate.id == slot))
        .context("unknown declared asset slot")?;
    let observation = *costs
        .get(slot)
        .context("no observation supplied for requested slot")?;
    let cutoff = intersect_cutoffs(
        [
            app.performance.as_ref(),
            primary.performance.as_ref(),
            shell_cutoff.as_ref(),
        ]
        .into_iter()
        .flatten(),
    );
    let choice = choose_declared_asset(&app, slot, shell_cutoff.as_ref(), &costs)
        .context("unable to assess requested slot")?;
    println!(
        "{}",
        json!({
            "slot": slot,
            "observations": "caller_supplied",
            "assets_loaded": false,
            "choice": choice,
            "primary_shortfalls": diagnose(&cutoff, observation),
        })
    );
    Ok(())
}
