//! Opt-in read-only Bitwarden Secrets Manager source using the official SDK.
//!
//! The SDK owns access-token exchange and local decryption. Errors are
//! deliberately reduced to fixed stages: SDK errors may contain response
//! details, and SDK response types contain plaintext secret fields.

use std::time::Duration;

use bitwarden::{
    Client,
    auth::login::AccessTokenLoginRequest,
    secrets_manager::{
        ClientSecretsExt,
        secrets::{SecretIdentifiersByProjectRequest, SecretIdentifiersRequest, SecretsGetRequest},
    },
};
use uuid::Uuid;

use crate::{SecretError, SecretSource, SecretValue, bws_access_token, validate_name};

const BWS_SDK_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(15);

/// Value-free failures from the SDK adapter. Never retain or format the SDK
/// error, because error payloads are not a safe diagnostic boundary.
#[derive(Clone, Copy, Debug)]
pub(crate) enum BwsSdkFailure {
    MissingToken,
    RuntimeUnavailable,
    DebugLoggingEnabled,
    Authentication,
    List,
    Malformed,
    Get,
    Timeout,
}

impl BwsSdkFailure {
    fn detail(self) -> &'static str {
        match self {
            Self::MissingToken => "Bitwarden access token unavailable",
            Self::RuntimeUnavailable => "Bitwarden SDK runtime unavailable",
            Self::DebugLoggingEnabled => "Bitwarden SDK disabled with debug logging enabled",
            Self::Authentication => "Bitwarden SDK authentication failed",
            Self::List => "Bitwarden SDK secret listing failed",
            Self::Malformed => "Bitwarden SDK returned an invalid response",
            Self::Get => "Bitwarden SDK secret retrieval failed",
            Self::Timeout => "Bitwarden SDK request timed out",
        }
    }
}

/// Injectable adapter boundary for tests and future SDK upgrades.
pub(crate) trait BwsSdkClient: Send + Sync {
    fn resolve(
        &self,
        organization_id: Uuid,
        project_id: Option<Uuid>,
        name: &str,
    ) -> Result<Option<String>, BwsSdkFailure>;
}

/// The embedded BWS read leg. It only joins a resolver when explicitly
/// enabled in config; the `bws` CLI remains the following fallback.
pub(crate) struct BwsSdkSource {
    organization_id: Uuid,
    project_id: Option<Uuid>,
    client: Box<dyn BwsSdkClient>,
}

impl BwsSdkSource {
    pub(crate) fn from_config(
        config: &fleet_config::Config,
        selected_project: Option<&str>,
    ) -> Option<Self> {
        if !config.secrets.bws_embedded_read {
            return None;
        }
        let organization_id =
            Uuid::parse_str(config.secrets.bws_organization_id.as_deref()?).ok()?;
        if organization_id.is_nil() {
            return None;
        }
        let project_id = match selected_project {
            Some(project) => {
                let id = Uuid::parse_str(project).ok()?;
                if id.is_nil() {
                    return None;
                }
                Some(id)
            }
            None => None,
        };
        Some(Self::with_client(
            organization_id,
            project_id,
            Box::new(OfficialBwsSdkClient::new()),
        ))
    }

    fn with_client(
        organization_id: Uuid,
        project_id: Option<Uuid>,
        client: Box<dyn BwsSdkClient>,
    ) -> Self {
        Self {
            organization_id,
            project_id,
            client,
        }
    }
}

