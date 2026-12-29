//! Inspect declared role differences from an offline semantic-markup fixture.
//! Run the example through Fleet; it does not open a browser or a native UI.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

use id_render::tooling::{Artefact, TargetOutcome, TargetPlan, compare_web_native_roles, preview};

const MAX_BYTES: u64 = 1_048_576;
const USAGE: &str = "Usage: role_preview [--check] [--json] <mac|windows|gnome|all> <fixture.xml|-> (use - to read standard input)";

fn read_fixture(path: &Path) -> Result<String, String> {
    if !fs::metadata(path).map_err(|e| e.to_string())?.is_file() {
        return Err("fixture must be a regular file".to_owned());
    }
    read_source(File::open(path).map_err(|e| e.to_string())?)
}

fn read_source(reader: impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(format!("fixture exceeds {MAX_BYTES} bytes"));
    }
    String::from_utf8(bytes).map_err(|_| "fixture is not UTF-8".to_owned())
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "--help") && args.len() == 1 {
        println!("{USAGE}");
        return Ok(());
    }
    let mut check = false;
    let mut json = false;
    while let Some(arg) = args.peek().and_then(|arg| arg.to_str()) {
        match arg {
            "--check" if !check => check = true,
            "--json" if !json => json = true,
            _ => break,
        }
        args.next();
    }
    let target = args.next().ok_or_else(|| USAGE.to_owned())?;
    let native_target = target.to_str().ok_or_else(|| USAGE.to_owned())?;
    let native_targets: &[&str] = match native_target {
        "all" => &["mac", "windows", "gnome"],
        "mac" | "windows" | "gnome" => std::slice::from_ref(&native_target),
        _ => return Err(USAGE.to_owned()),
    };
    let path = args.next().ok_or_else(|| USAGE.to_owned())?;
    if args.next().is_some() {
        return Err(USAGE.to_owned());
    }
    let source = if path == "-" {
        read_source(io::stdin().lock())?
    } else {
        read_fixture(Path::new(&path))?
    };
    let mut plans = vec![TargetPlan::new("web")];
    plans.extend(native_targets.iter().map(|target| TargetPlan::new(*target)));
    let preview = preview(&source, &plans)
        .map_err(|errors| format!("fixture could not be parsed: {errors:?}"))?;
    let Some(TargetOutcome::Rendered {
        artefact: Artefact::Web(web),
        ..
    }) = preview.outcome("web")
    else {
        return Err(format!(
            "web preview unavailable: {:?}",
            preview.outcome("web")
        ));
    };
    let mut mismatched = false;
    let mut unavailable = Vec::new();
    let mut comparisons = Vec::new();
    for &native_target in native_targets {
        let outcome = preview.outcome(native_target);
        let Some(TargetOutcome::Rendered {
            artefact: Artefact::Native(native),
            ..
        }) = outcome
        else {
            let error = format!("{native_target} preview unavailable: {outcome:?}");
            if json {
                comparisons.push(serde_json::json!({ "target": native_target, "error": error }));
            }
            unavailable.push(error);
            continue;
        };
        let differences = compare_web_native_roles(web, native);
        mismatched |= !differences.is_empty();
        if json {
            let rows = differences
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "path": row.path,
                        "web_role": row.web_role,
                        "native_role": row.native_role,
                    })
                })
                .collect::<Vec<_>>();
            comparisons.push(serde_json::json!({ "target": native_target, "differences": rows }));
        } else {
            println!(
                "Declared roles: web vs {native_target}; {} difference(s)",
                differences.len()
            );
            for row in differences {
                println!(
                    "{}\tweb: {}\t{native_target}: {}",
                    row.path,
                    row.web_role.as_deref().unwrap_or("<not rendered>"),
                    row.native_role.as_deref().unwrap_or("<not rendered>"),
                );
            }
        }
    }
    if json {
        println!(
            "{}",
            serde_json::json!({ "schema": 1, "comparisons": comparisons })
        );
    }
    if !unavailable.is_empty() {
        return Err(unavailable.join("; "));
    }
    if check && mismatched {
        return Err("declared role differences found".to_owned());
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("role_preview: {message}");
            ExitCode::FAILURE
        }
    }
}
