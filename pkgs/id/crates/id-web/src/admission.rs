//! Web HTTP route ingress through the fixed admission pipeline
//! (P-ING-04, issue #10192).

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use id_core::admission_gate::{
    AdmissionContext, AdmissionGate, AdmissionReceipt, AdmissionRejection,
};
use id_core::signed_envelope::{Envelope, EnvelopeError};
use id_store::admission::{
    AdmissionPipeline, Annotation, FileOperationLedger, FileOutboxJournal, HookId,
    LifecycleRejection, OperationId, PipelineOutcome, QueuedOperation, Reauthorizer,
};
use serde::{Deserialize, Serialize};

/// Signing domain of the web-route admission carrier (P-ING-04,
/// issue #10192): the payload is the UTF-8 JSON encoding of a
/// [`WebRouteRequest`].
pub const WEB_ROUTE_DOMAIN: &str = "id/web/route";

/// Canonical HTTP route request carried inside a [`WEB_ROUTE_DOMAIN`]
/// admission envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebRouteRequest {
    /// Uppercase HTTP method (e.g., `"POST"`, `"DELETE"`, `"GET"`).
    pub method: String,
    /// Normalized request path starting with `'/'`.
    pub path: String,
    /// Optional hex SHA-256 digest of the HTTP request body.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_sha256: Option<String>,
}

/// Web HTTP route ingress routed through the fixed admission pipeline
/// (P-ING-04, issue #10192).
pub struct WebRouteAdmission {
    pipeline: AdmissionPipeline,
}

impl fmt::Debug for WebRouteAdmission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebRouteAdmission").finish_non_exhaustive()
    }
}

impl WebRouteAdmission {
    /// Builds an admission adapter over a ready pipeline whose gate
    /// policy admits [`WEB_ROUTE_DOMAIN`].
    #[must_use]
    pub fn new(pipeline: AdmissionPipeline) -> Self {
        Self { pipeline }
    }

    /// Builds a durable adapter persisting its operation ledger at
    /// `dir/admission-ledger` and outbox journal at `dir/admission-outbox`.
    #[must_use]
    pub fn durable(
        dir: impl AsRef<Path>,
        gate: AdmissionGate,
        reauthorizer: Arc<dyn Reauthorizer>,
    ) -> Self {
        let dir = dir.as_ref();
        let pipeline = AdmissionPipeline::new(
            gate,
            reauthorizer,
            Arc::new(FileOperationLedger::new(dir.join("admission-ledger"))),
            Arc::new(FileOutboxJournal::new(dir.join("admission-outbox"))),
        );
        Self::new(pipeline)
    }

    /// The underlying pipeline, for hook registration and outbox retry.
    #[must_use]
    pub fn pipeline(&self) -> &AdmissionPipeline {
        &self.pipeline
    }

    /// Admits one signed [`WebRouteRequest`] carrier through the fixed
    /// pipeline and invokes `commit` only after carrier, envelope,
    /// replay, prepare-hook, and reauthorization checks all pass.
    ///
    /// # Errors
    ///
    /// Returns [`LifecycleRejection`] naming the stage that refused.
    pub fn admit_route<T>(
        &self,
        operation_id: OperationId,
        envelope: &Envelope,
        context: &AdmissionContext,
        commit: impl FnOnce(&WebRouteRequest) -> Result<T, String>,
    ) -> Result<WebRouteAdmissionOutcome<T>, LifecycleRejection> {
        let request = check_web_route_carrier(envelope)?;
        let mut slot: Option<T> = None;
        let outcome = self
            .pipeline
            .run(operation_id, envelope, context, |_commit| {
                let committed = commit(&request)?;
                slot = Some(committed);
                Ok(())
            })?;
        match outcome {
            PipelineOutcome::Committed {
                receipt,
                annotations,
                pending_outbox,
                follow_ups,
                policy_epoch,
            } => match slot {
                Some(result) => Ok(WebRouteAdmissionOutcome::Committed {
                    receipt,
                    annotations,
                    pending_outbox,
                    follow_ups,
                    policy_epoch,
                    request,
                    result,
                }),
                None => Err(LifecycleRejection::CommitFailed {
                    problem: "the commit step did not record its web-route outcome".to_owned(),
                }),
            },
            PipelineOutcome::AlreadyCommitted { receipt } => {
                Ok(WebRouteAdmissionOutcome::AlreadyCommitted { receipt })
            }
        }
    }
}

