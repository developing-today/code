//! Private stdio adapter for the native Launchpad host. Arguments are the
//! absolute redb filename and the logical byte quota. No network listener.

use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use id_store::ordered_cache::OrderedCache;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Command {
    Get { key: String },
    Set { key: String, hex: String },
    Keep { keys: Vec<String> },
    Delete { key: String },
    Remove { key: String },
}

fn execute(cache: &OrderedCache, command: Command) -> Result<Value> {
    match command {
        Command::Get { key } => Ok(json!(cache.get(&key)?.map(hex::encode))),
        Command::Set { key, hex } => Ok(json!(cache.put(&key, &hex::decode(hex)?)?)),
        Command::Keep { keys } => {
            cache.keep(&keys)?;
            Ok(Value::Null)
        }
        Command::Delete { key } => {
            cache.remove(&key, false)?;
            Ok(Value::Null)
        }
        Command::Remove { key } => {
            cache.remove(&key, true)?;
            Ok(Value::Null)
        }
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().context("missing path")?);
    let budget = args
        .next()
        .context("missing quota")?
        .to_string_lossy()
        .parse::<u64>()?;
    ensure!(
        path.is_absolute() && args.next().is_none(),
        "invalid invocation"
    );
    let cache = OrderedCache::open(&path, budget)?;
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut line = Vec::new();
    loop {
        line.clear();
        let count = input.by_ref().take(300_000).read_until(b'\n', &mut line)?;
        if count == 0 {
            break;
        }
        ensure!(line.last() == Some(&b'\n'), "incomplete or excessive input");
        let result = match serde_json::from_slice::<Command>(&line) {
            Ok(command) => match execute(&cache, command) {
                Ok(value) => json!({"ok": true, "value": value}),
                Err(e) => {
                    let reason = match e.to_string().as_str() {
                        "quota" => "quota",
                        "kept" => "kept",
                        "missing" => "missing",
                        _ => "unavailable",
                    };
                    json!({"ok": false, "reason": reason})
                }
            },
            Err(_) => json!({"ok": false, "reason": "invalid"}),
        };
        writeln!(out, "{result}")?;
        out.flush()?;
    }
    Ok(())
}
