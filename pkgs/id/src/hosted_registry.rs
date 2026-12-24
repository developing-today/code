//! Trusted HTTP client for the hosted Worker's central account and binding registry.
//!
//! The client sends only public identity, binding, and signature fields. It
//! refuses clear-text remote URLs; loopback HTTP is allowed for local tests.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

const INITIAL_BINDING_PATH: &str = "/v1/internal/tenancy/initial-binding";
const ACCOUNT_READ_PATH: &str = "/v1/internal/tenancy/account";
const BINDING_READ_PATH: &str = "/v1/internal/tenancy/binding";
const REBIND_PATH: &str = "/v1/internal/bindings/rebind";

/// Public account fields sent after identity and ID-key proof verification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InitialAccount {
    /// Service-minted account identifier candidate.
    pub account_id: String,
    /// Stable authenticated provider subject; never an email address.
    pub sub: String,
    /// Optional contact metadata.
    pub email_contact: Option<String>,
    /// Account creation time in RFC 3339 UTC.
    pub created_at: String,
    /// Account tier.
    pub tier: String,
}

/// Public binding fields sent after the client proves its key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InitialBinding {
    /// Service-minted binding identifier candidate.
    pub binding_id: String,
    /// Candidate central account identifier.
    pub account_id: String,
    /// Client's public Ed25519 key in lowercase hex.
    pub iroh_id: String,
    /// Binding time in RFC 3339 UTC.
    pub bound_at: String,
}

/// Identifiers returned by the central registry after an initial write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InitialBindingResult {
    /// Authoritative central account identifier.
    pub account_id: String,
    /// Authoritative central binding identifier.
    pub binding_id: String,
    /// Public key stored by the central registry.
    pub iroh_id: String,
}

/// Account state read from the authoritative tenancy registry.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CentralAccount {
    /// Immutable central account identifier.
    pub account_id: String,
    /// Authenticated identity provider subject.
    pub sub: String,
    /// Current lifecycle state of the account (e.g. `active`, `frozen`).
    pub state: String,
    /// Tenancy tier assigned to the account.
    pub tier: String,
}

/// Binding state read from the authoritative tenancy registry.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CentralBinding {
    /// Immutable central binding identifier.
    pub binding_id: String,
    /// Lifecycle status of the binding (e.g. `active`, `revoked`).
    pub binding_status: String,
    /// Lifecycle state of the owning account.
    pub account_state: String,
    /// Owning central account identifier.
    pub account_id: String,
    /// 64-character hex-encoded iroh node public key.
    pub iroh_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountReadResponse {
    result: String,
    account_id: Option<String>,
    sub: Option<String>,
    state: Option<String>,
    tier: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BindingReadResponse {
    result: String,
    binding_id: Option<String>,
    binding_status: Option<String>,
    account_state: Option<String>,
    account_id: Option<String>,
    iroh_id: Option<String>,
}

#[derive(Serialize)]
struct InitialBindingRequest<'a> {
    account: &'a InitialAccount,
    binding: &'a InitialBinding,
}

#[derive(Deserialize)]
struct InitialBindingResponse {
    result: String,
    account_id: String,
    binding_id: String,
    iroh_id: String,
    binding_status: String,
}

#[derive(Deserialize)]
struct RebindResponse {
    result: String,
    binding_id: String,
    iroh_id: String,
    status: String,
}

/// A configured, TLS-verifying client for the hosted Worker registry routes.
pub struct CentralRegistryClient {
    base_url: reqwest::Url,
    write_token: String,
    http: reqwest::blocking::Client,
}

impl std::fmt::Debug for CentralRegistryClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CentralRegistryClient")
            .field("base_url", &self.base_url)
            .field("write_token", &"[redacted]")
            .finish_non_exhaustive()
    }
}

