//! Webhook commands on the scoped ledger — the REL-03 §7 move
//! (developing-today/code#9513), as fixed by the record's
//! 2026-12-09 decision section
//! (`doc/2026-11-25T20-47-34Z_design_rel03_idempotency_identity_receipts/`).
//!
//! A DSP-01 webhook command is routed one of two ways:
//!
//! * `/fleet priority <value>` becomes a `fleet.command/v1` envelope
//!   and is presented to [`OperationLedger`]. Its work pair is the
//!   DSP-04 route target, its reason is `manual_exact_urgency`, and
//!   its `operation_id` is minted per delivery.
//! * Every other verb is argument-free and keeps the DSP-01 key-only
//!   [`AcceptanceLedger`] until the #9200 registry has a reason code
//!   for a plain slash command. A non-priority verb that carries
//!   arguments is refused, never accepted without a digest (§3.2).
//!
//! Authorization runs before anything else and records nothing, so an
//! unauthorized actor learns neither the route nor the ledger state.
//! Like its siblings this is a pure model with no I/O.

use std::fmt;

use super::idempotency::{AcceptError, Acceptance, KeySource, OperationLedger, Presentation};
use super::resolution::{RouteDecision, RouteReason};
use super::{
    AcceptOutcome, AcceptanceLedger, AuthorizationError, AuthorizationPolicy, Command, Principal,
    ResourceRef, Verb,
};
use crate::work::contracts::{
    AuthenticatedPrincipal, COMMAND_SCHEMA_VERSION, Command as Envelope, Reason, WorkRef,
};

/// The envelope `kind` prefix for a webhook command (§3.2).
pub const SLASH_COMMAND_KIND_PREFIX: &str = "github.slash_command.";
/// The `operation_id` prefix for a webhook command: one id per delivery.
pub const WEBHOOK_OPERATION_PREFIX: &str = "ghop:v1:";
/// The reason code a `/fleet priority` envelope carries.
pub const PRIORITY_REASON_CODE: &str = "manual_exact_urgency";
/// The one argument `/fleet priority` takes.
pub const PRIORITY_ARGUMENT: &str = "value";

/// The envelope `kind` for a verb.
pub fn slash_command_kind(verb: Verb) -> String {
    format!("{SLASH_COMMAND_KIND_PREFIX}{}", verb.token())
}

/// Why a webhook command was not accepted. Every variant records
/// nothing in either ledger.
#[derive(Debug, Clone, PartialEq)]
pub enum WebhookAcceptError {
    /// DSP-01 refused the actor; the variant is the operator-log detail.
    Authorization(AuthorizationError),
    /// DSP-04 found no unique work for the command's resource.
    Unrouted(RouteReason),
    /// A verb that must be argument-free carried arguments, or
    /// `/fleet priority` did not carry exactly a non-empty `value`.
    InvalidArguments {
        /// What was wrong.
        detail: String,
    },
    /// The forwarder key does not name its source comment.
    MalformedKey,
    /// The scoped ledger refused the envelope.
    Ledger(AcceptError),
}

impl WebhookAcceptError {
    /// The stable wire code. Authorization failures share
    /// `AUTH_DENIED`; argument and key failures are schema errors.
    pub fn code(&self) -> &'static str {
        match self {
            WebhookAcceptError::Authorization(_) => "AUTH_DENIED",
            WebhookAcceptError::Unrouted(_) => "UNROUTED",
            WebhookAcceptError::InvalidArguments { .. } | WebhookAcceptError::MalformedKey => {
                "INVALID_SCHEMA"
            }
            WebhookAcceptError::Ledger(error) => error.code(),
        }
    }
}

