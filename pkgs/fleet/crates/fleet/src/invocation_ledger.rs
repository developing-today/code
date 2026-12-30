//! Best-effort local record of fleet CLI invocations for quota analytics.

use fleet_config::Config;
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA: &str = "fleet-invocation/v1";
const FILE: &str = "invocations.jsonl";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const KEEP: usize = 4;

const MAX_POSITIONAL_WORD_LEN: usize = 64;

pub fn path() -> PathBuf {
    std::env::var_os("FLEET_INVOCATION_LEDGER")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Config::state_dir().join(FILE))
}

pub fn record(
    invoked_as: &str,
    args: &[String],
    code: i32,
    duration_ms: u128,
) -> serde_json::Value {
    let host = std::env::var("HOSTNAME").ok().filter(|s| !s.is_empty());
    let caller = [
        "FLEET_CALLER",
        "OPENCODE_SESSION_ID",
        "MCPX_SESSION_ID",
        "FLEET_SESSION_ID",
        "SYSTEMD_UNIT",
        "CRON_JOB",
    ]
    .iter()
    .find_map(|key| std::env::var(key).ok().filter(|s| !s.is_empty()));
    // Only the leading positional command words are recorded: the first flag,
    // key=value assignment, URI, or control/whitespace token ends them so
    // secret values or credentialed URLs never reach the plaintext ledger.
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .take_while(|arg| is_safe_command_word(arg))
        .take(3)
        .collect();
    let (command, subcommand, sub_subcommand) = match invoked_as {
        "fleet" | "fleet-serve" | "fleet-connect" => (
            words.first().copied(),
            words.get(1).copied(),
            words.get(2).copied(),
        ),
        "repo-queue" => (Some("queue"), words.first().copied(), words.get(1).copied()),
        other => (Some(other), words.get(1).copied(), words.get(2).copied()),
    };
    json!({
        "schema": SCHEMA,
        "at_unix_ms": SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0),
        "invoked_as": invoked_as,
        "command": command,
        "subcommand": subcommand,
        "sub_subcommand": sub_subcommand,
        "exit_code": code,
        "duration_ms": duration_ms,
        "host": host,
        "caller": caller,
    })
}

fn ensure_regular_or_absent(path: &Path) -> std::io::Result<Option<std::fs::Metadata>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!(
                        "refusing to follow symlinked ledger path: {}",
                        path.display()
                    ),
                ));
            }
            if !meta.file_type().is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!("refusing non-regular ledger path: {}", path.display()),
                ));
            }
            Ok(Some(meta))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

EAD
fn ensure_real_directory(dir: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!(
                        "refusing symlinked or non-directory ledger parent: {}",
                        dir.display()
                    ),
                ));
            }
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => std::fs::create_dir_all(dir),
        Err(error) => Err(error),
    }
fn is_safe_command_word(arg: &str) -> bool {
    !arg.is_empty()
        && !arg.starts_with('-')
        && !arg.contains('=')
        && !arg.contains("://")
        && arg.len() <= MAX_POSITIONAL_WORD_LEN
        && !arg.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Validate one JSONL line read from an invocation ledger during offline replay.
pub fn verify_ledger_line(line: &str) -> Result<serde_json::Value, String> {
    if line.contains('\n') || line.contains('\r') {
        return Err("ledger line must not contain embedded CR/LF".to_string());
    }
    let value: serde_json::Value =
        serde_json::from_str(line).map_err(|e| format!("invalid ledger JSON: {e}"))?;
    let obj = value
        .as_object()
        .ok_or_else(|| "ledger record must be a JSON object".to_string())?;
    let schema = obj
        .get("schema")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "ledger record missing string 'schema'".to_string())?;
    if schema != SCHEMA {
        return Err(format!("unsupported ledger schema '{schema}'"));
    }
    if obj
        .get("at_unix_ms")
        .and_then(serde_json::Value::as_u64)
        .is_none()
    {
        return Err("ledger record missing non-negative integer 'at_unix_ms'".to_string());
    }
    if obj
        .get("invoked_as")
        .and_then(serde_json::Value::as_str)
        .filter(|s| !s.is_empty())
        .is_none()
    {
        return Err("ledger record missing non-empty string 'invoked_as'".to_string());
    }
    if obj
        .get("exit_code")
        .and_then(serde_json::Value::as_i64)
        .is_none()
    {
        return Err("ledger record missing integer 'exit_code'".to_string());
    }
    if obj
        .get("duration_ms")
        .and_then(serde_json::Value::as_u64)
        .is_none()
    {
        return Err("ledger record missing non-negative integer 'duration_ms'".to_string());
    }
    Ok(value)
}

pub fn append(path: &Path, value: &serde_json::Value) -> std::io::Result<()> {
    if !value.is_object() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "ledger record must be a JSON object",
        ));
    }
    if path.file_name().is_none() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("ledger path must have a file name: {}", path.display()),
        ));
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            ensure_real_directory(parent)?;
        }
    }
    let existing = ensure_regular_or_absent(path)?;
    if existing.as_ref().is_some_and(|m| m.len() >= MAX_BYTES) {
        for i in 1..=KEEP {
            let _ = ensure_regular_or_absent(&rotated(path, i))?;
        }
        for i in (1..KEEP).rev() {
            let from = rotated(path, i);
            let to = rotated(path, i + 1);
            if ensure_regular_or_absent(&from)?.is_some() {
                let _ = std::fs::remove_file(&to);
                if let Err(error) = std::fs::rename(&from, &to) {
                    if error.kind() != std::io::ErrorKind::NotFound {
                        return Err(error);
                    }
                }
            }
        }
        let first = rotated(path, 1);
        let _ = std::fs::remove_file(&first);
        std::fs::rename(path, first)?;
    }
    let _ = ensure_regular_or_absent(path)?;
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "opened ledger path is not a regular file: {}",
                path.display()
            ),
        ));
    }
    writeln!(file, "{value}")
}