/// Configuration or remote registry failure. Error messages never include credentials.
#[derive(Clone, Debug, Error, PartialEq, Eq)]
pub enum CentralRegistryError {
    /// The base URL or credential is invalid.
    #[error("central registry configuration is invalid")]
    InvalidConfiguration,
    /// The central route rejected or failed to persist the public record.
    #[error("central registry write failed: {0}")]
    WriteFailed(String),
    /// The central registry read failed or returned invalid authoritative state.
    #[error("central registry read failed: {0}")]
    ReadFailed(String),
}

impl CentralRegistryClient {
    /// Read an account by its authenticated provider subject.
    pub fn account(&self, sub: &str) -> Result<Option<CentralAccount>, CentralRegistryError> {
        if sub.trim().is_empty() {
            return Err(CentralRegistryError::ReadFailed(
                "account subject must not be empty".to_owned(),
            ));
        }
        let mut endpoint = self.endpoint(ACCOUNT_READ_PATH);
        endpoint.query_pairs_mut().append_pair("sub", sub);
        let response = self
            .http
            .get(endpoint)
            .bearer_auth(&self.write_token)
            .send()
            .map_err(|_| CentralRegistryError::ReadFailed("request failed".to_owned()))?;
        if !response.status().is_success() {
            return Err(CentralRegistryError::ReadFailed(format!(
                "account read returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let body: AccountReadResponse = response
            .json()
            .map_err(|_| CentralRegistryError::ReadFailed("invalid response".to_owned()))?;
        if body.result == "missing" {
            return Ok(None);
        }
        let account = CentralAccount {
            account_id: body
                .account_id
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete account".to_owned()))?,
            sub: body
                .sub
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete account".to_owned()))?,
            state: body
                .state
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete account".to_owned()))?,
            tier: body
                .tier
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete account".to_owned()))?,
        };
        if body.result != "found"
            || account.sub != sub
            || account.account_id.is_empty()
            || account.state.is_empty()
            || account.tier.is_empty()
        {
            return Err(CentralRegistryError::ReadFailed(
                "conflicting account".to_owned(),
            ));
        }
        Ok(Some(account))
    }

    /// Read binding and owning-account state by immutable binding id.
    pub fn binding(
        &self,
        binding_id: &str,
    ) -> Result<Option<CentralBinding>, CentralRegistryError> {
        if binding_id.trim().is_empty() {
            return Err(CentralRegistryError::ReadFailed(
                "binding id must not be empty".to_owned(),
            ));
        }
        let mut endpoint = self.endpoint(BINDING_READ_PATH);
        endpoint
            .query_pairs_mut()
            .append_pair("binding_id", binding_id);
        let response = self
            .http
            .get(endpoint)
            .bearer_auth(&self.write_token)
            .send()
            .map_err(|_| CentralRegistryError::ReadFailed("request failed".to_owned()))?;
        if !response.status().is_success() {
            return Err(CentralRegistryError::ReadFailed(format!(
                "binding read returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let body: BindingReadResponse = response
            .json()
            .map_err(|_| CentralRegistryError::ReadFailed("invalid response".to_owned()))?;
        if body.result == "missing" {
            return Ok(None);
        }
        let binding = CentralBinding {
            binding_id: body
                .binding_id
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete binding".to_owned()))?,
            binding_status: body
                .binding_status
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete binding".to_owned()))?,
            account_state: body
                .account_state
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete binding".to_owned()))?,
            account_id: body
                .account_id
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete binding".to_owned()))?,
            iroh_id: body
                .iroh_id
                .ok_or_else(|| CentralRegistryError::ReadFailed("incomplete binding".to_owned()))?,
        };
        if body.result != "found"
            || binding.binding_id != binding_id
            || binding.account_id.is_empty()
            || !binding.iroh_id.bytes().all(|b| b.is_ascii_hexdigit())
            || binding.iroh_id.len() != 64
            || binding.binding_status.is_empty()
            || binding.account_state.is_empty()
        {
            return Err(CentralRegistryError::ReadFailed(
                "conflicting binding".to_owned(),
            ));
        }
        Ok(Some(binding))
    }
    /// Build a client. Remote endpoints must use HTTPS; HTTP is accepted only on loopback.
    pub fn new(
        base_url: &str,
        write_token: impl Into<String>,
    ) -> Result<Self, CentralRegistryError> {
        let base_url = reqwest::Url::parse(base_url)
            .map_err(|_| CentralRegistryError::InvalidConfiguration)?;
        let token = write_token.into();
        let loopback_http = base_url.scheme() == "http"
            && matches!(
                base_url.host_str(),
                Some("localhost" | "127.0.0.1" | "::1" | "[::1]")
            );
        if !base_url.username().is_empty()
            || base_url.password().is_some()
            || base_url.query().is_some()
            || base_url.fragment().is_some()
            || (base_url.scheme() != "https" && !loopback_http)
            || token.is_empty()
            || token
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(CentralRegistryError::InvalidConfiguration);
        }
        let mut base_url = base_url;
        if !base_url.path().ends_with('/') {
            let path = format!("{}/", base_url.path());
            base_url.set_path(&path);
        }
        let http = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| CentralRegistryError::InvalidConfiguration)?;
        Ok(Self {
            base_url,
            write_token: token,
            http,
        })
    }

    /// Read endpoint and token from `ID_TENANCY_REGISTRY_URL` and
    /// `ID_TENANCY_REGISTRY_WRITE_TOKEN`.
    pub fn from_env() -> Result<Self, CentralRegistryError> {
        let url = std::env::var("ID_TENANCY_REGISTRY_URL")
            .map_err(|_| CentralRegistryError::InvalidConfiguration)?;
        let token = std::env::var("ID_TENANCY_REGISTRY_WRITE_TOKEN")
            .map_err(|_| CentralRegistryError::InvalidConfiguration)?;
        Self::new(&url, token)
    }

    /// Persist a verified first account and binding; return central identifiers.
    pub fn register_initial_binding(
        &self,
        account: &InitialAccount,
        binding: &InitialBinding,
    ) -> Result<InitialBindingResult, CentralRegistryError> {
        let response = self
            .http
            .post(self.endpoint(INITIAL_BINDING_PATH))
            .bearer_auth(&self.write_token)
            .json(&InitialBindingRequest { account, binding })
            .send()
            .map_err(|_| CentralRegistryError::WriteFailed("request failed".to_owned()))?;
        if !response.status().is_success() {
            return Err(CentralRegistryError::WriteFailed(format!(
                "initial binding returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let body: InitialBindingResponse = response
            .json()
            .map_err(|_| CentralRegistryError::WriteFailed("invalid response".to_owned()))?;
        if body.result != "registered"
            || body.binding_status != "active"
            || body.account_id.is_empty()
            || body.binding_id.is_empty()
            || body.iroh_id != binding.iroh_id
        {
            return Err(CentralRegistryError::WriteFailed(
                "registry returned a conflicting identity or binding".to_owned(),
            ));
        }
        Ok(InitialBindingResult {
            account_id: body.account_id,
            binding_id: body.binding_id,
            iroh_id: body.iroh_id,
        })
    }

    /// Publish a complete signed rebind record. The Worker verifies both signatures.
    pub fn publish_rebind(
        &self,
        record: &crate::hosted_binding::RebindRecord,
    ) -> Result<(), CentralRegistryError> {
        let response = self
            .http
            .post(self.endpoint(REBIND_PATH))
            .json(record)
            .send()
            .map_err(|_| CentralRegistryError::WriteFailed("request failed".to_owned()))?;
        if !response.status().is_success() {
            return Err(CentralRegistryError::WriteFailed(format!(
                "rebind returned HTTP {}",
                response.status().as_u16()
            )));
        }
        let body: RebindResponse = response
            .json()
            .map_err(|_| CentralRegistryError::WriteFailed("invalid response".to_owned()))?;
        if body.result != "rebound"
            || body.binding_id != record.binding_id
            || body.iroh_id != record.new_iroh_id
            || body.status != "active"
        {
            return Err(CentralRegistryError::WriteFailed(
                "registry returned a conflicting rebind".to_owned(),
            ));
        }
        Ok(())
    }

    fn endpoint(&self, path: &str) -> reqwest::Url {
        let path = path.trim_start_matches('/');
        self.base_url
            .join(path)
            .unwrap_or_else(|_| self.base_url.clone())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
mod tests {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::thread;
    use std::time::{Duration, Instant};

    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::Value;

    use super::{CentralRegistryClient, CentralRegistryError};
    use crate::hosted_binding::{CeremonyError, HostedBindingService, RebindRecord};

    fn request(stream: &mut TcpStream) -> String {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout");
        let mut received = Vec::new();
        let mut buffer = [0u8; 4096];
        let body_start = loop {
            let count = stream.read(&mut buffer).expect("read request");
            assert_ne!(count, 0, "connection closed before headers");
            received.extend_from_slice(&buffer[..count]);
            if let Some(offset) = received.windows(4).position(|part| part == b"\r\n\r\n") {
                break offset + 4;
            }
        };
        let headers = String::from_utf8_lossy(&received[..body_start]);
        let content_length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().expect("content length"))
            })
            .unwrap_or(0);
        while received.len() < body_start + content_length {
            let count = stream.read(&mut buffer).expect("read request body");
            assert_ne!(count, 0, "connection closed before body");
            received.extend_from_slice(&buffer[..count]);
        }
        String::from_utf8(received).expect("HTTP request is UTF-8")
    }

    fn start_server(response: String) -> (String, thread::JoinHandle<String>) {
        start_server_status(200, response)
    }

    fn start_server_status(status: u16, response: String) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock registry");
        let address = listener.local_addr().expect("mock address");
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept registry request");
            let seen = request(&mut stream);
            write!(
                stream,
                "HTTP/1.1 {status} Response\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                response.len(),
                response
            )
            .expect("write mock response");
            seen
        });
        (format!("http://{address}"), worker)
    }

    #[test]
    fn verified_initial_binding_sends_only_public_fields_and_uses_registry_ids() {
        // Oracle: the mock Worker returns central identifiers; only the exact
        // public route fields cross the wire, and the local signed record uses
        // those returned identifiers.
        let key = SigningKey::from_bytes(&[0; 32]);
        let response = serde_json::json!({
            "result": "registered",
            "account_id": "central-account",
            "binding_id": "central-binding",
            "iroh_id": crate::hosted_binding::hex_encode(&key.verifying_key().to_bytes()),
            "binding_status": "active"
        })
        .to_string();
        let (base, server) = start_server(response);
        let client = CentralRegistryClient::new(&base, "registry-write-secret")
            .expect("configure loopback registry client");
        let mut service =
            HostedBindingService::with_seed("hosted.test", [9; 32]).with_central_registry(client);
        service
            .signup_account("provider-sub-1", Some("contact@example.test"), "free")
            .expect("signup");
        let challenge = service
            .request_challenge("provider-sub-1", &key.verifying_key().to_bytes())
            .expect("challenge");
        let proof = key.sign(&HostedBindingService::canonical_transcript(&challenge));
        let binding = service
            .submit_proof(
                "provider-sub-1",
                &challenge.challenge_id,
                &proof.to_bytes(),
                None,
            )
            .expect("registry-backed binding");
        assert_eq!(binding.account_id, "central-account");
        assert_eq!(binding.binding_id, "central-binding");

        let wire = server.join().expect("registry thread");
        assert!(wire.starts_with("POST /v1/internal/tenancy/initial-binding HTTP/1.1"));
        assert!(
            wire.to_ascii_lowercase()
                .contains("authorization: bearer registry-write-secret")
        );
        let (_, body) = wire.split_once("\r\n\r\n").expect("request body");
        let value: Value = serde_json::from_str(body).expect("JSON payload");
        assert_eq!(value["account"]["sub"], "provider-sub-1");
        assert_eq!(value["account"]["email_contact"], "contact@example.test");
        assert_eq!(
            value["binding"]["iroh_id"],
            crate::hosted_binding::hex_encode(&key.verifying_key().to_bytes())
        );
        assert_eq!(
            value["account"].as_object().expect("account object").len(),
            5
        );
        assert_eq!(
            value["binding"].as_object().expect("binding object").len(),
            4
        );
        assert!(!body.contains("private"));
        assert!(!body.contains("registry-write-secret"));
    }

    #[test]
    fn central_account_and_binding_reads_are_authenticated_and_validate_identity() {
        // Oracle: both typed reads request the authenticated central routes,
        // decode authoritative state, and reject records for another identity.
        let account_json = r#"{"result":"found","accountId":"acct-1","sub":"subject-1","state":"active","tier":"standard"}"#;
        let (base, server) = start_server(account_json.to_owned());
        let client = CentralRegistryClient::new(&base, "registry-read-secret").expect("client");
        let account = client
            .account("subject-1")
            .expect("read account")
            .expect("account row");
        assert_eq!(account.account_id, "acct-1");
        assert_eq!(account.state, "active");
        let wire = server.join().expect("server");
        assert!(wire.starts_with("GET /v1/internal/tenancy/account?sub=subject-1 HTTP/1.1"));
        assert!(
            wire.to_ascii_lowercase()
                .contains("authorization: bearer registry-read-secret")
        );

        let binding_json = format!(
            r#"{{"result":"found","bindingId":"{}","bindingStatus":"active","accountState":"active","accountId":"acct-1","irohId":"{}"}}"#,
            "a".repeat(32),
            "b".repeat(64)
        );
        let (base, server) = start_server(binding_json);
        let client = CentralRegistryClient::new(&base, "registry-read-secret").expect("client");
        let binding = client
            .binding(&"a".repeat(32))
            .expect("read binding")
            .expect("binding row");
        assert_eq!(binding.account_id, "acct-1");
        assert_eq!(binding.iroh_id, "b".repeat(64));
        let wire = server.join().expect("server");
        assert!(wire.starts_with(&format!(
            "GET /v1/internal/tenancy/binding?binding_id={} HTTP/1.1",
            "a".repeat(32)
        )));
    }

    #[test]
    fn an_invalid_client_key_proof_never_calls_the_registry() {
        // Oracle: the accepted boundary is submit_proof's signature check;
        // before a valid proof there must be no socket connection or write.
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock registry");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let base = format!("http://{}", listener.local_addr().expect("mock address"));
        let client = CentralRegistryClient::new(&base, "registry-write-secret")
            .expect("configure loopback registry client");
        let mut service =
            HostedBindingService::with_seed("hosted.test", [9; 32]).with_central_registry(client);
        service
            .signup_account("provider-sub-2", None, "free")
            .expect("signup");
        let key = SigningKey::from_bytes(&[1; 32]);
        let attacker = SigningKey::from_bytes(&[2; 32]);
        let challenge = service
            .request_challenge("provider-sub-2", &key.verifying_key().to_bytes())
            .expect("challenge");
        let invalid = attacker.sign(&HostedBindingService::canonical_transcript(&challenge));
        assert_eq!(
            service.submit_proof(
                "provider-sub-2",
                &challenge.challenge_id,
                &invalid.to_bytes(),
                None,
            ),
            Err(CeremonyError::BadSignature)
        );

        let deadline = Instant::now() + Duration::from_millis(200);
        loop {
            match listener.accept() {
                Ok(_) => panic!("registry received a request before proof verification"),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        break;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => panic!("mock registry accept failed: {error}"),
            }
        }
    }

    #[test]
    fn a_registry_failure_does_not_commit_the_local_binding() {
        // Oracle: even after valid client proof, a failing central write
        // returns an error and leaves the account without a local binding.
        let (base, server) =
            start_server_status(503, r#"{"error":"registry_write_unconfigured"}"#.to_owned());
        let client = CentralRegistryClient::new(&base, "registry-write-secret")
            .expect("configure loopback registry client");
        let mut service =
            HostedBindingService::with_seed("hosted.test", [9; 32]).with_central_registry(client);
        service
            .signup_account("provider-sub-3", None, "free")
            .expect("signup");
        let key = SigningKey::from_bytes(&[3; 32]);
        let challenge = service
            .request_challenge("provider-sub-3", &key.verifying_key().to_bytes())
            .expect("challenge");
        let proof = key.sign(&HostedBindingService::canonical_transcript(&challenge));
        assert_eq!(
            service.submit_proof(
                "provider-sub-3",
                &challenge.challenge_id,
                &proof.to_bytes(),
                None,
            ),
            Err(CeremonyError::RegistryWrite)
        );
        // The central registry rejected the write, so the read accessor
        // fails closed instead of returning the still-cached empty account.
        assert_eq!(service.account("provider-sub-3"), None);
        let wire = server.join().expect("registry thread");
        assert!(wire.starts_with("POST /v1/internal/tenancy/initial-binding HTTP/1.1"));
    }

    #[test]
    fn signed_rebind_is_posted_as_the_public_wire_record() {
        // Oracle: the rebind endpoint receives the exact signed record shape
        // and no private key material; its 2xx answer completes publication.
        let response = serde_json::json!({
            "result": "rebound",
            "binding_id": "binding-1",
            "iroh_id": "22".repeat(32),
            "status": "active"
        })
        .to_string();
        let (base, server) = start_server(response);
        let client = CentralRegistryClient::new(&base, "registry-write-secret")
            .expect("configure loopback registry client");
        let record = RebindRecord {
            rebind_id: "rebind-1".to_owned(),
            binding_id: "binding-1".to_owned(),
            old_iroh_id: "11".repeat(32),
            new_iroh_id: "22".repeat(32),
            effective_at: "2026-12-10T20:00:00Z".to_owned(),
            via: "old-key-signature".to_owned(),
            service_signature: "33".repeat(64),
            new_key_countersignature: "44".repeat(64),
        };
        client
            .publish_rebind(&record)
            .expect("publish signed rebind");
        let wire = server.join().expect("registry thread");
        assert!(wire.starts_with("POST /v1/internal/bindings/rebind HTTP/1.1"));
        let (_, body) = wire.split_once("\r\n\r\n").expect("request body");
        let value: Value = serde_json::from_str(body).expect("JSON payload");
        assert_eq!(value["binding_id"], "binding-1");
        assert_eq!(value["old_iroh_id"], record.old_iroh_id);
        assert_eq!(value["new_iroh_id"], record.new_iroh_id);
        assert_eq!(value["service_signature"], record.service_signature);
        assert_eq!(
            value["new_key_countersignature"],
            record.new_key_countersignature
        );
        assert_eq!(value.as_object().expect("record object").len(), 8);
        assert!(!body.contains("private"));
        assert!(!body.contains("registry-write-secret"));
    }

    #[test]
    fn client_accepts_ipv6_loopback_and_rejects_control_tokens_and_empty_reads() {
        let client = CentralRegistryClient::new("http://[::1]:8080", "valid-token")
            .expect("IPv6 loopback HTTP should be accepted");
        assert_eq!(
            client.account("   "),
            Err(CentralRegistryError::ReadFailed(
                "account subject must not be empty".to_owned()
            ))
        );
        assert_eq!(
            client.binding(""),
            Err(CentralRegistryError::ReadFailed(
                "binding id must not be empty".to_owned()
            ))
        );
        assert_eq!(
            CentralRegistryClient::new("https://registry.example.test", "bad\0token").unwrap_err(),
            CentralRegistryError::InvalidConfiguration
        );
        assert_eq!(
            CentralRegistryClient::new("https://registry.example.test", "bad\x1btoken")
                .unwrap_err(),
            CentralRegistryError::InvalidConfiguration
        );
    }
}