impl fmt::Display for WebhookAcceptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WebhookAcceptError::Authorization(error) => write!(f, "not authorized: {error:?}"),
            WebhookAcceptError::Unrouted(reason) => write!(f, "no unique work: {reason:?}"),
            WebhookAcceptError::InvalidArguments { detail } => {
                write!(f, "invalid arguments: {detail}")
            }
            WebhookAcceptError::MalformedKey => {
                write!(f, "forwarder key does not name a source comment")
            }
            WebhookAcceptError::Ledger(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for WebhookAcceptError {}

/// What a webhook command produced.
#[derive(Debug, Clone, PartialEq)]
pub enum WebhookOutcome {
    /// An argument-free verb, accepted (or replayed) by the key-only ledger.
    KeyOnly(AcceptOutcome),
    /// `/fleet priority`, accepted or replayed by the scoped ledger.
    /// Boxed: a scoped receipt is several times larger than a key-only one.
    Operation(Box<Acceptance>),
}

/// The commenter as a scoped-ledger principal: the DSP-01 grants that
/// cover this resource's repository, projected to
/// `github.slash_command.<verb>` capabilities. An unauthenticated actor
/// has no principal.
pub fn projected_principal(
    policy: &AuthorizationPolicy,
    principal: &Principal,
    resource: &ResourceRef,
) -> Option<AuthenticatedPrincipal> {
    if !principal.authenticated {
        return None;
    }
    let mut capabilities: Vec<String> = policy
        .grants
        .iter()
        .filter(|grant| grant.principal == principal.login)
        .filter(|grant| {
            grant
                .repos
                .iter()
                .any(|repo| repo == "*" || repo == &resource.repo)
        })
        .flat_map(|grant| grant.verbs.iter().map(|verb| slash_command_kind(*verb)))
        .collect();
    capabilities.sort();
    capabilities.dedup();
    Some(AuthenticatedPrincipal {
        principal_ref: format!("github:user:{}", principal.login),
        capabilities,
    })
}

/// The source comment id named by a forwarder key
/// (`ghcmd:v1:<repo>#<n>:comment:<id>:<verb>`).
fn comment_id(idempotency_key: &str) -> Option<&str> {
    let (_, rest) = idempotency_key.split_once(":comment:")?;
    let (id, _verb) = rest.split_once(':')?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then_some(id)
}

/// Build the sealed `fleet.command/v1` envelope for a `/fleet
/// priority` webhook command whose route resolved to `target`.
pub fn priority_envelope(
    command: &Command,
    target: &WorkRef,
) -> Result<Envelope, WebhookAcceptError> {
    check_priority_arguments(command)?;
    let comment = comment_id(&command.idempotency_key).ok_or(WebhookAcceptError::MalformedKey)?;
    let source_event_ref = format!("github:comment:{comment}");
    let mut envelope = Envelope {
        schema_version: COMMAND_SCHEMA_VERSION.to_string(),
        operation_id: format!("{WEBHOOK_OPERATION_PREFIX}{}", command.delivery_id),
        idempotency_key: command.idempotency_key.clone(),
        request_digest: String::new(),
        work: target.clone(),
        kind: slash_command_kind(command.verb),
        arguments: serde_json::to_value(&command.arguments)
            .expect("string map serialization is infallible"),
        actor_ref: format!("github:user:{}", command.principal.login),
        source_ref: format!("github:{}", command.resource.repo),
        source_event_ref: Some(source_event_ref.clone()),
        delivery_id: Some(command.delivery_id.clone()),
        source_revision: None,
        session_ref: None,
        expected_work_version: None,
        lease_generation: None,
        observed_snapshot_ref: None,
        owner_policy_ref: None,
        reason: Reason {
            code: PRIORITY_REASON_CODE.to_string(),
            evidence_refs: vec![source_event_ref],
            confidence: None,
        },
        dry_run: false,
    };
    envelope.request_digest = envelope
        .compute_request_digest()
        .map_err(|error| WebhookAcceptError::Ledger(AcceptError::Contract(error)))?;
    Ok(envelope)
}

fn check_priority_arguments(command: &Command) -> Result<(), WebhookAcceptError> {
    let value = command.arguments.get(PRIORITY_ARGUMENT);
    if command.arguments.len() != 1 || value.is_none_or(|value| value.is_empty()) {
        return Err(WebhookAcceptError::InvalidArguments {
            detail: format!("/fleet priority takes exactly one non-empty `{PRIORITY_ARGUMENT}`"),
        });
    }
    Ok(())
}

/// Both webhook ledgers, with the routing rule between them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WebhookLedgers {
    /// The DSP-01 key-only ledger for argument-free verbs.
    pub key_only: AcceptanceLedger,
    /// The REL-03 scoped ledger for `/fleet priority`.
    pub operations: OperationLedger,
}