fn rotated(path: &Path, index: usize) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{index}"));
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_versioned_records_and_rotates() {
        let dir = std::env::temp_dir().join(format!("fleet-ledger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(FILE);
        append(
            &path,
            &record("fleet", &["queue".into(), "list".into()], 0, 4),
        )
        .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&path).unwrap())
                .unwrap()["schema"],
            SCHEMA
        );
        let flagged = record(
            "fleet",
            &["queue".into(), "--token".into(), "secret-value".into()],
            0,
            1,
        );
        assert_eq!(flagged["command"], "queue");
        assert!(flagged["subcommand"].is_null());
        assert!(!flagged.to_string().contains("secret-value"));
        std::fs::write(&path, vec![b'x'; MAX_BYTES as usize]).unwrap();
        append(&path, &record("fleet", &[], 2, 1)).unwrap();
        assert!(rotated(&path, 1).exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn append_rejects_directory_path() {
        let dir = std::env::temp_dir().join(format!("fleet-ledger-dir-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let err = append(&dir, &record("fleet", &["queue".into()], 0, 1)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn append_rejects_symlinked_ledger_and_rotation_slot() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("fleet-ledger-sym-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let victim = dir.join("victim.txt");
        std::fs::write(&victim, "untouched").unwrap();

        // Symlink directly at the active ledger path must be rejected.
        let link = dir.join(FILE);
        symlink(&victim, &link).unwrap();
        let err = append(&link, &record("fleet", &["queue".into()], 0, 1)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");
        std::fs::remove_file(&link).unwrap();

        // Symlink at a rotation slot must be rejected before rotation mutates files.
        std::fs::write(&link, vec![b'x'; MAX_BYTES as usize]).unwrap();
        let rot1 = rotated(&link, 1);
        symlink(&victim, &rot1).unwrap();
        let err = append(&link, &record("fleet", &["queue".into()], 0, 1)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "untouched");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
EAD
    fn record_stops_before_key_value_or_control_char_positional_args() {
        let rec = record(
            "fleet",
            &[
                "queue".into(),
                "TOKEN=do-not-log".into(),
                "list".into(),
            ],
            0,
            1,
        );
        assert_eq!(rec["command"], "queue");
        assert!(rec["subcommand"].is_null());
        assert!(!rec.to_string().contains("do-not-log"));

        let ctrl = record("fleet", &["queue".into(), "bad\narg".into()], 0, 1);
        assert_eq!(ctrl["command"], "queue");
        assert!(ctrl["subcommand"].is_null());
    }

    #[test]
    fn append_rejects_non_object_json_values() {
        let dir = std::env::temp_dir().join(format!("fleet-ledger-obj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(FILE);
        let err = append(&path, &serde_json::json!(["not", "an", "object"])).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn append_rejects_symlinked_parent_directory() {
        use std::os::unix::fs::symlink;

        let dir = std::env::temp_dir().join(format!("fleet-ledger-psym-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let real_parent = dir.join("real");
        std::fs::create_dir_all(&real_parent).unwrap();
        let sym_parent = dir.join("sym");
        symlink(&real_parent, &sym_parent).unwrap();

        let err = append(&sym_parent.join(FILE), &record("fleet", &[], 0, 1)).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn record_stops_before_key_value_and_uri_tokens() {
        let kv = record(
            "fleet",
            &["queue".into(), "TOKEN=secret-val".into(), "list".into()],
            0,
            2,
        );
        assert_eq!(kv["command"], "queue");
        assert!(kv["subcommand"].is_null());
        assert!(!kv.to_string().contains("secret-val"));

        let uri = record(
            "fleet",
            &["https://user:pass@example.com/repo".into()],
            0,
            2,
        );
        assert!(uri["command"].is_null());
        assert!(!uri.to_string().contains("pass"));
    }

    #[test]
    fn append_rejects_non_object_and_verify_ledger_line_enforces_schema() {
        let dir = std::env::temp_dir().join(format!("fleet-ledger-obj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join(FILE);
        let err = append(&path, &json!(["not", "an", "object"])).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(!path.exists());

        let valid = record("fleet", &["queue".into(), "list".into()], 0, 5);
        assert!(verify_ledger_line(&valid.to_string()).is_ok());

        assert!(verify_ledger_line(r#"{"schema":"wrong/v9","at_unix_ms":1,"invoked_as":"fleet","exit_code":0,"duration_ms":1}"#).is_err());
        assert!(verify_ledger_line(r#"{"schema":"fleet-invocation/v1","at_unix_ms":-1,"invoked_as":"fleet","exit_code":0,"duration_ms":1}"#).is_err());
        assert!(verify_ledger_line(&format!("{valid}\nextra")).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
