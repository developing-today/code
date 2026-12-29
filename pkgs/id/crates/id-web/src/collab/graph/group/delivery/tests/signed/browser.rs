//! The normal Rust suite uses the fixed frame. On Fleet, the same sequence
//! drives three live Chromium contexts using private stdin/stdout only.
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use anyhow::{Context as _, Result, ensure};
use serde_json::Value;

pub(super) struct Editors(Option<Child>);

impl Editors {
    pub(super) fn start() -> Result<Self> {
        if std::env::var_os("ID_GRAPH_GROUP_BROWSER").is_none() {
            return Ok(Self(None));
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let child = Command::new("node")
            .arg("scripts/collab-group-browser.mjs")
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        Ok(Self(Some(child)))
    }

    fn exchange(child: &mut Child, request: &Value) -> Result<Value> {
        let input = child.stdin.as_mut().context("browser stdin")?;
        writeln!(input, "{request}")?;
        let mut response = String::new();
        let output = child.stdout.as_mut().context("browser stdout")?;
        ensure!(
            BufReader::new(output).read_line(&mut response)? > 0,
            "browser disconnected"
        );
        Ok(serde_json::from_str(&response)?)
    }

    pub(super) fn edit(&mut self, request: Value, version: u64) -> Result<Vec<u8>> {
        let Some(child) = &mut self.0 else {
            return super::super::frame(version);
        };
        let response = Self::exchange(child, &request)?;
        ensure!(response["version"] == version, "wrong browser position");
        Ok(serde_json::from_value(response["frame"].clone())?)
    }

    pub(super) fn accept(&mut self, request: Value) -> Result<()> {
        if let Some(child) = &mut self.0 {
            ensure!(
                Self::exchange(child, &request)?["accepted"] == true,
                "editor refused operation"
            );
        }
        Ok(())
    }

    pub(super) fn finish(mut self, request: Value) -> Result<()> {
        self.accept(request)?;
        if let Some(mut child) = self.0.take() {
            ensure!(child.wait()?.success(), "group editor proof failed");
        }
        Ok(())
    }
}

impl Drop for Editors {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
