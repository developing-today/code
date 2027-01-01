//! Local cartridge mode shared by the native and terminal binaries.
//! No world connection is opened, and the adapter child inherits no credentials.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

const SYSTEMS: &str = "wasm4 chip8 superchip xochip tic80 uxn zmachine glulx pico8 microw8 pyxel vircon32 liko12 zzt makecode-arcade lowres-nx nes gb gbc gba dos snes genesis psx n64";
const HOST: &str = include_str!("host.mjs");
const MAX_FILE: u64 = 16 * 1024 * 1024;
const USAGE: &str = "--cartridges | --cartridge-notices | --cartridge ID [--file FILE]";
pub const HELP: &str = "Esc quit · F2 pause · F3 step · F5 save · F8 restore · F9 reset";

pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub meta: Value,
}

impl Frame {
    fn read(from: &mut impl Read) -> Result<Self> {
        let mut prefix = [0; 4];
        from.read_exact(&mut prefix)?;
        let size = usize::try_from(u32::from_be_bytes(prefix))?;
        ensure!((1..=65_536).contains(&size), "invalid metadata size");
        let mut header = vec![0; size];
        from.read_exact(&mut header)?;
        let meta: Value = serde_json::from_slice(&header)?;
        let dimension = |field: &str| -> Result<usize> {
            let value = meta[field].as_u64().context("missing frame dimension")?;
            ensure!((1..=2048).contains(&value), "invalid frame dimension");
            Ok(usize::try_from(value)?)
        };
        let width = dimension("width")?;
        let height = dimension("height")?;
        let mut pixels = vec![0; width * height * 4];
        from.read_exact(&mut pixels)?;
        Ok(Self {
            width,
            height,
            pixels,
            meta,
        })
    }
}

pub struct Session {
    child: Child,
    requests: SyncSender<Vec<u8>>,
    frames: Receiver<Result<Frame>>,
    pub frame: Frame,
    pub title: String,
    pub input: String,
    pub text_mode: bool,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn assets() -> Result<PathBuf> {
    let root = option_env!("ID_CARTRIDGE_ROOT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../id-explorer"),
        PathBuf::from,
    );
    root.canonicalize()
        .context("locate packaged cartridge assets")
}

fn read_cart(file: Option<&str>) -> Result<Vec<u8>> {
    let Some(path) = file else {
        return Ok(Vec::new());
    };
    let input = File::open(path)?;
    ensure!(input.metadata()?.is_file(), "expected a regular file");
    let mut bytes = Vec::new();
    input.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    ensure!(
        !bytes.is_empty() && bytes.len() as u64 <= MAX_FILE,
        "bad cartridge size"
    );
    Ok(bytes)
}