impl SecretSource for BwsSdkSource {
    fn source_name(&self) -> &'static str {
        "bws-sdk"
    }

    fn resolve(&self, name: &str) -> Result<SecretValue, SecretError> {
        validate_name(name)?;
        match self
            .client
            .resolve(self.organization_id, self.project_id, name)
        {
            Ok(Some(value)) if value.contains('\0') => Err(SecretError::Unavailable {
                source: self.source_name(),
                name: name.to_string(),
                detail: "Bitwarden SDK returned a secret containing NUL bytes".to_string(),
            }),
            Ok(Some(value)) if !value.trim().is_empty() => Ok(SecretValue::from_resolved(value)),
            Ok(Some(_)) => Err(SecretError::Unavailable {
                source: self.source_name(),
                name: name.to_string(),
                detail: "Bitwarden SDK returned an empty secret value".to_string(),
            }),
            Ok(None) => Err(SecretError::NotFound {
                source: self.source_name(),
                name: name.to_string(),
            }),
            Err(error) => Err(SecretError::Unavailable {
                source: self.source_name(),
                name: name.to_string(),
                detail: error.detail().to_string(),
            }),
        }
    }
}

struct OfficialBwsSdkClient {
    runtime: Option<tokio::runtime::Runtime>,
}

impl OfficialBwsSdkClient {
    fn new() -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok();
        Self { runtime }
    }
}

impl BwsSdkClient for OfficialBwsSdkClient {
    fn resolve(
        &self,
        organization_id: Uuid,
        project_id: Option<Uuid>,
        name: &str,
    ) -> Result<Option<String>, BwsSdkFailure> {
        // SDK 1.0 logs access-token request/login internals at Debug.
        // Refuse before reading credentials when that verbosity is enabled.
        if log::max_level() >= log::LevelFilter::Debug {
            return Err(BwsSdkFailure::DebugLoggingEnabled);
        }
        // A synchronous SecretSource can also be called from async code.
        // Do not nest block_on (which panics); preserve CLI fallback instead.
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(BwsSdkFailure::RuntimeUnavailable);
        }
        let runtime = self
            .runtime
            .as_ref()
            .ok_or(BwsSdkFailure::RuntimeUnavailable)?;
        let token = bws_access_token().ok_or(BwsSdkFailure::MissingToken)?;
        let name = name.to_string();
        let result = runtime.block_on(async {
            tokio::time::timeout(BWS_SDK_ATTEMPT_TIMEOUT, async move {
                let client = Client::new(None);
                client
                    .auth()
                    .login_access_token(&AccessTokenLoginRequest {
                        access_token: token,
                        state_file: None,
                    })
                    .await
                    .map_err(|_| BwsSdkFailure::Authentication)?;

                let identifiers = match project_id {
                    Some(project_id) => {
                        client
                            .secrets()
                            .list_by_project(&SecretIdentifiersByProjectRequest { project_id })
                            .await
                    }
                    None => {
                        client
                            .secrets()
                            .list(&SecretIdentifiersRequest { organization_id })
                            .await
                    }
                }
                .map_err(|_| BwsSdkFailure::List)?;

                let mut matching = identifiers.data.into_iter().filter(|item| item.key == name);
                let Some(identifier) = matching.next() else {
                    return Ok(None);
                };
                if matching.next().is_some() {
                    return Err(BwsSdkFailure::Malformed);
                }

                let secrets = client
                    .secrets()
                    .get_by_ids(SecretsGetRequest {
                        ids: vec![identifier.id],
                    })
                    .await
                    .map_err(|_| BwsSdkFailure::Get)?;
                let mut secrets = secrets.data.into_iter();
                let Some(secret) = secrets.next() else {
                    return Err(BwsSdkFailure::Malformed);
                };
                if secrets.next().is_some() || secret.id != identifier.id || secret.key != name {
                    return Err(BwsSdkFailure::Malformed);
                }
                Ok(Some(secret.value))
            })
            .await
        });

