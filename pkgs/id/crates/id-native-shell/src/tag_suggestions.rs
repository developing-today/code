//! Local-only Ollama request boundary for explicitly invoked tag suggestions.
//!
//! This module deliberately does not use the world provider API: selected file
//! bytes must never enter a world message or journal. Callers must show the
//! returned disclosure and obtain fresh consent before calling [`suggest`].

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

/// Maximum selected file size, in bytes.
pub const MAX_FILE_BYTES: usize = 32 * 1024;
/// Maximum suggestions returned by one local request.
pub const MAX_SUGGESTIONS: usize = 12;
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The metadata shown before consent, with no absolute path or file content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disclosure {
    /// Preinstalled local model selected by the user.
    pub model: String,
    /// Basename of the selected file.
    pub display_name: String,
    /// Exact UTF-8 byte count that will be sent.
    pub byte_count: usize,
    /// Local recipient description shown to the user.
    pub recipient: &'static str,
}

/// One validated, ephemeral suggestion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// Tag key, at most 64 UTF-8 bytes.
    pub key: String,
    /// Tag value, at most 128 UTF-8 bytes.
    pub value: String,
}

/// A file selection prepared for disclosure. The file is read only after the
/// caller has rendered [`Disclosure`] and obtained per-use consent.
#[derive(Clone, Debug)]
pub struct SelectedFile {
    path: PathBuf,
    display_name: String,
    current_tags: Vec<(String, String)>,
}

impl SelectedFile {
    /// Check file metadata and construct the consent preview without reading
    /// file contents. Directories, missing names, and oversized files refuse.
    pub fn prepare(
        path: impl AsRef<Path>,
        current_tags: Vec<(String, String)>,
        model: &str,
    ) -> Result<(Self, Disclosure)> {
        if model.trim().is_empty() {
            bail!("a locally installed model must be selected");
        }
        let path = path.as_ref().to_path_buf();
        let metadata = std::fs::metadata(&path).context("inspect selected file")?;
        if !metadata.is_file() {
            bail!("selected path is not a regular file");
        }
        let byte_count =
            usize::try_from(metadata.len()).context("file size does not fit this platform")?;
        if byte_count > MAX_FILE_BYTES {
            bail!("selected file exceeds the {MAX_FILE_BYTES}-byte limit");
        }
        let display_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .context("selected file name is not UTF-8")?
            .to_owned();
        let selected = Self {
            path,
            display_name: display_name.clone(),
            current_tags,
        };
        let disclosure = Disclosure {
            model: model.to_owned(),
            display_name,
            byte_count,
            recipient: "the ID-managed local Ollama process on this device (loopback)",
        };
        Ok((selected, disclosure))
    }
}

