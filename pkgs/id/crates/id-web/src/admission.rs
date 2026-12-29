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
#[serde(deny_unknown_fields)]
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
    if request.method.is_empty() || !request.method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "payload",
                problem: "web route method must be non-empty uppercase ASCII",
            },
        )));
    }
    if !request.path.starts_with('/') || request.path.contains("..") {
        return Err(LifecycleRejection::Gate(AdmissionRejection::Malformed(
            EnvelopeError::Field {
                field: "payload",
                problem: "web route path must start with '/' and not traverse parents",
            },
        )));
    }
    Ok(request)
}

#[cfg(test)]
mod serde_hardening_tests {
    use super::*;

    #[test]
    fn web_route_request_denies_unknown_fields() {
        let valid = r#"{"method":"POST","path":"/api/items","body_sha256":"abcd"}"#;
        let parsed = serde_json::from_str::<WebRouteRequest>(valid);
        assert!(
            parsed.is_ok(),
            "WebRouteRequest should accept valid JSON: {parsed:?}"
        );

        let with_extra = r#"{"method":"POST","path":"/api/items","extra_field":true}"#;
        match serde_json::from_str::<WebRouteRequest>(with_extra) {
            Err(err) => {
                let msg = err.to_string();
                assert!(
                    msg.contains("unknown field"),
                    "WebRouteRequest should fail with unknown field error, got: {msg}"
                );
            }
            Ok(_) => assert!(false, "WebRouteRequest must reject unknown fields"),
        }
    }
}