        match result {
            Ok(result) => result,
            Err(_) => Err(BwsSdkFailure::Timeout),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct FakeSdkClient {
        answer: Result<Option<&'static str>, BwsSdkFailure>,
        calls: Arc<AtomicUsize>,
    }

    impl FakeSdkClient {
        fn returning(answer: Result<Option<&'static str>, BwsSdkFailure>) -> Self {
            Self {
                answer,
                calls: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl BwsSdkClient for FakeSdkClient {
        fn resolve(
            &self,
            _organization_id: Uuid,
            _project_id: Option<Uuid>,
            _name: &str,
        ) -> Result<Option<String>, BwsSdkFailure> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.answer.map(|value| value.map(str::to_string))
        }
    }

    fn source(client: FakeSdkClient) -> BwsSdkSource {
        BwsSdkSource::with_client(Uuid::nil(), None, Box::new(client))
    }

    #[test]
    fn injected_sdk_source_resolves_without_spawning_a_cli() {
        // Oracle (#13950): the SDK adapter returns a value by name, and
        // the fake adapter proves this path does not depend on `bws`.
        let client = FakeSdkClient::returning(Ok(Some("sdk-test-value")));
        let calls = client.calls.clone();
        let source = source(client);
        assert_eq!(source.source_name(), "bws-sdk");
        let value = source.resolve("some.name").unwrap();
        assert_eq!(value.expose(), "sdk-test-value");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn sdk_failures_are_value_free_and_fall_through_to_the_cli_source() {
        // Oracle (#13950): an SDK error is sanitized before becoming a
        // resolver diagnostic; the next BWS source remains usable.
        struct FakeBws;
        impl super::super::CommandRunner for FakeBws {
            fn run(&self, _program: &str, args: &[&str]) -> Result<String, String> {
                match args.get(1).copied() {
                    Some("list") => Ok(r#"[{"id":"secret-id","key":"some.name"}]"#.to_string()),
                    Some("get") => Ok(r#"{"value":"cli-test-value"}"#.to_string()),
                    _ => Err("unexpected command".to_string()),
                }
            }
        }
        let sdk = source(FakeSdkClient::returning(Err(BwsSdkFailure::Get)));
        let cli = super::super::BwsSource::with_runner(Box::new(FakeBws));
        let resolver = super::super::Resolver::new(vec![Box::new(sdk), Box::new(cli)]);
        let value = resolver.resolve("some.name").unwrap();
        assert_eq!(value.expose(), "cli-test-value");

        let failed = source(FakeSdkClient::returning(Err(BwsSdkFailure::Get)))
            .resolve("some.name")
            .unwrap_err();
        let diagnostic = format!("{failed:?}");
        assert!(diagnostic.contains("Bitwarden SDK secret retrieval failed"));
        assert!(!diagnostic.contains("sdk-test-value"));
        assert!(!diagnostic.contains("cli-test-value"));

        let malformed = source(FakeSdkClient::returning(Err(BwsSdkFailure::Malformed)))
            .resolve("some.name")
            .unwrap_err();
        assert!(matches!(
            malformed,
            SecretError::Unavailable { detail, .. }
                if detail == "Bitwarden SDK returned an invalid response"
        ));
    }

    #[test]
    fn invalid_secret_name_is_rejected_before_calling_sdk() {
        let client = FakeSdkClient::returning(Ok(Some("should-not-resolve")));
        let calls = client.calls.clone();
        let source = source(client);
        assert!(source.resolve("").is_err());
        assert!(source.resolve("bad\nname").is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn empty_whitespace_and_nul_secret_values_fail_closed_without_leaking_value() {
        for bad in ["", "   \n\t  ", "secret\0tail"] {
            let err = source(FakeSdkClient::returning(Ok(Some(bad))))
                .resolve("some.name")
                .expect_err("invalid secret value must fail closed");
            let diagnostic = format!("{err:?}");
            assert!(!diagnostic.contains("secret\0tail"));
            assert!(matches!(err, SecretError::Unavailable { .. }));
        }
    }

    #[test]
    fn from_config_rejects_nil_organization_and_project_uuids() {
        let mut config = fleet_config::Config::default();
        config.secrets.bws_embedded_read = true;
        config.secrets.bws_organization_id = Some(Uuid::nil().to_string());
        assert!(BwsSdkSource::from_config(&config, None).is_none());

        config.secrets.bws_organization_id =
            Some("00000000-0000-0000-0000-000000000001".to_string());
        assert!(
            BwsSdkSource::from_config(&config, Some("00000000-0000-0000-0000-000000000000"))
                .is_none()
        );
    }
}
