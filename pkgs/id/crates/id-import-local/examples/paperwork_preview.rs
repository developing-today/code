//! Preview or export explicitly confirmed metadata for named local text companions.
//!
//! Labels are portable relative names for the report, separate from paths
//! the operator chose to read. Use only trusted local input files.
//! --verify-export-json emits a count and digest after verification. The digest
//! identifies the exact report bytes; it is not an authenticity signature.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use id_import_local::filing::{FilingLabel, LocalFilingBook};
use id_import_local::{LocalTextCompanion, local_intake_manifest};

const MAX_FILES: usize = 32;
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_REPORT_BYTES: u64 = 1024 * 1024;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn read_companion(path: PathBuf) -> io::Result<Vec<u8>> {
    if !path.metadata()?.is_file() {
        return Err(invalid("expected an explicitly named regular file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(invalid("each companion must fit in 1 MiB"));
    }
    Ok(bytes)
}

// Buffer one bounded canonical document before writing any part of it.
#[derive(Default)]
struct ReportBuffer(Vec<u8>);

impl Write for ReportBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > MAX_REPORT_BYTES - self.0.len() as u64 {
            return Err(invalid("report must fit in 1 MiB"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn encode_export(
    book: &LocalFilingBook,
    entries: &[id_import_local::ManifestEntry],
) -> io::Result<Vec<u8>> {
    let mut output = ReportBuffer::default();
    book.write_selected_json(entries, &mut output)?;
    writeln!(output)?;
    Ok(output.0)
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
        let label = raw_label
            .into_string()
            .map_err(|_| invalid("labels must be UTF-8"))?;
        let path = arguments
            .next()
            .map(PathBuf::from)
            .ok_or_else(|| invalid("each LABEL needs one PATH"))?;
        let title = arguments
            .next()
            .and_then(|s| s.into_string().ok())
            .ok_or_else(|| invalid("expected a UTF-8 title"))?;
        let tag = arguments
            .next()
            .and_then(|s| s.into_string().ok())
            .ok_or_else(|| invalid("expected a UTF-8 tag"))?;
        let filing = FilingLabel::new(&title, &tag)
            .ok_or_else(|| invalid("title and tag must be nonempty and contain no controls"))?;
        let bytes = read_companion(path)?;
        let mut manifest = local_intake_manifest(&[LocalTextCompanion {
            relative_path: &label,
            bytes: &bytes,
        }])?;
        let entry = manifest
            .pop()
            .ok_or_else(|| invalid("missing intake entry"))?;
        if !paths.insert(entry.relative_path.clone()) {
            return Err(invalid("duplicate normalized label").into());
        }
        book.confirm(&entry, filing)
            .ok_or_else(|| invalid("filing revision limit reached"))?;
        entries.push(entry);
    }
    if entries.is_empty() {
        return Err(invalid(
            "usage: paperwork_preview --export-confirmed LABEL PATH TITLE TAG [...]",
        )
        .into());
    }
    let output = encode_export(&book, &entries)?;
    if let Some(destination) = destination {
        publish_export(&destination, &output)?;
    } else {
        io::stdout().lock().write_all(&output)?;
    }
    Ok(())
}

// Consume the input only if each encoded chunk is its exact next prefix.
// A final empty remainder distinguishes equality from a correct prefix.
struct ReportComparison<'a>(Option<&'a [u8]>);

impl ReportComparison<'_> {
    fn matches(&self) -> bool {
        self.0.is_some_and(|remaining| remaining.is_empty())
    }
}

impl Write for ReportComparison<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self.0.and_then(|remaining| remaining.strip_prefix(bytes));
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// Verify by reconstructing the canonical export from explicitly rebound
// files. Report paths are labels only and are never used to open files.
// Canonical comparison also refuses unknown fields, duplicates, reordered
// entries and noncanonical labels even if a permissive JSON parser reads them.
fn verify_export(
    report: PathBuf,
    mut args: impl Iterator<Item = OsString>,
) -> Result<(usize, blake3::Hash), Box<dyn Error>> {
    if !report.metadata()?.is_file() {
        return Err(invalid("expected a named regular report file").into());
    }
    let mut bytes = Vec::new();
    File::open(report)?
        .take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(invalid("report must fit in 1 MiB").into());
    }
    let parsed: serde_json::Value = serde_json::from_slice(&bytes)?;
    if parsed.get("format").and_then(serde_json::Value::as_str)
        != Some("id.paperwork-filed-metadata.v1")
    {
        return Err(invalid("unsupported paperwork export format").into());
    }
    let rows = parsed
        .get("entries")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| invalid("report entries must be an array"))?;
    if rows.is_empty() || rows.len() > MAX_FILES {
        return Err(invalid("report must contain 1 through 32 entries").into());
    }
    let mut mappings = BTreeMap::new();
    while let Some(label) = args.next() {
        if mappings.len() == MAX_FILES {
            return Err(invalid("verify accepts at most 32 mappings").into());
        }
        let label = label
            .into_string()
            .map_err(|_| invalid("labels must be UTF-8"))?;
        let path = args
            .next()
            .map(PathBuf::from)
            .ok_or_else(|| invalid("each LABEL needs one PATH"))?;
        if mappings.insert(label, path).is_some() {
            return Err(invalid("duplicate mapping label").into());
        }
    }
    if mappings.len() != rows.len() {
        return Err(invalid("supply one explicit mapping for every report entry").into());
    }
    let mut book = LocalFilingBook::new([0; 16]);
    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let label = row
            .get("path")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("expected a report path label"))?;
        let title = row
            .get("title")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("expected a report title"))?;
        let tag = row
            .get("tag")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| invalid("expected a report tag"))?;
        let filing =
            FilingLabel::new(title, tag).ok_or_else(|| invalid("invalid report metadata label"))?;
        let path = mappings
            .remove(label)
            .ok_or_else(|| invalid("a report label has no unique explicit mapping"))?;
        let companion = read_companion(path)?;
        let entry = local_intake_manifest(&[LocalTextCompanion {
            relative_path: label,
            bytes: &companion,
        }])?
        .pop()
        .ok_or_else(|| invalid("missing intake entry"))?;
        book.confirm(&entry, filing)
            .ok_or_else(|| invalid("filing revision limit reached"))?;
        entries.push(entry);
    }
    let mut canonical = ReportComparison(Some(&bytes));
    book.write_selected_json(&entries, &mut canonical)?;
    writeln!(canonical)?;
    if !canonical.matches() {
        return Err(invalid("report is not a canonical export of the mapped companions").into());
    }
    Ok((entries.len(), blake3::hash(&bytes)))
}

