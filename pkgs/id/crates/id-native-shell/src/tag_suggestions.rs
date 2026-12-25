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
const MAX_REQUEST_BYTES: usize = 64 * 1024;
const MAX_CURRENT_TAGS: usize = 64;
const MAX_CURRENT_TAG_BYTES: usize = 8 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(4);
const STARTUP_PROBE_TIMEOUT: Duration = Duration::from_millis(200);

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

impl Disclosure {
    /// Whether this consent disclosure corresponds to `selected`'s display name.
    #[must_use]
    pub fn matches_file(&self, selected: &SelectedFile) -> bool {
        self.display_name == selected.display_name
    }

    /// Concise single-line preview suitable for consent prompts across native shells.
    #[must_use]
    pub fn summary_line(&self) -> String {
        format!(
            "{} ({} bytes) -> {}",
            self.display_name, self.byte_count, self.model
        )
    }
}

/// One validated, ephemeral suggestion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// Tag key, at most 64 UTF-8 bytes.
    pub key: String,
    /// Tag value, at most 128 UTF-8 bytes.
    pub value: String,
}

impl Suggestion {
    /// Whether this suggestion satisfies the tag key/value length and control-character rules.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.key.trim().is_empty()
            && !self.value.trim().is_empty()
            && self.key.len() <= 64
            && self.value.len() <= 128
            && !self.key.chars().any(char::is_control)
            && !self.value.chars().any(char::is_control)
    }

    /// Render the suggestion in canonical `key=value` display form.
    #[must_use]
    pub fn formatted(&self) -> String {
        format!("{}={}", self.key, self.value)
    }
}

/// A file selection prepared for disclosure. The file is read only after the
/// caller has rendered [`Disclosure`] and obtained per-use consent.
#[derive(Clone)]
pub struct SelectedFile {
    path: PathBuf,
    display_name: String,
    current_tags: Vec<(String, String)>,
    expected_modified: Option<std::time::SystemTime>,
}

impl std::fmt::Debug for SelectedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SelectedFile")
            .field("display_name", &self.display_name)
            .finish_non_exhaustive()
    }
}