/// Build the only supported Ollama server process configuration.
///
/// The process is opt-in and never starts as part of shell startup.
pub fn ollama_command(port: u16) -> Command {
    let mut command = Command::new("ollama");
    command
        .arg("serve")
        .env("OLLAMA_NO_CLOUD", "1")
        .env("OLLAMA_HOST", format!("127.0.0.1:{port}"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// An ID-owned local Ollama process. Dropping the guard terminates the process.
pub struct LocalOllama {
    child: Child,
    address: std::net::SocketAddr,
}

impl std::fmt::Debug for LocalOllama {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalOllama")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl LocalOllama {
    /// Start the local server on an available loopback port and wait for its
    /// tags endpoint. Cloud features are disabled in the child environment.
    pub async fn start() -> Result<Self> {
        let reservation =
            std::net::TcpListener::bind(("127.0.0.1", 0)).context("reserve local Ollama port")?;
        let port = reservation.local_addr()?.port();
        drop(reservation);
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let mut child = ollama_command(port)
            .spawn()
            .context("start local Ollama; install Ollama and a model first")?;
        let mut ready = false;
        for _ in 0..40 {
            if child.try_wait()?.is_some() {
                bail!("local Ollama stopped before becoming ready");
            }
            if http_get(address, "/api/tags").await.is_ok() {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if !ready {
            let _ = child.kill();
            let _ = child.wait();
            bail!("local Ollama did not become ready on loopback");
        }
        Ok(Self { child, address })
    }

    /// Return locally installed model names. No model is downloaded.
    pub async fn installed_models(&self) -> Result<Vec<String>> {
        let body = http_get(self.address, "/api/tags").await?;
        let value: Value =
            serde_json::from_slice(&body).context("parse local Ollama model list")?;
        let models = value
            .get("models")
            .and_then(Value::as_array)
            .context("invalid local Ollama model list")?;
        Ok(models
            .iter()
            .filter_map(|model| model.get("name").and_then(Value::as_str).map(str::to_owned))
            .collect())
    }

    /// Ask for validated suggestions after a caller has shown `disclosure` and
    /// obtained fresh consent. False consent performs no file read or request.
    pub async fn suggest(
        &self,
        selected: &SelectedFile,
        disclosure: &Disclosure,
        consent: bool,
    ) -> Result<Vec<Suggestion>> {
        if !consent {
            bail!("tag suggestion consent was declined");
        }
        if disclosure.display_name != selected.display_name {
            bail!("disclosure does not match the selected file");
        }
        if !self
            .installed_models()
            .await?
            .iter()
            .any(|model| model == &disclosure.model)
        {
            bail!("selected model is not installed locally");
        }
        let body = read_bounded_utf8(&selected.path).await?;
        if body.len() != disclosure.byte_count || body.len() > MAX_FILE_BYTES {
            bail!("selected file changed after disclosure; select it again");
        }
        let messages = json!([
            {"role":"system","content":"Suggest concise tags for the selected file. Return only JSON matching the supplied schema."},
            {"role":"user","content":format!("Display name: {}\nCurrent tags: {}\nFile text:\n{}", selected.display_name, serde_json::to_string(&selected.current_tags)?, body)}
        ]);
        let request = json!({
            "model": disclosure.model,
            "stream": false,
            "format": suggestion_schema(),
            "messages": messages
        });
        let response = http_post(self.address, "/api/chat", &serde_json::to_vec(&request)?).await?;
        let value: Value =
            serde_json::from_slice(&response).context("parse local Ollama response")?;
        let message = value
            .get("message")
            .and_then(|m| m.get("content"))
            .and_then(Value::as_str)
            .context("local Ollama returned no response")?;
        if value.get("done_reason").and_then(Value::as_str) == Some("length") {
            bail!("local Ollama response was truncated");
        }
        let suggestions = parse_suggestions(message)?;
        validate_suggestions(&suggestions)?;
        Ok(suggestions)
    }
}

impl Drop for LocalOllama {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Validate that every suggestion is bounded, printable, and unique by key.
pub fn validate_suggestions(items: &[Suggestion]) -> Result<()> {
    if items.len() > MAX_SUGGESTIONS {
        bail!("too many tag suggestions");
    }
    let mut keys = HashSet::new();
    for item in items {
        if item.key.trim().is_empty()
            || item.key.len() > 64
            || item.value.trim().is_empty()
            || item.value.len() > 128
        {
            bail!("tag suggestion field is empty or exceeds its byte limit");
        }
        if item
            .key
            .chars()
            .chain(item.value.chars())
            .any(char::is_control)
        {
            bail!("tag suggestion contains control characters");
        }
        if !keys.insert(&item.key) {
            bail!("tag suggestion keys must be unique");
        }
    }
    Ok(())
}

fn parse_suggestions(content: &str) -> Result<Vec<Suggestion>> {
    let value: Value = serde_json::from_str(content).context("parse suggested tags")?;
    let object = value
        .as_object()
        .context("suggested tags must be a JSON object")?;
    if object.len() != 1 {
        bail!("suggested tags response has unexpected fields");
    }
    let items = object
        .get("suggestions")
        .and_then(Value::as_array)
        .context("suggested tags response has no suggestions array")?;
    let mut suggestions = Vec::with_capacity(items.len());
    for item in items {
        let fields = item
            .as_object()
            .context("tag suggestion must be a JSON object")?;
        if fields.len() != 2 {
            bail!("tag suggestion has unexpected fields");
        }
        let key = fields
            .get("key")
            .and_then(Value::as_str)
            .context("tag suggestion has no string key")?;
        let value = fields
            .get("value")
            .and_then(Value::as_str)
            .context("tag suggestion has no string value")?;
        suggestions.push(Suggestion {
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
    Ok(suggestions)
}

async fn read_bounded_utf8(path: &Path) -> Result<String> {
    let file = tokio::fs::File::open(path)
        .await
        .context("open selected file")?;
    let mut bytes = Vec::with_capacity(MAX_FILE_BYTES.min(4096));
    file.take((MAX_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .await
        .context("read selected file")?;
    if bytes.len() > MAX_FILE_BYTES {
        bail!("selected file exceeds the {MAX_FILE_BYTES}-byte limit");
    }
    String::from_utf8(bytes).context("selected file is not UTF-8")
}

fn suggestion_schema() -> Value {
    json!({
        "type":"object", "additionalProperties":false,
        "properties":{"suggestions":{"type":"array","maxItems":MAX_SUGGESTIONS,
            "items":{"type":"object","additionalProperties":false,
                "properties":{"key":{"type":"string","maxLength":64},"value":{"type":"string","maxLength":128}},
                "required":["key","value"]}}},
        "required":["suggestions"]
    })
}

async fn http_get(address: std::net::SocketAddr, path: &str) -> Result<Vec<u8>> {
    http_request(address, "GET", path, &[]).await
}

async fn http_post(address: std::net::SocketAddr, path: &str, body: &[u8]) -> Result<Vec<u8>> {
    http_request(address, "POST", path, body).await
}

async fn http_request(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<Vec<u8>> {
    if !address.ip().is_loopback() {
        bail!("Ollama endpoint must be loopback");
    }
    timeout(REQUEST_TIMEOUT, async {
        let mut stream = TcpStream::connect(address).await.context("connect to local Ollama")?;
        let headers = format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        stream.write_all(headers.as_bytes()).await.context("write local Ollama request")?;
        stream.write_all(body).await.context("write local Ollama request body")?;
        let mut response = Vec::new();
        stream.take((MAX_RESPONSE_BYTES + 4096) as u64).read_to_end(&mut response).await.context("read local Ollama response")?;
        if response.len() > MAX_RESPONSE_BYTES + 4096 {
            bail!("local Ollama response exceeds its limit");
        }
        let split = response.windows(4).position(|window| window == b"\r\n\r\n").context("invalid local Ollama HTTP response")?;
        let header = std::str::from_utf8(&response[..split]).context("invalid local Ollama HTTP headers")?;
        if !header.lines().next().is_some_and(|line| line.starts_with("HTTP/1.1 200 ") || line.starts_with("HTTP/1.0 200 ")) {
            bail!("local Ollama request failed");
        }
        let payload = &response[split + 4..];
        if payload.len() > MAX_RESPONSE_BYTES {
            bail!("local Ollama response exceeds its limit");
        }
        Ok(payload.to_vec())
    }).await.context("local Ollama request timed out")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn server_configuration_disables_cloud_and_binds_loopback() {
        let command = ollama_command(12345);
        let env: Vec<_> = command.get_envs().collect();
        assert!(env.iter().any(|(key, value)| {
            *key == std::ffi::OsStr::new("OLLAMA_NO_CLOUD")
                && *value == Some(std::ffi::OsStr::new("1"))
        }));
        assert!(env.iter().any(|(key, value)| {
            *key == std::ffi::OsStr::new("OLLAMA_HOST")
                && *value == Some(std::ffi::OsStr::new("127.0.0.1:12345"))
        }));
        assert!(command.get_args().any(|arg| arg == "serve"));
    }

    #[test]
    fn selected_file_preview_has_only_basename_and_exact_size() -> Result<()> {
        let directory =
            std::env::temp_dir().join(format!("id-tag-suggestion-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("notes.txt");
        std::fs::write(&path, "héllo")?;
        let (selected, disclosure) = SelectedFile::prepare(&path, vec![], "local-model")?;
        assert_eq!(disclosure.display_name, "notes.txt");
        assert_eq!(disclosure.byte_count, 6);
        assert!(!format!("{disclosure:?}").contains(directory.to_str().unwrap_or("never")));
        assert_eq!(selected.display_name, "notes.txt");
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[tokio::test]
    async fn declined_consent_does_not_read_or_contact_server() -> Result<()> {
        let directory =
            std::env::temp_dir().join(format!("id-tag-suggestion-consent-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("missing.txt");
        let selected = SelectedFile {
            path,
            display_name: "missing.txt".into(),
            current_tags: vec![],
        };
        let disclosure = Disclosure {
            model: "model".into(),
            display_name: "missing.txt".into(),
            byte_count: 0,
            recipient: "loopback",
        };
        let local = LocalOllama {
            child: Command::new("true").spawn()?,
            address: "127.0.0.1:1".parse()?,
        };
        assert!(local.suggest(&selected, &disclosure, false).await.is_err());
        drop(local);
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn suggestion_validation_rejects_duplicate_and_control_keys() {
        assert!(
            validate_suggestions(&[
                Suggestion {
                    key: "topic".into(),
                    value: "one".into()
                },
                Suggestion {
                    key: "topic".into(),
                    value: "two".into()
                },
            ])
            .is_err()
        );
        assert!(
            validate_suggestions(&[Suggestion {
                key: "topic\n".into(),
                value: "one".into()
            }])
            .is_err()
        );
    }

    #[test]
    fn response_parser_rejects_unexpected_fields_and_non_string_values() {
        assert!(parse_suggestions(r#"{"suggestions":[],"explanation":"extra"}"#).is_err());
        assert!(parse_suggestions(r#"{"suggestions":[{"key":"topic","value":2}]}"#).is_err());
    }

    #[tokio::test]
    async fn fake_loopback_server_receives_one_bounded_request_and_validates_json() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let worker = std::thread::spawn(move || -> std::io::Result<String> {
            fn receive(listener: &TcpListener) -> std::io::Result<(std::net::TcpStream, String)> {
                let (mut stream, _) = listener.accept()?;
                stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                let mut bytes = Vec::new();
                let mut chunk = [0_u8; 1024];
                loop {
                    let count = stream.read(&mut chunk)?;
                    if count == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..count]);
                    let Some(split) = bytes.windows(4).position(|window| window == b"\r\n\r\n")
                    else {
                        continue;
                    };
                    let header = String::from_utf8_lossy(&bytes[..split]);
                    let length = header
                        .lines()
                        .find_map(|line| {
                            line.strip_prefix("Content-Length: ")
                                .and_then(|n| n.parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if bytes.len() >= split + 4 + length {
                        break;
                    }
                }
                Ok((stream, String::from_utf8_lossy(&bytes).into_owned()))
            }
            let (mut tags_stream, tags_request) = receive(&listener)?;
            let tags = br#"{"models":[{"name":"installed"}]}"#;
            write!(
                tags_stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                tags.len()
            )?;
            tags_stream.write_all(tags)?;
            drop(tags_stream);
            let (mut chat_stream, chat_request) = receive(&listener)?;
            let payload = br#"{"message":{"content":"{\"suggestions\":[{\"key\":\"topic\",\"value\":\"rust\"}]}"},"done_reason":"stop"}"#;
            write!(
                chat_stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                payload.len()
            )?;
            chat_stream.write_all(payload)?;
            Ok(format!("{tags_request}\n{chat_request}"))
        });
        let directory =
            std::env::temp_dir().join(format!("id-tag-suggestion-request-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("notes.txt");
        std::fs::write(&path, "private text")?;
        let (selected, disclosure) =
            SelectedFile::prepare(&path, vec![("kind".into(), "note".into())], "installed")?;
        let local = LocalOllama {
            child: Command::new("true").spawn()?,
            address,
        };
        let suggestions = local.suggest(&selected, &disclosure, true).await?;
        assert_eq!(
            suggestions,
            vec![Suggestion {
                key: "topic".into(),
                value: "rust".into()
            }]
        );
        let request = worker
            .join()
            .map_err(|_| anyhow::anyhow!("fake server panicked"))??;
        assert!(request.contains("GET /api/tags "));
        assert!(request.contains("POST /api/chat "));
        assert!(request.contains("notes.txt"));
        assert!(request.contains("private text"));
        assert!(!request.contains(path.to_str().unwrap_or("never")));
        drop(local);
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }
}