impl WebhookLedgers {
    /// Empty ledgers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Authorize, route and accept one webhook command. `route` is
    /// DSP-04's decision for the command's resource; `now` is the
    /// authority clock, stored only on a first scoped acceptance.
    pub fn accept(
        &mut self,
        policy: &AuthorizationPolicy,
        command: &Command,
        route: &RouteDecision,
        now: &str,
    ) -> Result<WebhookOutcome, WebhookAcceptError> {
        policy
            .authorize(&command.principal, command.verb, &command.resource)
            .map_err(WebhookAcceptError::Authorization)?;

        if command.verb != Verb::Priority {
            if !command.arguments.is_empty() {
                return Err(WebhookAcceptError::InvalidArguments {
                    detail: format!("/fleet {} takes no arguments", command.verb.token()),
                });
            }
            return self
                .key_only
                .accept(policy, command)
                .map(WebhookOutcome::KeyOnly)
                .map_err(WebhookAcceptError::Authorization);
        }

        let target = route
            .target
            .as_ref()
            .ok_or(WebhookAcceptError::Unrouted(route.reason))?;
        let envelope = priority_envelope(command, target)?;
        let principal = projected_principal(policy, &command.principal, &command.resource);
        self.operations
            .accept(Presentation {
                command: &envelope,
                principal: principal.as_ref(),
                required_capability: &envelope.kind,
                source: KeySource::WebhookForwarder,
                now,
            })
            .map(|acceptance| WebhookOutcome::Operation(Box::new(acceptance)))
            .map_err(WebhookAcceptError::Ledger)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::super::Grant;
    use super::super::idempotency::WARNING_OPERATION_ID_SUPERSEDED;
    use super::super::resolution::RouteAction;
    use super::*;

    const NOW: &str = "2026-12-09T22:30:00Z";
    const REPO: &str = "developing-today/code";

    fn policy() -> AuthorizationPolicy {
        AuthorizationPolicy {
            grants: vec![
                Grant {
                    principal: "dezren39".to_string(),
                    verbs: vec![Verb::Priority, Verb::Park, Verb::Status],
                    repos: vec![REPO.to_string()],
                },
                Grant {
                    principal: "joyce".to_string(),
                    verbs: vec![Verb::Priority, Verb::Status],
                    repos: vec!["*".to_string()],
                },
                Grant {
                    principal: "kim".to_string(),
                    verbs: vec![Verb::Status],
                    repos: vec![REPO.to_string()],
                },
            ],
        }
    }

    fn key(comment: u64, verb: Verb) -> String {
        format!("ghcmd:v1:{REPO}#754:comment:{comment}:{}", verb.token())
    }

    fn command(
        login: &str,
        verb: Verb,
        comment: u64,
        delivery: &str,
        args: &[(&str, &str)],
    ) -> Command {
        Command {
            idempotency_key: key(comment, verb),
            principal: Principal::authenticated(login),
            verb,
            resource: ResourceRef::parse(&format!("{REPO}#754")).unwrap(),
            delivery_id: delivery.to_string(),
            arguments: args
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect::<BTreeMap<_, _>>(),
        }
    }

    fn priority(login: &str, comment: u64, delivery: &str, value: &str) -> Command {
        command(
            login,
            Verb::Priority,
            comment,
            delivery,
            &[(PRIORITY_ARGUMENT, value)],
        )
    }

    fn routed() -> RouteDecision {
        RouteDecision {
            target: Some(WorkRef::new("fleet-local", "842").unwrap()),
            task_id: Some(27000),
            session_ref: None,
            action: RouteAction::Inspect,
            reason: RouteReason::StatusRequested,
            candidate_refs: vec!["github:developing-today/code#754".to_string()],
            blocker_ids: Vec::new(),
            priority_write: None,
        }
    }

    fn unrouted(reason: RouteReason) -> RouteDecision {
        RouteDecision {
            target: None,
            task_id: None,
            action: RouteAction::Blocked,
            reason,
            candidate_refs: Vec::new(),
            ..routed()
        }
    }

    fn scoped(outcome: Result<WebhookOutcome, WebhookAcceptError>) -> Acceptance {
        match outcome {
            Ok(WebhookOutcome::Operation(acceptance)) => *acceptance,
            other => panic!("expected a scoped outcome, got {other:?}"),
        }
    }

    fn first(
        outcome: Result<WebhookOutcome, WebhookAcceptError>,
    ) -> super::super::idempotency::StoredReceipt {
        match scoped(outcome) {
            Acceptance::Accepted { receipt } => receipt,
            other => panic!("expected a first scoped acceptance, got {other:?}"),
        }
    }

    /// Oracle: the decision table — the envelope's work pair is the
    /// route target, its kind and reason are fixed, the operation id is
    /// per delivery, and the principal is the commenter, not the actor
    /// field.
    #[test]
    fn pmo_rel_webhook_priority_envelope_follows_the_mapping() {
        let target = WorkRef::new("fleet-local", "842").unwrap();
        let envelope =
            priority_envelope(&priority("dezren39", 92001, "d-1", "high"), &target).unwrap();
        assert_eq!(envelope.work, target);
        assert_eq!(envelope.kind, "github.slash_command.priority");
        assert_eq!(envelope.operation_id, "ghop:v1:d-1");
        assert_eq!(envelope.arguments, serde_json::json!({ "value": "high" }));
        assert_eq!(envelope.source_ref, "github:developing-today/code");
        assert_eq!(
            envelope.source_event_ref.as_deref(),
            Some("github:comment:92001")
        );
        assert_eq!(envelope.reason.code, "manual_exact_urgency");
        assert_eq!(envelope.reason.evidence_refs, vec!["github:comment:92001"]);
        assert!(!envelope.dry_run);
        envelope.validate().unwrap();
        envelope.verify_request_digest().unwrap();

        let resource = ResourceRef::parse(&format!("{REPO}#754")).unwrap();
        let joyce =
            projected_principal(&policy(), &Principal::authenticated("joyce"), &resource).unwrap();
        assert_eq!(joyce.principal_ref, "github:user:joyce");
        assert_eq!(
            joyce.capabilities,
            vec![
                "github.slash_command.priority",
                "github.slash_command.status"
            ]
        );
        let other = ResourceRef::parse("developing-today/other#1").unwrap();
        let drew =
            projected_principal(&policy(), &Principal::authenticated("dezren39"), &other).unwrap();
        assert!(drew.capabilities.is_empty());
        assert!(
            projected_principal(&policy(), &Principal::unauthenticated("joyce"), &resource)
                .is_none()
        );
    }

    #[test]
    fn pmo_rel_webhook_priority_accepts_once_and_redelivery_replays() {
        let mut ledgers = WebhookLedgers::new();
        let receipt = first(ledgers.accept(
            &policy(),
            &priority("dezren39", 92001, "d-1", "high"),
            &routed(),
            NOW,
        ));
        assert_eq!(receipt.identity.operation_id, "ghop:v1:d-1");
        assert_eq!(receipt.identity.scope.principal_ref, "github:user:dezren39");
        assert_eq!(receipt.identity.scope.authority_id, "fleet-local");

        // GitHub redelivers the same GUID: a plain replay.
        match scoped(ledgers.accept(
            &policy(),
            &priority("dezren39", 92001, "d-1", "high"),
            &routed(),
            NOW,
        )) {
            Acceptance::Replayed {
                receipt: again,
                warnings,
            } => {
                assert_eq!(again.identity.to_bytes(), receipt.identity.to_bytes());
                assert!(warnings.is_empty());
            }
            other => panic!("expected replay, got {other:?}"),
        }

        // A new delivery of the same comment: the stored id comes back.
        match scoped(ledgers.accept(
            &policy(),
            &priority("dezren39", 92001, "d-2", "high"),
            &routed(),
            NOW,
        )) {
            Acceptance::Replayed {
                receipt: again,
                warnings,
            } => {
                assert_eq!(again.identity.operation_id, "ghop:v1:d-1");
                assert_eq!(warnings, vec![WARNING_OPERATION_ID_SUPERSEDED.to_string()]);
            }
            other => panic!("expected replay, got {other:?}"),
        }
        assert_eq!(ledgers.operations.len(), 1);
        assert_eq!(ledgers.operations.handed_off().len(), 1);
        assert!(ledgers.key_only.effects().is_empty());
    }

    #[test]
    fn pmo_rel_webhook_edited_priority_conflicts() {
        let mut ledgers = WebhookLedgers::new();
        first(ledgers.accept(
            &policy(),
            &priority("dezren39", 92001, "d-1", "high"),
            &routed(),
            NOW,
        ));
        let before = ledgers.clone();
        let error = ledgers
            .accept(
                &policy(),
                &priority("dezren39", 92001, "d-2", "low"),
                &routed(),
                NOW,
            )
            .unwrap_err();
        assert_eq!(error.code(), "IDEMPOTENCY_KEY_REUSED");
        assert_eq!(ledgers, before);
    }

    /// Two commenters can never share a delivery, so the same key under
    /// two principals is two operations and never `OPERATION_ID_REUSED`.
    #[test]
    fn pmo_rel_webhook_scope_is_per_commenter() {
        let mut ledgers = WebhookLedgers::new();
        let a = first(ledgers.accept(
            &policy(),
            &priority("dezren39", 92001, "d-1", "high"),
            &routed(),
            NOW,
        ));
        let b = first(ledgers.accept(
            &policy(),
            &priority("joyce", 92001, "d-2", "low"),
            &routed(),
            NOW,
        ));
        assert_ne!(a.identity.scope, b.identity.scope);
        assert_ne!(a.identity.operation_id, b.identity.operation_id);
        assert_eq!(ledgers.operations.len(), 2);
    }

    #[test]
    fn pmo_rel_webhook_refusals_record_nothing() {
        let mut ledgers = WebhookLedgers::new();
        let empty = WebhookLedgers::new();
        let cases: Vec<(Command, RouteDecision, WebhookAcceptError)> = vec![
            (
                priority("mallory", 1, "d-1", "high"),
                routed(),
                WebhookAcceptError::Authorization(AuthorizationError::NoGrant),
            ),
            (
                priority("kim", 2, "d-2", "high"),
                routed(),
                WebhookAcceptError::Authorization(AuthorizationError::VerbDenied),
            ),
            (
                {
                    let mut anon = priority("dezren39", 3, "d-3", "high");
                    anon.principal = Principal::unauthenticated("dezren39");
                    anon
                },
                // An unauthenticated actor never learns the route.
                unrouted(RouteReason::NotFound),
                WebhookAcceptError::Authorization(AuthorizationError::Unauthenticated),
            ),
            (
                priority("dezren39", 4, "d-4", "high"),
                unrouted(RouteReason::AmbiguousTarget),
                WebhookAcceptError::Unrouted(RouteReason::AmbiguousTarget),
            ),
            (
                command("dezren39", Verb::Priority, 5, "d-5", &[]),
                routed(),
                WebhookAcceptError::InvalidArguments {
                    detail: "/fleet priority takes exactly one non-empty `value`".to_string(),
                },
            ),
            (
                priority("dezren39", 6, "d-6", ""),
                routed(),
                WebhookAcceptError::InvalidArguments {
                    detail: "/fleet priority takes exactly one non-empty `value`".to_string(),
                },
            ),
            (
                command("dezren39", Verb::Park, 7, "d-7", &[("until", "friday")]),
                routed(),
                WebhookAcceptError::InvalidArguments {
                    detail: "/fleet park takes no arguments".to_string(),
                },
            ),
        ];
        for (command, route, expected) in cases {
            assert_eq!(
                ledgers.accept(&policy(), &command, &route, NOW),
                Err(expected)
            );
            assert_eq!(ledgers, empty);
        }

        let mut bad_key = priority("dezren39", 8, "d-8", "high");
        bad_key.idempotency_key = "ghcmd:v1:developing-today/code#754:priority".to_string();
        let error = ledgers
            .accept(&policy(), &bad_key, &routed(), NOW)
            .unwrap_err();
        assert_eq!(error, WebhookAcceptError::MalformedKey);
        assert_eq!(error.code(), "INVALID_SCHEMA");
        assert_eq!(ledgers, empty);
    }

    /// Argument-free verbs keep the DSP-01 key-only ledger (§3.2
    /// staged step) and never touch the scoped one.
    #[test]
    fn pmo_rel_webhook_argument_free_verbs_stay_key_only() {
        let mut ledgers = WebhookLedgers::new();
        let park = command("dezren39", Verb::Park, 92002, "d-1", &[]);
        match ledgers.accept(&policy(), &park, &unrouted(RouteReason::NotFound), NOW) {
            Ok(WebhookOutcome::KeyOnly(outcome)) => {
                assert!(!outcome.duplicate);
                assert_eq!(outcome.receipt.verb, Verb::Park);
            }
            other => panic!("expected key-only acceptance, got {other:?}"),
        }
        let again = command("dezren39", Verb::Park, 92002, "d-2", &[]);
        match ledgers.accept(&policy(), &again, &routed(), NOW) {
            Ok(WebhookOutcome::KeyOnly(outcome)) => assert!(outcome.duplicate),
            other => panic!("expected key-only replay, got {other:?}"),
        }
        assert_eq!(ledgers.key_only.effects().len(), 1);
        assert!(ledgers.operations.is_empty());
    }
}
