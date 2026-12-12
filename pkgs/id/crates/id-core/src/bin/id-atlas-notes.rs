//! Start the unpacked Atlas Notes app or validate a host-private retrieval operation.
use std::io;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result};
use id_core::discovery_search::{
    ReaderScope, SearchDocument, SearchRequest, SearchResponse, open_exact_revision,
    search_local_exact,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Operation {
    Search {
        documents: Vec<SearchDocument>,
        request: SearchRequest,
    },
    Open {
        documents: Vec<SearchDocument>,
        reader: ReaderScope,
        generation: String,
        response: SearchResponse,
        index: usize,
    },
}

fn contract(op: Operation) -> Result<Value> {
    match op {
        Operation::Search { documents, request } => {
            Ok(json!(search_local_exact(&documents, &request)))
        }
        Operation::Open {
            documents,
            reader,
            generation,
            response,
            index,
        } => {
            let hit = response.hits.get(index).context("result expired")?;
            let opened = open_exact_revision(&response, hit, &reader, &generation, &documents)?;
            Ok(
                json!({"source": opened.source, "text": opened.text, "provenance_id": opened.provenance_id}),
            )
        }
    }
}

fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--contract") {
        let op = serde_json::from_reader(io::stdin().lock())?;
        serde_json::to_writer(io::stdout().lock(), &contract(op)?)?;
        return Ok(());
    }
    let app_root = std::env::var_os("ID_APPS_DIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("atlas-notes"))
        .or_else(|| {
            ["apps/atlas-notes", "pkgs/id/apps/atlas-notes"]
                .into_iter()
                .map(PathBuf::from)
                .find(|p| p.join("app.toml").is_file())
        })
        .context("set ID_APPS_DIR to the directory containing the unpacked Atlas Notes app")?;
    let text = args.first().is_some_and(|arg| arg == "text");
    if text {
        args.remove(0);
    }
    let script = if text { "stdio/main.py" } else { "serve.py" };
    let mut command = Command::new("python3");
    command
        .arg("-I")
        .arg(app_root.join(script))
        .args(args)
        .env("ID_ATLAS_NOTES_CONTRACT", std::env::current_exe()?);
    let access_helper = std::env::current_exe()?.with_file_name("id-atlas-notes-access");
    if access_helper.is_file() {
        command.env("ID_ATLAS_NOTES_ACCESS", access_helper);
    }
    // Forward the launcher's PID and signals to the app, including shutdown
    // that cleans up its isolated Atlas child process.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec().into())
    }
    #[cfg(not(unix))]
    {
        let status = command.status()?;
        anyhow::ensure!(status.success(), "Atlas Notes exited with {status}");
        Ok(())
    }
}