impl Session {
    fn start(id: &str, path: Option<&str>) -> Result<Self> {
        ensure!(
            SYSTEMS.split_whitespace().any(|s| s == id),
            "unknown system"
        );
        let bytes = read_cart(path)?;
        let filename = path
            .and_then(|name| Path::new(name).file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("cartridge");
        let root = assets()?;
        let mut child = Command::new(option_env!("ID_CARTRIDGE_NODE").unwrap_or("node"))
            .env_clear()
            .arg("--permission")
            .arg(format!("--allow-fs-read={}", root.display()))
            .args(["--no-addons", "--input-type=module", "--eval", HOST, "--"])
            .arg(root)
            .arg(id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("start restricted cartridge host (Node 24 required)")?;
        let mut writer = child.stdin.take().context("missing command pipe")?;
        let mut reader = child.stdout.take().context("missing display pipe")?;
        let (requests, commands) = sync_channel::<Vec<u8>>(1);
        let (images, frames) = sync_channel(1);
        std::thread::spawn(move || {
            while let Ok(command) = commands.recv() {
                if writer.write_all(&command).is_err() {
                    break;
                }
                let frame = Frame::read(&mut reader);
                let failed = frame.is_err();
                if images.send(frame).is_err() || failed {
                    break;
                }
            }
        });
        let mut session = Self {
            child,
            requests,
            frames,
            frame: Frame {
                width: 0,
                height: 0,
                pixels: Vec::new(),
                meta: Value::Null,
            },
            title: String::new(),
            input: String::new(),
            text_mode: matches!(id, "glulx" | "zmachine"),
        };
        let load = json!({"op":"load", "size":bytes.len(), "filename":filename});
        session.exchange(&load, &bytes)?;
        let meta = &session.frame.meta;
        ensure!(meta["systemId"] == id, "wrong cartridge host");
        let credit = meta["credit"]
            .as_str()
            .context("missing cartridge credit")?;
        let notice = meta["notice"].as_str().context("missing system notice")?;
        session.title = format!("{id} · {credit} · {notice} · --cartridge-notices");
        Ok(session)
    }

    fn exchange(&mut self, command: &Value, body: &[u8]) -> Result<()> {
        let header = serde_json::to_vec(command)?;
        ensure!(header.len() <= 65_536, "oversized cartridge command");
        let mut message = u32::try_from(header.len())?.to_be_bytes().to_vec();
        message.extend(header);
        message.extend_from_slice(body);
        self.requests
            .try_send(message)
            .context("cartridge host unavailable")?;
        // A stalled guest must not trap either presenter in a blocking read.
        self.frame = self
            .frames
            .recv_timeout(Duration::from_secs(5))
            .context("cartridge host exited or timed out")??;
        Ok(())
    }

    pub fn tick(&mut self, keys: &[String], control: Option<&str>) -> Result<()> {
        let mut line = String::new();
        if self.text_mode {
            for key in keys {
                match key.as_str() {
                    "Enter" => line = std::mem::take(&mut self.input),
                    "Backspace" => {
                        self.input.pop();
                    }
                    _ if key.chars().count() == 1 && self.input.len() < 1024 => {
                        self.input.push_str(key);
                    }
                    _ => {}
                }
            }
        }
        let buttons = if self.text_mode { &[][..] } else { keys };
        let command = match control {
            Some("step") => json!({"op":"frame", "step":true}),
            Some(name) => json!({"op":name}),
            None => json!({"op":"frame", "down":buttons, "up":buttons, "line":line}),
        };
        self.exchange(&command, &[])
    }

    pub fn status(&self) -> String {
        let state = if self.frame.meta["paused"] == true {
            "Paused"
        } else {
            "Playing"
        };
        let save = if self.frame.meta["saved"] == true {
            " · Saved"
        } else {
            ""
        };
        format!("{state}{save} · {HELP}  {}", self.input)
    }
}

pub fn dispatch(present: fn(Session) -> Result<()>) -> Result<bool> {
    let mut args = std::env::args().skip(1);
    let Some(mode) = args.next() else {
        return Ok(false);
    };
    match mode.as_str() {
        "--cartridges" if args.next().is_none() => println!("{USAGE}\n{SYSTEMS}\n{HELP}"),
        "--cartridge-notices" if args.next().is_none() => {
            let path = assets()?.join("platforms/notices/THIRD_PARTY_NOTICES.md");
            print!("{}", std::fs::read_to_string(path)?);
        }
        "--cartridge" => {
            let id = args.next().context(USAGE)?;
            let file = match args.next().as_deref() {
                None => None,
                Some("--file") => Some(args.next().context(USAGE)?),
                _ => bail!("{USAGE}"),
            };
            ensure!(args.next().is_none(), "{USAGE}");
            present(Session::start(&id, file.as_deref())?)?;
        }
        "--cartridges" | "--cartridge-notices" => bail!("{USAGE}"),
        _ => return Ok(false),
    }
    Ok(true)
}

/// Drive the same restricted Node host and pipes as both interactive shells.
#[cfg(test)]
pub(super) fn exercise_all(present: fn(Session) -> Result<()>) -> Result<()> {
    let mut profiles = std::collections::BTreeSet::new();
    for id in SYSTEMS.split_whitespace() {
        ensure!(profiles.insert(id), "duplicate cabinet {id}");
        let mut game = Session::start(id, None).with_context(|| format!("boot {id}"))?;
        let first = &game.frame.meta;
        for field in ["profile", "credit", "notice"] {
            let label = first[field].as_str().context("missing first-frame label")?;
            ensure!(!label.trim().is_empty(), "empty {field} for {id}");
            if field != "profile" {
                ensure!(
                    game.title.contains(label),
                    "missing {field} in {id} heading"
                );
            }
        }
        let saved = game.frame.pixels.clone();
        game.tick(&[], Some("pause"))?;
        ensure!(game.frame.meta["paused"] == true, "pause failed for {id}");
        game.tick(&[], Some("save"))?;
        ensure!(game.frame.meta["saved"] == true, "save failed for {id}");
        game.tick(&[], Some("step"))?;
        game.tick(&[], Some("restore"))?;
        ensure!(
            game.frame.pixels == saved,
            "different pixels on restore for {id}"
        );
        present(game).with_context(|| format!("present {id}"))?;
    }
    ensure!(profiles.len() == 25, "incomplete cabinet inventory");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_rejects_truncated_or_unbounded_frame_dimensions() {
        for raw in [
            "{}",
            r#"{"width":0,"height":1}"#,
            r#"{"width":2049,"height":4}"#,
        ] {
            let mut payload = u32::try_from(raw.len())
                .unwrap_or_default()
                .to_be_bytes()
                .to_vec();
            payload.extend_from_slice(raw.as_bytes());
            assert!(Frame::read(&mut payload.as_slice()).is_err());
        }
    }
}
