//! Exercise the public-cache binary over the native host boundary.
use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};
use serde_json::{Value, json};

#[test]
fn test_stdio_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("host.redb");
    let executable = std::env::var_os("CARGO_BIN_EXE_id-ordered-cache")
        .or_else(|| option_env!("CARGO_BIN_EXE_id-ordered-cache").map(Into::into))
        .context("Cargo or the test runner must provide CARGO_BIN_EXE_id-ordered-cache")?;
    let run = |input: Value| -> Result<Value> {
        let mut helper = Command::new(&executable)
            .arg(&path)
            .arg("64")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        writeln!(helper.stdin.take().context("stdin")?, "{input}")?;
        let output = helper.wait_with_output()?;
        assert!(output.status.success());
        Ok(serde_json::from_slice(&output.stdout)?)
    };
    assert_eq!(
        run(json!({"op":"set","key":"x","hex":"00ab"}))?,
        json!({"ok":true,"value":0})
    );
    assert_eq!(
        run(json!({"op":"get","key":"x"}))?,
        json!({"ok":true,"value":"00ab"})
    );
    assert_eq!(
        run(json!({"op":"other"}))?,
        json!({"ok":false,"reason":"invalid"})
    );
    Ok(())
}
