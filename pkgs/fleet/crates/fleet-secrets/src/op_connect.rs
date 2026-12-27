//! Opt-in 1Password Connect REST read source (#13950).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use url::Url;

use super::{OpSource, SecretError, SecretSource, SecretValue, validate_name};

const OP_CONNECT_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(10);
const OP_CONNECT_MAX_RESPONSE_BYTES: u64 = 4 * 1024 * 1024;

/// Read-only 1Password source backed by the supported Connect REST API.
///
/// The bearer token is read from a configured file per resolve and is
/// never stored in config, emitted in an error, or persisted by this
/// source. Every request is bounded and redirects are disabled so a
/// bearer token cannot be forwarded to a different host.
pub struct OpConnectSource {
    base_url: String,
    token_file: PathBuf,
    vault: String,
    field: String,
    agent: ureq::Agent,
    vault_id: Mutex<Option<String>>,
}

impl OpConnectSource {
    /// Build a source from explicit Connect configuration. Invalid or
    /// incomplete inputs leave the source out of the chain.
    pub fn from_values(
        base_url: Option<&str>,
        token_file: Option<PathBuf>,
        vault: Option<&str>,
        field: Option<&str>,
    ) -> Option<Self> {
        let base_url = base_url.map(str::trim).filter(|value| !value.is_empty())?;
        if !fleet_config::op_connect_url_is_safe(base_url) {
            return None;
        }
        let base_url = Url::parse(base_url)
            .ok()?
            .as_str()
            .trim_end_matches('/')
            .to_string();
        let token_file = token_file.filter(|path| !path.as_os_str().is_empty())?;
        let vault = vault.map(str::trim).filter(|value| valid_segment(value))?;
        let field = match field.map(str::trim).filter(|value| !value.is_empty()) {
            Some(value) if valid_segment(value) => value,
            Some(_) => return None,
            None => OpSource::DEFAULT_FIELD,
        };
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(OP_CONNECT_ATTEMPT_TIMEOUT))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .into();
        Some(Self {
            base_url,
            token_file,
            vault: vault.to_string(),
            field: field.to_string(),
            agent,
            vault_id: Mutex::new(None),
        })
    }

    /// Build the Connect source only when the operator opted in. A
    /// per-call vault selection wins over the existing environment and
    /// config aliases, matching the op CLI.
    pub fn from_config(
        config: &fleet_config::Config,
        selected_vault: Option<&str>,
    ) -> Option<Self> {
        if !config.secrets_op_connect_read() {
            return None;
        }
        let env_vault = std::env::var(OpSource::VAULT_ENV)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let env_field = std::env::var(OpSource::FIELD_ENV)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let vault = selected_vault
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or(env_vault)
            .or_else(|| config.secrets_op_vault());
        let field = env_field.or_else(|| config.secrets_op_field());
        Self::from_values(
            config.secrets_op_connect_url().as_deref(),
            config.secrets_op_connect_token_file(),
            vault.as_deref(),
            field.as_deref(),
        )
    }

    fn unavailable(name: &str, detail: &str) -> SecretError {
        SecretError::Unavailable {
            source: "op-connect",
            name: name.to_string(),
            detail: detail.to_string(),
        }
    }

    fn token(&self, name: &str) -> Result<String, SecretError> {
        let token = std::fs::read_to_string(&self.token_file).map_err(|error| {
            Self::unavailable(
                name,
                &format!("Connect token file unreadable: {}", error.kind()),
            )
        })?;
        let token = token.trim();
        if token.is_empty() {
            return Err(Self::unavailable(name, "Connect token file is empty"));
        }
        if token
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(Self::unavailable(
                name,
                "Connect token file contains invalid characters",
            ));
        }
        Ok(token.to_string())
    }

    fn request_json(
        &self,
        url: &str,
        token: &str,
        name: &str,
        stage: &str,
    ) -> Result<serde_json::Value, SecretError> {
        let mut response = self
            .agent
            .get(url)
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .map_err(|_| Self::unavailable(name, &format!("Connect {stage} request failed")))?;
        let status = response.status().as_u16();
        if status != 200 {
            return Err(Self::unavailable(
                name,
                &format!("Connect {stage} answered HTTP {status}"),
            ));
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(OP_CONNECT_MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(|_| {
                Self::unavailable(name, &format!("Connect {stage} response unreadable"))
            })?;
        serde_json::from_str(&body)
            .map_err(|_| Self::unavailable(name, &format!("Connect {stage} returned invalid JSON")))
    }

    fn vault_id(&self, token: &str, name: &str) -> Result<String, SecretError> {
        if let Some(id) = self
            .vault_id
            .lock()
            .map_err(|_| Self::unavailable(name, "Connect vault cache unavailable"))?
            .clone()
        {
            return Ok(id);
        }
        let response = self.request_json(
            &format!("{}/v1/vaults", self.base_url),
            token,
            name,
            "vault list",
        )?;
        let vaults = response
            .as_array()
            .ok_or_else(|| Self::unavailable(name, "Connect vault list was not an array"))?;
        let mut matching = vaults.iter().filter(|vault| {
            vault.get("name").and_then(serde_json::Value::as_str) == Some(self.vault.as_str())
                || vault.get("id").and_then(serde_json::Value::as_str) == Some(self.vault.as_str())
        });
        let Some(vault) = matching.next() else {
            return Err(Self::unavailable(name, "Connect vault was not found"));
        };
        if matching.next().is_some() {
            return Err(Self::unavailable(name, "Connect vault name is ambiguous"));
        }
        let id = vault
            .get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| valid_connect_id(id))
            .ok_or_else(|| Self::unavailable(name, "Connect returned an invalid vault id"))?
            .to_string();
        let mut cached = self
            .vault_id
            .lock()
            .map_err(|_| Self::unavailable(name, "Connect vault cache unavailable"))?;
        *cached = Some(id.clone());
        Ok(id)
    }

    fn item_id(&self, token: &str, vault_id: &str, name: &str) -> Result<String, SecretError> {
        let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
        let filter = format!("title eq \"{escaped}\"");
        let url = format!(
            "{}/v1/vaults/{vault_id}/items?filter={}",
            self.base_url,
            percent_encode_query_value(&filter)
        );
        let response = self.request_json(&url, token, name, "item list")?;
        let items = response
            .as_array()
            .ok_or_else(|| Self::unavailable(name, "Connect item list was not an array"))?;
        let mut matching = items
            .iter()
            .filter(|item| item.get("title").and_then(serde_json::Value::as_str) == Some(name));
        let Some(item) = matching.next() else {
            return Err(Self::unavailable(name, "Connect item was not found"));
        };
        if matching.next().is_some() {
            return Err(Self::unavailable(name, "Connect item title is ambiguous"));
        }
        item.get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|id| valid_connect_id(id))
            .map(str::to_string)
            .ok_or_else(|| Self::unavailable(name, "Connect returned an invalid item id"))
    }
}