/// Outcome of one pipeline-backed web-route admission.
#[derive(Debug)]
pub enum WebRouteAdmissionOutcome<T> {
    /// The route request committed in this run.
    Committed {
        /// The fixed-gate receipt.
        receipt: AdmissionReceipt,
        /// Prepare-phase annotations in deterministic hook order.
        annotations: Vec<Annotation>,
        /// Outbox hooks whose delivery is pending retry.
        pending_outbox: Vec<HookId>,
        /// Follow-up operations requested by hooks during this run.
        follow_ups: Vec<QueuedOperation>,
        /// The policy epoch reauthorization judged at commit.
        policy_epoch: u64,
        /// The decoded web route request.
        request: WebRouteRequest,
        /// The caller's commit-step result.
        result: T,
    },
    /// The operation was already committed earlier; no hook or commit ran.
    AlreadyCommitted {
        /// The original admission's receipt.
        receipt: AdmissionReceipt,
    },
}

const MAX_METHOD_LEN: usize = 16;
const MAX_PATH_LEN: usize = 4096;
const SHA256_HEX_LEN: usize = 64;

fn check_web_route_carrier(envelope: &Envelope) -> Result<WebRouteRequest, LifecycleRejection> {
    if envelope.body.domain != WEB_ROUTE_DOMAIN {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "domain",
                problem: "is not the web-route carrier domain",
            },
        )));
    }
    let request: WebRouteRequest = serde_json::from_slice(&envelope.payload).map_err(|_| {
        LifecycleRejection::Gate(AdmissionRejection::Malformed(EnvelopeError::Field {
            field: "payload",
            problem: "is not a decodable WebRouteRequest JSON payload",
        }))
    })?;
    validate_web_route_request(&request)?;
    Ok(request)
}

fn validate_web_route_request(request: &WebRouteRequest) -> Result<(), LifecycleRejection> {
    if request.method.is_empty()
        || request.method.len() > MAX_METHOD_LEN
        || !request.method.bytes().all(|b| b.is_ascii_uppercase())
    {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "payload",
                problem: "web route method must be 1..=16 uppercase ASCII bytes",
            },
        )));
    }
    if !request.path.starts_with('/')
        || request.path.len() > MAX_PATH_LEN
        || request.path.contains("..")
        || request.path.contains('\\')
        || request.path.bytes().any(|b| b.is_ascii_control())
    {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "payload",
                problem: "web route path must start with '/', be <= 4096 bytes, and omit traversal, backslashes, or control bytes",
            },
        )));
    }
    if let Some(digest) = &request.body_sha256 {
        if digest.len() != SHA256_HEX_LEN
            || !digest
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
                EnvelopeError::Field {
                    field: "payload",
                    problem: "web route body_sha256 must be 64 lowercase hex characters",
                },
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample_request() -> WebRouteRequest {
        WebRouteRequest {
            method: "POST".to_owned(),
            path: "/api/v1/items".to_owned(),
            body_sha256: Some("0123456789abcdef".repeat(4)),
        }
    }

    #[test]
    fn accepts_valid_request_with_and_without_body_digest() {
        assert!(validate_web_route_request(&sample_request()).is_ok());
        let mut no_body = sample_request();
        no_body.method = "GET".to_owned();
        no_body.body_sha256 = None;
        assert!(validate_web_route_request(&no_body).is_ok());
    }

    #[test]
    fn rejects_empty_lowercase_or_oversized_method() {
        for bad_method in ["", "post", "GET ", &"A".repeat(MAX_METHOD_LEN + 1)] {
            let mut req = sample_request();
            req.method = bad_method.to_owned();
            assert!(validate_web_route_request(&req).is_err());
        }
    }

    #[test]
    fn rejects_traversal_control_chars_backslashes_and_oversized_path() {
        let oversized = format!("/{}", "a".repeat(MAX_PATH_LEN));
        for bad_path in [
            "api/v1/items",
            "/api/../secret",
            "/api\\secret",
            "/api/v1/items\r\nX-Injected: 1",
            "/api/v1/items\0",
            oversized.as_str(),
        ] {
            let mut req = sample_request();
            req.path = bad_path.to_owned();
            assert!(validate_web_route_request(&req).is_err());
        }
    }

    #[test]
    fn rejects_malformed_body_sha256() {
        for bad_digest in [
            "",
            "deadbeef",
            &"A".repeat(SHA256_HEX_LEN),
            &"g".repeat(SHA256_HEX_LEN),
            &"0".repeat(SHA256_HEX_LEN + 1),
        ] {
            let mut req = sample_request();
            req.body_sha256 = Some(bad_digest.to_owned());
            assert!(validate_web_route_request(&req).is_err());
        }
    }
}
