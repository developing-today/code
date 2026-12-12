//! Preview or export explicitly confirmed metadata for named local text companions.
//!
//! Labels are portable relative names for the report, separate from paths
//! the operator chose to read. Use only trusted local input files.

use std::collections::BTreeSet;
use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use id_import_local::filing::{FilingLabel, LocalFilingBook};
use id_import_local::{LocalTextCompanion, local_intake_manifest};

const MAX_FILES: usize = 32;
const MAX_FILE_BYTES: u64 = 1024 * 1024;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn read_companion(path: PathBuf) -> io::Result<Vec<u8>> {
    if !path.metadata()?.is_file() {
        return Err(invalid("expected an explicitly named regular file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(invalid("each companion must fit in 1 MiB"));
    }
    Ok(bytes)
}

// The option makes confirmation explicit. This book is disposable and no
// source bytes, absolute paths, or other local files are exported.
fn export_confirmed(
    mut arguments: impl Iterator<Item = OsString>,
    destination: Option<PathBuf>,
) -> Result<(), Box<dyn Error>> {
    let mut book = LocalFilingBook::new([0; 16]); // no receipts leave the process
    let mut entries = Vec::new();
    let mut paths = BTreeSet::new();
    while let Some(raw_label) = arguments.next() {
        if entries.len() == MAX_FILES {
            return Err(invalid("export accepts at most 32 files").into());
        }
        let label = raw_label.into_string().map_err(|_| invalid("labels must be UTF-8"))?;
        let path = arguments.next().map(PathBuf::from)
            .ok_or_else(|| invalid("each LABEL needs one PATH"))?;
        let title = arguments.next().and_then(|s| s.into_string().ok())
            .ok_or_else(|| invalid("expected a UTF-8 title"))?;
        let tag = arguments.next().and_then(|s| s.into_string().ok())
            .ok_or_else(|| invalid("expected a UTF-8 tag"))?;
        let filing = FilingLabel::new(&title, &tag)
            .ok_or_else(|| invalid("title and tag must be nonempty and contain no controls"))?;
        let bytes = read_companion(path)?;
        let mut manifest = local_intake_manifest(&[LocalTextCompanion {
            relative_path: &label,
            bytes: &bytes,
        }])?;
        let entry = manifest.pop().ok_or_else(|| invalid("missing intake entry"))?;
        if !paths.insert(entry.relative_path.clone()) {
            return Err(invalid("duplicate normalized label").into());
        }
        book.confirm(&entry, filing).ok_or_else(|| invalid("filing revision limit reached"))?;
        entries.push(entry);
    }
    if entries.is_empty() {
        return Err(invalid("usage: paperwork_preview --export-confirmed LABEL PATH TITLE TAG [...]").into());
    }
    if let Some(destination) = destination {
        let mut output = Vec::new();
        book.write_selected_json(&entries, &mut output)?;
        output.push(b'\n');
        publish_export(&destination, &output)?;
    } else {
        let mut output = io::stdout().lock();
        book.write_selected_json(&entries, &mut output)?;
        writeln!(output)?;
    }
    Ok(())
}

// Use a trusted operator-selected directory. A same-directory hard link
// publishes complete data without overwriting a competing destination.
// A crash can leave a staging file; this does not promise parent-directory
// sync or crash durability. A filesystem without links fails safely.
fn publish_export(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = destination.parent().filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if destination.file_name().is_none() {
        return Err(invalid("export destination must name a file"));
    }
    for suffix in 0..32 {
        let staging = parent.join(format!(".id-paperwork-{}-{suffix}.tmp", std::process::id()));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&staging) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let published = written.and_then(|()| fs::hard_link(&staging, destination));
        // Do not report a published export as failed if cleanup is
        // separately denied. Never remove the caller's destination.
        let _ = fs::remove_file(staging);
        return published;
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free export staging name"))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1).peekable();
    if arguments.peek().is_some_and(|arg| arg.as_os_str() == "--export-confirmed") {
        arguments.next();
        return export_confirmed(arguments, None);
    }
    if arguments.peek().is_some_and(|arg| arg.as_os_str() == "--export-confirmed-file") {
        arguments.next();
        let destination = arguments.next().map(PathBuf::from)
            .ok_or_else(|| invalid("usage: paperwork_preview --export-confirmed-file DEST LABEL PATH TITLE TAG [...]"))?;
        return export_confirmed(arguments, Some(destination));
    }
    let mut files = Vec::new();
    while let Some(label) = arguments.next() {
        if files.len() == MAX_FILES {
            return Err(invalid("preview accepts at most 32 files").into());
        }
        let label = label.into_string().map_err(|_| invalid("labels must be UTF-8"))?;
        let path = arguments.next().map(PathBuf::from)
            .ok_or_else(|| invalid("each LABEL needs one PATH"))?;
        let bytes = read_companion(path)?;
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