impl SelectedFile {
    /// Check file metadata and construct the consent preview without reading
    /// file contents. Directories, missing names, and oversized files refuse.
    pub fn prepare(
        path: impl AsRef<Path>,
        current_tags: Vec<(String, String)>,
        model: &str,
    ) -> Result<(Self, Disclosure)> {
        if model.trim().is_empty() || model.len() > 128 || model.chars().any(char::is_control) {
            bail!("a valid locally installed model must be selected");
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
        if display_name.len() > 256 || display_name.chars().any(char::is_control) {
            bail!("selected file name is invalid for disclosure");
        }
        let selected = Self {
            path,
            display_name: display_name.clone(),
            current_tags: current_tags
                .into_iter()
                .filter(|(key, _)| is_prompt_tag(key))
                .collect(),
            expected_modified: metadata.modified().ok(),
        };
        let disclosure = Disclosure {
            model: model.to_owned(),
            display_name,
            byte_count,
            recipient: "the ID-managed local Ollama process on this device (loopback)",
        };
        Ok((selected, disclosure))
    }

    /// Basename of the selected file shown in consent disclosures.
    #[must_use]
    pub fn display_name(&self) -> &str {
        &self.display_name
    }

    /// Count of existing prompt-safe tags attached to the selected file.
    #[must_use]
    pub fn current_tag_count(&self) -> usize {
        self.current_tags.len()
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
        let child = ollama_command(port)
            .spawn()
            .context("start local Ollama; install Ollama and a model first")?;
        // Establish the guard before the first await so every early return or
        // cancellation terminates and reaps the managed child.
        Self { child, address }.wait_ready(STARTUP_TIMEOUT).await
    }

    async fn wait_ready(mut self, startup_timeout: Duration) -> Result<Self> {
        let deadline = tokio::time::Instant::now() + startup_timeout;
        loop {
            self.ensure_running()?;
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                bail!("local Ollama did not become ready on loopback");
            }
            if let Ok(body) = timeout(
                remaining.min(STARTUP_PROBE_TIMEOUT),
                http_get(self.address, "/api/tags"),
            )
            .await
            .unwrap_or_else(|_| Err(anyhow::anyhow!("startup probe timed out")))
            {
                self.ensure_running()?;
                let value: Value = serde_json::from_slice(&body)
                    .context("local Ollama readiness returned invalid model data")?;
                if value.get("models").and_then(Value::as_array).is_some() {
                    return Ok(self);
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    fn ensure_running(&mut self) -> Result<()> {
        if self.child.try_wait()?.is_some() {
            bail!("managed local Ollama process is no longer running");
        }
        Ok(())
    }

    /// Return locally installed model names. No model is downloaded.
    pub async fn installed_models(&mut self) -> Result<Vec<String>> {
        self.ensure_running()?;
        let body = http_get(self.address, "/api/tags").await?;
        self.ensure_running()?;
        let value: Value =
            serde_json::from_slice(&body).context("parse local Ollama model list")?;
        let models = value
            .get("models")
            .and_then(Value::as_array)
            .context("invalid local Ollama model list")?;
        let mut names = Vec::new();
        for model in models {
            if let Some(name) = model.get("name").and_then(Value::as_str) {
                if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control)
                {
                    bail!("local Ollama returned an invalid model identifier");
                }
                names.push(name.to_owned());
            }
        }
        Ok(names)
    }

    /// Ask for validated suggestions after a caller has shown `disclosure` and
    /// obtained fresh consent. False consent performs no file read or request.
    pub async fn suggest(
        &mut self,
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
        validate_current_tags(&selected.current_tags)?;
        if !self
            .installed_models()
            .await?
            .iter()
            .any(|model| model == &disclosure.model)
        {
            bail!("selected model is not installed locally");
        }
        let metadata = std::fs::metadata(&selected.path).context("inspect selected file")?;
        if usize::try_from(metadata.len()).ok() != Some(disclosure.byte_count)
            || !metadata.is_file()
            || selected
                .expected_modified
                .is_some_and(|expected| metadata.modified().ok() != Some(expected))
        {
            bail!("selected file changed after disclosure; select it again");
        }
        let file = std::fs::File::open(&selected.path).context("open selected file")?;
        let opened = file.metadata().context("inspect selected file")?;
        if usize::try_from(opened.len()).ok() != Some(disclosure.byte_count)
            || selected
                .expected_modified
                .is_some_and(|expected| opened.modified().ok() != Some(expected))
        {
            bail!("selected file changed after disclosure; select it again");
        }
        let body = read_bounded_utf8(&file).await?;
        if body.len() != disclosure.byte_count || body.len() > MAX_FILE_BYTES {
            bail!("selected file changed after disclosure; select it again");
        }
        let after_read = file.metadata().context("inspect selected file")?;
        if usize::try_from(after_read.len()).ok() != Some(disclosure.byte_count)
            || selected
                .expected_modified
                .is_some_and(|expected| after_read.modified().ok() != Some(expected))
        {
            bail!("selected file changed during the local request; select it again");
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
        let request_body = serde_json::to_vec(&request)?;
        if request_body.len() > MAX_REQUEST_BYTES {
            bail!("local Ollama request exceeds its size limit");
        }
        // Recheck immediately before sending any file-bearing request; a dead
        // managed child must never fall back to an unrelated loopback listener.
        self.ensure_running()?;
        let response = http_post(self.address, "/api/chat", &request_body).await?;
        self.ensure_running()?;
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

/// Run the explicitly invoked terminal flow for one selected file.
///
/// The caller supplies the selected path as a command-line argument. The
/// file's contents are not read until after the disclosure is printed and the
/// user types an affirmative per-use consent. Each accepted suggestion is
/// written to the local ID tag store only if its key is still absent.
pub async fn run_interactive(path: &Path) -> Result<()> {
    use std::io::{self, IsTerminal, Write};

    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        bail!("tag suggestions require an interactive terminal for fresh consent");
    }

    let mut local = LocalOllama::start().await?;
    let models = local.installed_models().await?;
    if models.is_empty() {
        bail!("no preinstalled local Ollama model is available");
    }

    println!("Installed local Ollama models:");
    for (index, model) in models.iter().enumerate() {
        println!("  {}. {model}", index + 1);
    }
    print!("Select a model by number: ");
    io::stdout().flush().context("flush model prompt")?;
    let model_choice = read_prompt_line()?;
    let model_index: usize = model_choice
        .trim()
        .parse()
        .context("model selection must be a listed number")?;
    let model = models
        .get(
            model_index
                .checked_sub(1)
                .context("model number starts at 1")?,
        )
        .context("selected model is not in the local model list")?;

    // Metadata only: this makes no file-content read before consent.
    let (mut selected, disclosure) = SelectedFile::prepare(path, Vec::new(), model)?;
    println!("\nTag suggestion disclosure");
    println!("Model: {}", disclosure.model);
    println!(
        "File: {} ({} bytes)",
        disclosure.display_name, disclosure.byte_count
    );
    println!("Recipient: {}", disclosure.recipient);
    println!("The request will include this file's UTF-8 text and current ID tags.");
    if !prompt_yes("Send this one file and its current tags to the local model?")? {
        println!("Tag suggestions declined; no file was read and no tags were changed.");
        return Ok(());
    }

    let node = id::local::LocalNode::open_without_legacy_migration(false)
        .await
        .context("open the local ID tag store")?;
    let result: Result<()> = async {
        let subject = path
            .to_str()
            .context("selected path must be valid UTF-8 for the ID tag store")?
            .as_bytes()
            .to_vec();
        let tags = node
            .tags()
            .get_tags(&node.tags().global, &subject)
            .await
            .context("read current ID tags")?;
        selected.current_tags = tags
            .iter()
            .map(|tag| {
                let key = tag
                    .key
                    .as_str()
                    .context("current tag key is not UTF-8")?
                    .to_owned();
                let value = tag
                    .value
                    .as_ref()
                    .map(|value| {
                        value
                            .as_str()
                            .context("current tag value is not UTF-8")
                            .map(str::to_owned)
                    })
                    .transpose()?
                    .unwrap_or_default();
                Ok((key, value))
            })
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter(|(key, _)| is_prompt_tag(key))
            .collect();

        let suggestions = local.suggest(&selected, &disclosure, true).await?;
        if suggestions.is_empty() {
            println!("The local model returned no tag suggestions.");
            return Ok(());
        }

        let mut accepted = Vec::with_capacity(suggestions.len());
        for (index, suggestion) in suggestions.iter().enumerate() {
            println!(
                "Suggestion {}: {}={}",
                index + 1,
                suggestion.key,
                suggestion.value
            );
            accepted.push(prompt_yes("Add this tag if its key is still unused?")?);
        }

        let applied = apply_accepted_suggestions(&node, &subject, &suggestions, &accepted).await?;
        for ((suggestion, was_applied), was_accepted) in
            suggestions.iter().zip(applied).zip(&accepted)
        {
            if was_applied {
                println!("Added {} tag.", suggestion.key);
            } else if *was_accepted {
                println!(
                    "Kept the existing {} tag; it was not overwritten.",
                    suggestion.key
                );
            }
        }
        Ok(())
    }
    .await;
    let close_result = node.shutdown().await;
    result?;
    close_result?;
    Ok(())
}

fn read_prompt_line() -> Result<String> {
    let mut line = String::new();
    std::io::stdin()
        .read_line(&mut line)
        .context("read interactive response")?;
    Ok(line)
}

fn prompt_yes(prompt: &str) -> Result<bool> {
    use std::io::Write;

    print!("{prompt} [y/N] ");
    std::io::stdout().flush().context("flush consent prompt")?;
    Ok(read_prompt_line()?.trim().eq_ignore_ascii_case("y"))
}

/// Apply only individually accepted suggestions, preserving existing keys.
///
/// The returned vector aligns with `suggestions`; `true` means a new tag was
/// written. A declined suggestion or a key that already exists is `false`.
pub async fn apply_accepted_suggestions(
    tags: &id::local::LocalNode,
    subject: &[u8],
    suggestions: &[Suggestion],
    accepted: &[bool],
) -> Result<Vec<bool>> {
    validate_suggestions(suggestions)?;
    if suggestions.len() != accepted.len() {
        bail!("each suggestion needs one acceptance decision");
    }

    let store = tags.tags();
    let mut written = Vec::with_capacity(suggestions.len());
    for (suggestion, accepted) in suggestions.iter().zip(accepted) {
        if *accepted {
            written.push(
                store
                    .set_if_absent(
                        &store.global,
                        subject,
                        suggestion.key.as_bytes(),
                        Some(suggestion.value.as_bytes()),
                        b"",
                    )
                    .await
                    .context("write accepted tag if absent")?,
            );
        } else {
            written.push(false);
        }
    }
    Ok(written)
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

// FileOps identity/provenance and archive references are not user tags for
// inference: they can contain absolute paths, blob hashes, or peer identities.
fn is_prompt_tag(key: &str) -> bool {
    !matches!(
        key,
        "name" | "file" | "path" | "origin" | "created" | "hash" | "blob" | "peer" | "node"
    ) && !key.starts_with("archive.")
}

fn validate_current_tags(tags: &[(String, String)]) -> Result<()> {
    let byte_count = tags.iter().fold(0usize, |total, (key, value)| {
        total.saturating_add(key.len()).saturating_add(value.len())
    });
    if tags.len() > MAX_CURRENT_TAGS || byte_count > MAX_CURRENT_TAG_BYTES {
        bail!("current tags exceed the local suggestion request limit");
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

async fn read_bounded_utf8(selected: &std::fs::File) -> Result<String> {
    let file =
        tokio::fs::File::from_std(selected.try_clone().context("clone selected file handle")?);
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

    // No model or Ollama invocation: LocalOllama owns and reaps this inert child.
    fn living_fake_child() -> std::io::Result<Child> {
        Command::new("sleep")
            .arg("60")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    }

    fn accept_bounded(listener: &TcpListener) -> std::io::Result<std::net::TcpStream> {
        listener.set_nonblocking(true)?;
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
                    return Ok(stream);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() >= deadline {
                        return Err(std::io::ErrorKind::TimedOut.into());
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(error),
            }
        }
    }

    // Oracle: startup failure owns no surviving child, even when an unrelated
    // loopback socket accepts a probe but never returns readiness data.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn startup_timeout_reaps_managed_child_without_sending_file_data() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let child = living_fake_child()?;
        let pid = child.id();
        let local = LocalOllama { child, address };
        let started = std::time::Instant::now();
        assert!(local.wait_ready(Duration::from_millis(40)).await.is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists());
        let mut stream = accept_bounded(&listener)?;
        let mut request = String::new();
        stream.read_to_string(&mut request)?;
        assert!(request.starts_with("GET /api/tags "));
        assert!(!request.contains("POST"));
        Ok(())
    }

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

    #[test]
    fn selected_file_preview_rejects_oversized_files_without_reading_them() -> Result<()> {
        let directory =
            std::env::temp_dir().join(format!("id-tag-suggestion-large-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("large.txt");
        let file = std::fs::File::create(&path)?;
        file.set_len((MAX_FILE_BYTES + 1) as u64)?;
        assert!(SelectedFile::prepare(&path, vec![], "local-model").is_err());
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[tokio::test]
    async fn declined_consent_does_not_read_or_contact_server() -> Result<()> {
        let directory =
            std::env::temp_dir().join(format!("id-tag-suggestion-consent-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("missing.txt");
        std::fs::write(&path, "private text")?;
        let selected = SelectedFile {
            path,
            display_name: "missing.txt".into(),
            current_tags: vec![],
            expected_modified: None,
        };
        let disclosure = Disclosure {
            model: "model".into(),
            display_name: "missing.txt".into(),
            byte_count: 0,
            recipient: "loopback",
        };
        let mut local = LocalOllama {
            child: Command::new("true").spawn()?,
            address: "127.0.0.1:1".parse()?,
        };
        assert!(local.suggest(&selected, &disclosure, false).await.is_err());
        drop(local);
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[tokio::test]
    async fn exited_managed_process_is_rejected_before_file_request() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let directory =
            std::env::temp_dir().join(format!("id-tag-suggestion-dead-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        let path = directory.join("selected.txt");
        std::fs::write(&path, "private text")?;
        let (selected, disclosure) = SelectedFile::prepare(&path, vec![], "installed")?;
        let mut child = Command::new("true").spawn()?;
        child.wait()?;
        let mut local = LocalOllama { child, address };

        assert!(local.suggest(&selected, &disclosure, true).await.is_err());
        assert!(
            matches!(listener.accept(), Err(error) if error.kind() == std::io::ErrorKind::WouldBlock)
        );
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
                let mut stream = accept_bounded(listener)?;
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
        let (selected, disclosure) = SelectedFile::prepare(
            &path,
            vec![
                ("kind".into(), "note".into()),
                ("origin".into(), "private-peer-id".into()),
                ("file".into(), "private-blob-hash".into()),
                ("path".into(), "/private/absolute/path".into()),
                ("archive.owner".into(), "private-archive-owner".into()),
            ],
            "installed",
        )?;
        let mut local = LocalOllama {
            child: living_fake_child()?,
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
        assert!(request.contains("kind"));
        for excluded in [
            "private-peer-id",
            "private-blob-hash",
            "/private/absolute/path",
            "private-archive-owner",
        ] {
            assert!(!request.contains(excluded));
        }
        assert!(!request.contains(path.to_str().unwrap_or("never")));
        drop(local);
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    // Oracle: every rejected fake-server response returns no suggestions. The
    // adapter has no tag-store handle, so these failures cannot write tags.
    #[tokio::test]
    async fn fake_server_failures_return_no_suggestions() -> Result<()> {
        let cases: Vec<(&[u8], &[u8], u16)> = vec![
            (br#"{"models":[]}"#, b"unused", 200),
            (br#"{"models":[{"name":"installed"}]}"#, b"not json", 200),
            (
                br#"{"models":[{"name":"installed"}]}"#,
                br#"{"message":{"content":"I refuse"}}"#,
                200,
            ),
            (
                br#"{"models":[{"name":"installed"}]}"#,
                br#"{"message":{"content":"{\"suggestions\":[]}"},"done_reason":"length"}"#,
                200,
            ),
            (br#"{"models":[{"name":"installed"}]}"#, b"unavailable", 503),
        ];
        for (index, (models, chat, status)) in cases.into_iter().enumerate() {
            let listener = TcpListener::bind("127.0.0.1:0")?;
            let address = listener.local_addr()?;
            let replies = if index == 0 {
                vec![(200, models.to_vec())]
            } else {
                vec![(200, models.to_vec()), (status, chat.to_vec())]
            };
            let worker = std::thread::spawn(move || -> std::io::Result<()> {
                for (status, body) in replies {
                    let mut stream = accept_bounded(&listener)?;
                    let mut request = Vec::new();
                    let mut chunk = [0; 1024];
                    loop {
                        let count = stream.read(&mut chunk)?;
                        if count == 0 {
                            break;
                        }
                        request.extend_from_slice(&chunk[..count]);
                        if let Some(split) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                            let headers = String::from_utf8_lossy(&request[..split]);
                            let length = headers
                                .lines()
                                .find_map(|line| {
                                    line.strip_prefix("Content-Length: ")
                                        .and_then(|v| v.parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                            if request.len() >= split + 4 + length {
                                break;
                            }
                        }
                    }
                    write!(
                        stream,
                        "HTTP/1.1 {status} Result\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )?;
                    stream.write_all(&body)?;
                }
                Ok(())
            });
            let directory =
                std::env::temp_dir().join(format!("id-tag-failure-{}-{index}", std::process::id()));
            std::fs::create_dir_all(&directory)?;
            let path = directory.join("selected.txt");
            std::fs::write(&path, "private text")?;
            let (selected, disclosure) = SelectedFile::prepare(&path, vec![], "installed")?;
            let mut local = LocalOllama {
                child: living_fake_child()?,
                address,
            };
            assert!(
                local.suggest(&selected, &disclosure, true).await.is_err(),
                "case {index}"
            );
            assert_eq!(std::fs::read(&path)?, b"private text");
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("fake server panicked"))??;
            std::fs::remove_dir_all(directory)?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn non_loopback_endpoints_and_invalid_utf8_are_refused() -> Result<()> {
        // Oracle: address validation runs before connecting; UTF-8 decoding is strict.
        assert!(
            http_get("192.0.2.1:11434".parse()?, "/api/tags")
                .await
                .is_err()
        );
        let path = std::env::temp_dir().join(format!("id-tag-binary-{}", std::process::id()));
        std::fs::write(&path, [0xff, 0xfe])?;
        let file = std::fs::File::open(&path)?;
        assert!(read_bounded_utf8(&file).await.is_err());
        std::fs::remove_file(path)?;
        Ok(())
    }

    #[tokio::test]
    async fn only_accepted_suggestions_are_written_and_existing_keys_are_preserved() -> Result<()> {
        let node = id::local::LocalNode::open_without_legacy_migration(true).await?;
        let subject = b"selected.txt";
        let suggestions = vec![
            Suggestion {
                key: "topic".into(),
                value: "rust".into(),
            },
            Suggestion {
                key: "summary".into(),
                value: "a local note".into(),
            },
        ];
        let written =
            apply_accepted_suggestions(&node, subject, &suggestions, &[true, false]).await?;
        assert_eq!(written, [true, false]);

        let existing = apply_accepted_suggestions(
            &node,
            subject,
            &[Suggestion {
                key: "topic".into(),
                value: "replacement".into(),
            }],
            &[true],
        )
        .await?;
        assert_eq!(existing, [false]);

        let stored = node.tags().get_tags(&node.tags().global, subject).await?;
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].key.as_str(), Some("topic"));
        assert_eq!(
            stored[0].value.as_ref().and_then(|value| value.as_str()),
            Some("rust")
        );
        node.shutdown().await?;
        Ok(())
    }

    // Oracle: opening the consent-only node leaves migration pending. A legacy
    // fixture remains invisible until an explicit migration; normal opens keep
    // their historical completed-migration marker and do not reimport it.
    #[tokio::test]
    async fn consent_store_open_skips_legacy_migration_without_changing_default() -> Result<()> {
        use id::tags::{MetaDoc, MetaTag, save_meta};
        for skip_migration in [true, false] {
            let node = if skip_migration {
                id::local::LocalNode::open_without_legacy_migration(true).await?
            } else {
                id::local::LocalNode::open(true).await?
            };
            save_meta(
                &node.blobs(),
                &MetaDoc {
                    version: 1,
                    tags: vec![MetaTag {
                        subject: "unrelated.txt".into(),
                        key: "topic".into(),
                        value: Some("legacy".into()),
                        link: None,
                        created_at: 0,
                        modified_at: 0,
                    }],
                },
            )
            .await?;
            assert!(
                node.tags()
                    .get_tags(&node.tags().global, b"unrelated.txt")
                    .await?
                    .is_empty()
            );
            let imported = node.tags().migrate_legacy_meta(&node.blobs()).await?;
            assert_eq!(imported, usize::from(skip_migration));
            node.shutdown().await?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn declined_suggestions_leave_the_tag_store_empty() -> Result<()> {
        let node = id::local::LocalNode::open_without_legacy_migration(true).await?;
        let written = apply_accepted_suggestions(
            &node,
            b"selected.txt",
            &[Suggestion {
                key: "topic".into(),
                value: "rust".into(),
            }],
            &[false],
        )
        .await?;
        assert_eq!(written, [false]);
        assert!(
            node.tags()
                .get_tags(&node.tags().global, b"selected.txt")
                .await?
                .is_empty()
        );
        node.shutdown().await?;
        Ok(())
    }

    #[test]
    fn disclosure_suggestion_and_selected_file_helpers() -> Result<()> {
        let dir =
            std::env::temp_dir().join(format!("id-tag-suggestion-helpers-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("notes.md");
        std::fs::write(&file, b"# hello world")?;
        let (selected, disclosure) = SelectedFile::prepare(
            &file,
            vec![
                ("topic".into(), "roc".into()),
                ("secret_token".into(), "ignored".into()),
            ],
            "qwen2.5:0.5b",
        )?;

        assert_eq!(selected.display_name(), "notes.md");
        assert!(selected.current_tag_count() >= 1);
        assert!(disclosure.matches_file(&selected));
        assert_eq!(
            disclosure.summary_line(),
            "notes.md (13 bytes) -> qwen2.5:0.5b"
        );

        let good = Suggestion {
            key: "topic".into(),
            value: "android".into(),
        };
        assert!(good.is_valid());
        assert_eq!(good.formatted(), "topic=android");

        let empty_key = Suggestion {
            key: "   ".into(),
            value: "android".into(),
        };
        assert!(!empty_key.is_valid());

        let ctrl_val = Suggestion {
            key: "topic".into(),
            value: "bad\nvalue".into(),
        };
        assert!(!ctrl_val.is_valid());

        let long_key = Suggestion {
            key: "k".repeat(65),
            value: "ok".into(),
        };
        assert!(!long_key.is_valid());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
