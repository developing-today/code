//! Read-only preview for explicitly named local text companion files.
//!
//! Labels are portable relative names for the report, separate from paths
//! the operator chose to read. Use only trusted local input files.

use std::error::Error;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use id_import_local::{LocalTextCompanion, local_intake_manifest};

const MAX_FILES: usize = 32;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1);
    let mut files = Vec::new();
    while let Some(label) = arguments.next() {
        if files.len() == MAX_FILES {
            return Err(invalid("preview accepts at most 32 files").into());
        }
        let label = label.into_string().map_err(|_| invalid("labels must be UTF-8"))?;
        let path = arguments.next().map(PathBuf::from)
            .ok_or_else(|| invalid("each LABEL needs one PATH"))?;
        if !path.metadata()?.is_file() {
            return Err(invalid("preview requires explicitly named regular files").into());
        }
        let mut bytes = Vec::new();
        File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(invalid("each companion must fit in 1 MiB").into());
        }
        files.push((label, bytes));
    }
    if files.is_empty() {
        return Err(invalid("usage: paperwork_preview LABEL PATH [LABEL PATH ...]").into());
    }

    let input: Vec<_> = files.iter().map(|(label, bytes)| LocalTextCompanion {
        relative_path: label,
        bytes,
    }).collect();
    let manifest = local_intake_manifest(&input)?;
    let rows: Vec<_> = manifest.into_iter().map(|row| serde_json::json!({
        "path": row.relative_path,
        "bytes": row.byte_length,
        "blake3": blake3::Hash::from_bytes(row.blake3_digest).to_hex().as_str(),
        "duplicate_group": row.duplicate_group,
    })).collect();
    let mut output = io::stdout().lock();
    serde_json::to_writer(&mut output, &serde_json::json!({
        "format": "id.paperwork-intake-preview.v1",
        "entries": rows,
    }))?;
    writeln!(output)?;
    Ok(())
}