impl SecretSource for OpConnectSource {
    fn source_name(&self) -> &'static str {
        "op-connect"
    }

    fn resolve(&self, name: &str) -> Result<SecretValue, SecretError> {
        validate_name(name)?;
        let token = self.token(name)?;
        let vault_id = self.vault_id(&token, name)?;
        let item_id = self.item_id(&token, &vault_id, name)?;
        let response = self.request_json(
            &format!("{}/v1/vaults/{vault_id}/items/{item_id}", self.base_url),
            &token,
            name,
            "item read",
        )?;
        let fields = response
            .get("fields")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| Self::unavailable(name, "Connect item fields were missing"))?;
        let mut matching = fields.iter().filter(|field| {
            field.get("id").and_then(serde_json::Value::as_str) == Some(self.field.as_str())
                || field.get("label").and_then(serde_json::Value::as_str)
                    == Some(self.field.as_str())
        });
        let Some(field) = matching.next() else {
            return Err(Self::unavailable(name, "Connect item field was not found"));
        };
        if matching.next().is_some() {
            return Err(Self::unavailable(name, "Connect item field is ambiguous"));
        }
        let value = field
            .get("value")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty() && !value.contains('\0'))
            .ok_or_else(|| Self::unavailable(name, "Connect item field was empty or invalid"))?;
        Ok(SecretValue::from_resolved(value.to_string()))
    }
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && !value.chars().any(|character| {
            character == '/' || character == '?' || character == '#' || character.is_control()
        })
}

