//! Exercise the original archived calculator through the native ID sandbox.
//! Run only on trusted archive fixtures verified by the preservation script.
use std::{env, fs};

use anyhow::{Context, Result, ensure};
use id_worlds::sandbox::{Sandbox, SandboxLimits};
use serde_json::{Value, json};

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).take(3).collect();
    ensure!(
        args.len() == 2,
        "Usage: archived_calc VERIFIED_WASM ARCHIVED_SNAPSHOT"
    );
    let wasm = fs::read(&args[0]).context("read verified Wasm")?;
    let saved = fs::read(&args[1]).context("read archived snapshot")?;
    let expected: Value = serde_json::from_slice(&saved)?;
    let sandbox = Sandbox::compile(&wasm, SandboxLimits::default())?;
    let mut reference = sandbox.instantiate(0)?;
    reference.update(1, b"0.1 + 0.2")?;
    reference.update(1, b"m+")?;
    let reference_save = reference.snapshot()?.context("reference has no snapshot")?;
    ensure!(
        serde_json::from_slice::<Value>(&reference_save)? == expected,
        "independent replay"
    );

    let mut reopened = sandbox.instantiate(0)?;
    let empty = reopened.snapshot()?.context("new guest has no snapshot")?;
    ensure!(
        serde_json::from_slice::<Value>(&empty)? != expected,
        "fresh guest must start empty"
    );
    reopened.restore(&saved)?;
    let restored = reopened
        .snapshot()?
        .context("restored guest has no snapshot")?;
    ensure!(
        serde_json::from_slice::<Value>(&restored)? == expected,
        "archived tape differs"
    );
    let restored_records = reopened.records()?.context("guest has no records")?;
    ensure!(
        Some(restored_records) == reference.records()?,
        "restored records differ"
    );

    reopened.update(1, b"ans * 3")?;
    reference.update(1, b"ans * 3")?;
    let next = reopened.snapshot()?.context("guest has no next snapshot")?;
    ensure!(
        Some(&next) == reference.snapshot()?.as_ref(),
        "replayed tape differs"
    );
    let data: Value = serde_json::from_slice(&next)?;
    ensure!(
        data["ans"] == "0.9" && data["mem"] == "0.3" && data["steps"] == 3,
        "next state differs"
    );
    ensure!(
        data["tape"][1] == json!({"expr": "ans * 3", "result": "0.9"}),
        "new tape row differs"
    );
    ensure!(
        reopened.records()? == reference.records()? && reopened.view()? == reference.view()?,
        "next projection differs"
    );
    ensure!(fs::read(&args[1])? == saved, "archive file changed");
    println!("ARCHIVED_CALC_NATIVE_SANDBOX_OK");
    Ok(())
}