// Use a trusted operator-selected directory. A same-directory hard link
// publishes complete data without overwriting a competing destination.
// A crash can leave a staging file; this does not promise parent-directory
// sync or crash durability. A filesystem without links fails safely.
fn publish_export(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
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
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free export staging name",
    ))
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args_os().skip(1).peekable();
    let verify_json = arguments
        .peek()
        .is_some_and(|arg| arg.as_os_str() == "--verify-export-json");
    if verify_json
        || arguments
            .peek()
            .is_some_and(|arg| arg.as_os_str() == "--verify-export")
    {
        arguments.next();
        let report = arguments.next().map(PathBuf::from)
            .ok_or_else(|| invalid("usage: paperwork_preview [--verify-export|--verify-export-json] REPORT LABEL PATH [...]"))?;
        let (count, report_hash) = verify_export(report, arguments)?;
        if verify_json {
            let mut out = io::stdout().lock();
            serde_json::to_writer(
                &mut out,
                &serde_json::json!({
                    "format": "id.paperwork-verification.v1",
                    "companions": count,
                    "report_blake3": report_hash.to_hex().to_string(),
                }),
            )?;
            writeln!(out)?;
        } else {
            println!("Verified {count} explicitly mapped paperwork companions.");
        }
        return Ok(());
    }
    if arguments
        .peek()
        .is_some_and(|arg| arg.as_os_str() == "--export-confirmed")
    {
        arguments.next();
        return export_confirmed(arguments, None);
    }
    if arguments
        .peek()
        .is_some_and(|arg| arg.as_os_str() == "--export-confirmed-file")
    {
        arguments.next();
        let destination = arguments.next().map(PathBuf::from).ok_or_else(|| {
            invalid(
                "usage: paperwork_preview --export-confirmed-file DEST LABEL PATH TITLE TAG [...]",
            )
        })?;
        return export_confirmed(arguments, Some(destination));
    }
    let mut files = Vec::new();
    while let Some(label) = arguments.next() {
        if files.len() == MAX_FILES {
            return Err(invalid("preview accepts at most 32 files").into());
        }
        let label = label
            .into_string()
            .map_err(|_| invalid("labels must be UTF-8"))?;
        let path = arguments
            .next()
            .map(PathBuf::from)
            .ok_or_else(|| invalid("each LABEL needs one PATH"))?;
        let bytes = read_companion(path)?;
        files.push((label, bytes));
    }
    if files.is_empty() {
        return Err(invalid("usage: paperwork_preview LABEL PATH [LABEL PATH ...]").into());
    }

    let input: Vec<_> = files
        .iter()
        .map(|(label, bytes)| LocalTextCompanion {
            relative_path: label,
            bytes,
        })
        .collect();
    let manifest = local_intake_manifest(&input)?;
    let rows: Vec<_> = manifest
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "path": row.relative_path,
                "bytes": row.byte_length,
                "blake3": blake3::Hash::from_bytes(row.blake3_digest).to_hex().as_str(),
                "duplicate_group": row.duplicate_group,
            })
        })
        .collect();
    let mut output = io::stdout().lock();
    serde_json::to_writer(
        &mut output,
        &serde_json::json!({
            "format": "id.paperwork-intake-preview.v1",
            "entries": rows,
        }),
    )?;
    writeln!(output)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparison_requires_exact_bytes_across_write_boundaries() {
        for (report, expected) in [
            (&b"abc\n"[..], true),
            (&b"abc"[..], false),
            (&b"abc\n\n"[..], false),
            (&b"abC\n"[..], false),
        ] {
            let mut comparison = ReportComparison(Some(report));
            comparison.write_all(b"ab").unwrap();
            comparison.write_all(b"c").unwrap();
            writeln!(comparison).unwrap();
            assert_eq!(comparison.matches(), expected);
        }
    }

    #[test]
    fn export_retry_skips_old_staging_and_never_replaces_a_published_report() {
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("id-paperwork-{}-{unique}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let stale = scratch
            .0
            .join(format!(".id-paperwork-{}-0.tmp", std::process::id()));
        let destination = scratch.0.join("report.json");
        fs::write(&stale, b"previous interrupted export").unwrap();

        publish_export(&destination, b"first complete report").unwrap();
        let error = publish_export(&destination, b"second report").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&destination).unwrap(), b"first complete report");
        assert_eq!(fs::read(&stale).unwrap(), b"previous interrupted export");
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 2);
    }

    #[test]
    fn export_honors_the_verifier_limit_including_final_newline() {
        let companion = LocalTextCompanion {
            relative_path: "note.txt",
            bytes: b"note",
        };
        let entries = local_intake_manifest(&[companion]).unwrap();
        let mut book = LocalFilingBook::new([0; 16]);
        book.confirm(&entries[0], FilingLabel::new("x", "receipt").unwrap())
            .unwrap();
        let baseline = encode_export(&book, &entries).unwrap().len();
        let exact = "x".repeat(MAX_REPORT_BYTES as usize - baseline + 1);
        book.confirm(&entries[0], FilingLabel::new(&exact, "receipt").unwrap())
            .unwrap();
        let bytes = encode_export(&book, &entries).unwrap();
        assert_eq!(bytes.len() as u64, MAX_REPORT_BYTES);
        assert_eq!(bytes.last(), Some(&b'\n'));
        assert!(serde_json::from_slice::<serde_json::Value>(&bytes).is_ok());

        let too_large = exact + "x";
        book.confirm(
            &entries[0],
            FilingLabel::new(&too_large, "receipt").unwrap(),
        )
        .unwrap();
        assert_eq!(
            encode_export(&book, &entries).unwrap_err().to_string(),
            "report must fit in 1 MiB"
        );
    }
}