fn valid_connect_id(value: &str) -> bool {
    value.len() == 26
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

fn percent_encode_query_value(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                output.push(byte as char)
            }
            _ => output.push_str(&format!("%{byte:02X}")),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::thread::JoinHandle;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn token_file() -> (PathBuf, PathBuf) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock is after the Unix epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "fleet-op-connect-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create synthetic token directory");
        let path = dir.join("connect-token");
        std::fs::write(&path, "synthetic-connect-token\n").expect("write synthetic token");
        (dir, path)
    }

    fn connect_server(replies: Vec<(u16, &'static str)>) -> (String, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind fixture server");
        let address = listener.local_addr().expect("read fixture address");
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in replies {
                let (stream, _) = listener.accept().expect("accept fixture request");
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .expect("bound fixture read");
                let mut reader = BufReader::new(stream);
                let mut request_line = String::new();
                reader
                    .read_line(&mut request_line)
                    .expect("read fixture request line");
                let mut authorization = String::new();
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).expect("read fixture headers");
                    if line == "\r\n" || line == "\n" || line.is_empty() {
                        break;
                    }
                    if line.to_ascii_lowercase().starts_with("authorization:") {
                        authorization = line.trim().to_string();
                    }
                }
                requests.push(format!("{}{}", request_line.trim(), authorization));

                let mut stream = reader.into_inner();
                let reason = if status == 200 { "OK" } else { "Error" };
                write!(
                    stream,
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .expect("write fixture response");
                stream.flush().expect("flush fixture response");
            }
            requests
        });
        (format!("http://{address}"), handle)
    }

    fn fixture_source(base_url: &str, token_file: PathBuf, field: Option<&str>) -> OpConnectSource {
        OpConnectSource::from_values(Some(base_url), Some(token_file), Some("Fleet"), field)
            .expect("valid Connect source is configured")
    }

    #[test]
    fn op_connect_reads_one_named_field_from_synthetic_connect_api() {
        // Oracle (#13950): a named item in the selected vault resolves
        // its configured field through the bearer-authenticated Connect API.
        let (dir, token_file) = token_file();
        let vault_id = "00000000000000000000000000";
        let item_id = "11111111111111111111111111";
        let (url, server) = connect_server(vec![
            (
                200,
                r#"[{"id":"00000000000000000000000000","name":"Fleet"}]"#,
            ),
            (
                200,
                r#"[{"id":"11111111111111111111111111","title":"named.secret"}]"#,
            ),
            (
                200,
                r#"{"id":"11111111111111111111111111","fields":[{"id":"api-token","label":"API Token","value":"synthetic-value"}]}"#,
            ),
        ]);
        let source = fixture_source(&url, token_file, Some("api-token"));
        let value = source
            .resolve("named.secret")
            .expect("synthetic item resolves");
        assert_eq!(value.expose(), "synthetic-value");

        let requests = server.join().expect("fixture server exits");
        assert_eq!(requests.len(), 3, "vault lookup, item lookup, item read");
        assert!(
            requests.iter().all(|request| request
                .to_ascii_lowercase()
                .contains("authorization: bearer synthetic-connect-token")),
            "Connect token is sent only as the bearer header"
        );
        assert!(requests[0].starts_with("GET /v1/vaults HTTP/1.1"));
        assert!(requests[1].contains(&format!("/v1/vaults/{vault_id}/items")));
        assert!(requests[2].starts_with(&format!(
            "GET /v1/vaults/{vault_id}/items/{item_id} HTTP/1.1"
        )));
        std::fs::remove_dir_all(dir).ok();
    }

    struct CliRunner;

    impl CommandRunner for CliRunner {
        fn run(&self, program: &str, _args: &[&str]) -> Result<String, String> {
            assert_eq!(program, "op");
            Ok("cli-fallback-value".to_string())
        }
    }

    #[test]
    fn op_connect_failures_are_value_free_and_keep_the_cli_fallback() {
        // Oracle (#13950): Connect errors expose neither bearer token
        // nor response payload, and the existing CLI remains next in chain.
        let (dir, token_file) = token_file();
        let (url, server) = connect_server(vec![(
            500,
            r#"{"message":"synthetic-connect-token synthetic-response-secret"}"#,
        )]);
        let connect = fixture_source(&url, token_file.clone(), None);
        let error = connect
            .resolve("named.secret")
            .expect_err("failed Connect request is unavailable");
        let message = error.to_string();
        assert!(!message.contains("synthetic-connect-token"));
        assert!(!message.contains("synthetic-response-secret"));
        assert_eq!(server.join().expect("fixture server exits").len(), 1);

        let (url, server) =
            connect_server(vec![(500, r#"{"message":"synthetic Connect failure"}"#)]);
        let connect = fixture_source(&url, token_file, None);
        let cli = OpSource::from_values(Some("Fleet"), None, Box::new(CliRunner))
            .expect("named vault enables the CLI fallback");
        let resolver = Resolver::new(vec![Box::new(connect), Box::new(cli)]);
        let value = resolver
            .resolve("named.secret")
            .expect("CLI fallback answers after Connect failure");
        assert_eq!(value.expose(), "cli-fallback-value");
        assert_eq!(server.join().expect("fixture server exits").len(), 1);
        std::fs::remove_dir_all(dir).ok();
    }
}
