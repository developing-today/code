//! The `cap_state` bootstrap event (`IDEA-0580`, Track D §3.5, #21539).
//!
//! After a world program's `init(seed)` and before any participant input, the
//! host delivers one deterministic event under the reserved participant `0`
//! that tells the program what it was granted. Its JSON shape is:
//!
//! ```json
//! {"agreement_hash":"4d81…","granted":{"http.fetch":{"allow":["api.weather.gov:443"]}},
//!  "kind":"cap_state","optional":{"forecast-cache":{"granted":false,"reason":"not_offered_by_host"}},"version":1}
//! ```
//!
//! - `granted` maps every granted capability (required and granted optional
//!   clauses alike) to its narrowed parameters.
//! - `optional` maps every optional clause id to whether it was granted, and,
//!   when it was not, the first machine-readable [`ShortfallReason`] found and
//!   the manifest's degrade note.
//!
//! Programs read it with `RocCap.cap_state` and branch on
//! `RocCap.optional_granted`, so an absent optional capability is skipped
//! cleanly: `wants` never asks for it, and no `cap_denied` result is produced.
//! Because the event is recorded like any other input, replay sees the same
//! grants.
//!
//! The text is canonical: object keys are sorted and there is no whitespace,
//! so equal outcomes produce byte-equal events on every host.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize, de::Error as _};

use crate::cap_expr::{EvalOutcome, ParamVal, ShortfallNode, ShortfallReason};

/// The event's `kind` field.
pub const CAP_STATE_KIND: &str = "cap_state";

/// The event's `version` field.
pub const CAP_STATE_VERSION: u32 = 1;

/// The reserved host participant the event is delivered under.
pub const CAP_STATE_PARTICIPANT: u64 = 0;

/// Resolution of one optional clause as the program sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapStateOptional {
    /// Whether the clause was granted.
    pub granted: bool,
    /// First machine-readable reason the clause was not granted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<ShortfallReason>,
    /// The manifest's note on how the program degrades without the clause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub degrade_note: Option<String>,
}

/// The `cap_state` bootstrap event.
///
/// Fields are declared in alphabetical order so the serialized text is
/// canonical without relying on map ordering features.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapStateEvent {
    /// Lowercase hex agreement digest of the evaluation.
    pub agreement_hash: String,
    /// Every granted capability with its narrowed parameters.
    pub granted: BTreeMap<String, BTreeMap<String, ParamVal>>,
    /// Always [`CAP_STATE_KIND`].
    pub kind: String,
    /// Every optional clause id with its resolution.
    pub optional: BTreeMap<String, CapStateOptional>,
    /// Always [`CAP_STATE_VERSION`].
    pub version: u32,
}

/// Why an event text could not be read back.
#[derive(Debug)]
pub enum CapStateError {
    /// The text is not a well-formed event.
    Json(serde_json::Error),
    /// `kind` is not [`CAP_STATE_KIND`].
    WrongKind(String),
    /// `version` is not [`CAP_STATE_VERSION`].
    UnsupportedVersion(u32),
}

impl std::fmt::Display for CapStateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Json(err) => write!(f, "malformed cap_state event: {err}"),
            Self::WrongKind(kind) => write!(f, "expected a cap_state event, found kind `{kind}`"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported cap_state version {version}")
            }
        }
    }
}

impl std::error::Error for CapStateError {}

impl CapStateEvent {
    /// Build the event for a satisfied evaluation. An unsatisfied evaluation
    /// never starts the program, so it has no event.
    #[must_use]
    pub fn from_outcome(outcome: &EvalOutcome) -> Option<Self> {
        let EvalOutcome::Satisfied {
            granted,
            optional_status,
            ..
        } = outcome
        else {
            return None;
        };
        let agreement_hash = outcome.agreement_digest_hex()?;
        let granted = granted
            .iter()
            .map(|(cap, grant)| (cap.clone(), grant.params.clone()))
            .collect();
        let optional = optional_status
            .iter()
            .map(|resolution| {
                let reason = if resolution.granted {
                    None
                } else {
                    resolution.shortfall.as_ref().and_then(first_reason)
                };
                let degrade_note = if resolution.granted {
                    None
                } else {
                    resolution.degrade_note.clone()
                };
                (
                    resolution.id.clone(),
                    CapStateOptional {
                        granted: resolution.granted,
                        reason,
                        degrade_note,
                    },
                )
            })
            .collect();
        Some(Self {
            agreement_hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        })
    }

    /// Canonical event text.
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    /// Read an event text back, refusing other kinds and versions.
    pub fn from_json(text: &str) -> Result<Self, CapStateError> {
        let event: Self = serde_json::from_str(text).map_err(CapStateError::Json)?;
        if event.kind != CAP_STATE_KIND {
            return Err(CapStateError::WrongKind(event.kind));
        }
        if event.version != CAP_STATE_VERSION {
            return Err(CapStateError::UnsupportedVersion(event.version));
        }
        if event.agreement_hash.trim().is_empty() {
            return Err(CapStateError::Json(serde_json::Error::custom(
                "cap_state agreement_hash must be non-empty",
            )));
        }
        if event.granted.keys().any(|cap| cap.trim().is_empty()) {
            return Err(CapStateError::Json(serde_json::Error::custom(
                "cap_state granted capability names must be non-empty",
            )));
        }
        for (clause_id, opt) in &event.optional {
            if clause_id.trim().is_empty() {
                return Err(CapStateError::Json(serde_json::Error::custom(
                    "cap_state optional clause ids must be non-empty",
                )));
            }
            if opt.granted && (opt.reason.is_some() || opt.degrade_note.is_some()) {
                return Err(CapStateError::Json(serde_json::Error::custom(
                    "cap_state granted optional clause must not carry reason or degrade_note",
                )));
            }
        }
        Ok(event)
    }

    /// Whether `cap` was granted.
    #[must_use]
    pub fn cap_granted(&self, cap: &str) -> bool {
        self.granted.contains_key(cap)
    }

    /// Whether optional clause `id` was granted; unknown ids are not.
    #[must_use]
    pub fn optional_granted(&self, id: &str) -> bool {
        self.optional.get(id).is_some_and(|opt| opt.granted)
    }

    /// Number of granted capabilities in this bootstrap state.
    #[must_use]
    pub fn granted_count(&self) -> usize {
        self.granted.len()
    }

    /// Number of optional clauses recorded in this bootstrap state.
    #[must_use]
    pub fn optional_count(&self) -> usize {
        self.optional.len()
    }

    /// Narrowed parameters for a granted capability, if granted.
    #[must_use]
    pub fn granted_params(&self, cap: &str) -> Option<&BTreeMap<String, ParamVal>> {
        self.granted.get(cap)
    }

    /// Machine-readable shortfall reason for an ungranted optional clause.
    #[must_use]
    pub fn optional_reason(&self, id: &str) -> Option<ShortfallReason> {
        self.optional.get(id).and_then(|opt| opt.reason)
    }

    /// Manifest degrade note for an ungranted optional clause, if present.
    #[must_use]
    pub fn optional_degrade_note(&self, id: &str) -> Option<&str> {
        self.optional
            .get(id)
            .and_then(|opt| opt.degrade_note.as_deref())
    }
}

/// The first reason in a shortfall tree, depth first in AST order.
#[must_use]
pub fn first_reason(node: &ShortfallNode) -> Option<ShortfallReason> {
    match node {
        ShortfallNode::Atom { reason, .. } => Some(*reason),
        ShortfallNode::AllOfFailed { children } => children.iter().find_map(first_reason),
        ShortfallNode::AnyOfNoneMatched { attempted }
        | ShortfallNode::PreferNoneMatched { attempted } => attempted.iter().find_map(first_reason),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::cap_expr::{
        CapExpr, CapOfferSet, CapRequirementsDoc, EvalContext, OptionalClause,
        evaluate_requirements, parse_requirements_toml,
    };
    use crate::world_caps::PROVIDER_REGISTRY;

    fn evaluate(
        doc: &CapRequirementsDoc,
        host: &CapOfferSet,
        denied: &BTreeSet<String>,
    ) -> EvalOutcome {
        let ctx = EvalContext {
            registry: &PROVIDER_REGISTRY,
            host_ceiling: host,
            client_offers: host,
            user_denied: denied,
            release_digest: "sha256:cap-state-test",
        };
        evaluate_requirements(doc, &ctx)
    }

    fn fetch_with_optional_storage() -> CapRequirementsDoc {
        CapRequirementsDoc {
            schema_version: 1,
            required: CapExpr::atom("http.fetch"),
            optional: vec![OptionalClause {
                id: "forecast-cache".to_owned(),
                expr: CapExpr::atom("fs.sandbox.write"),
                degrade_note: Some("Forecasts are fetched live each session.".to_owned()),
            }],
        }
    }

    #[test]
    fn absent_optional_storage_is_reported_not_granted_with_its_reason() {
        let host = CapOfferSet::from_names(["http.fetch"]);
        let outcome = evaluate(&fetch_with_optional_storage(), &host, &BTreeSet::new());
        assert!(outcome.is_satisfied());
        let event = CapStateEvent::from_outcome(&outcome).unwrap();
        assert_eq!(event.kind, CAP_STATE_KIND);
        assert_eq!(event.version, CAP_STATE_VERSION);
        assert!(event.cap_granted("http.fetch"));
        assert!(!event.cap_granted("fs.sandbox.write"));
        assert!(!event.optional_granted("forecast-cache"));
        assert!(!event.optional_granted("no-such-clause"));
        let opt = &event.optional["forecast-cache"];
        assert_eq!(opt.reason, Some(ShortfallReason::NotOfferedByHost));
        assert_eq!(
            opt.degrade_note.as_deref(),
            Some("Forecasts are fetched live each session.")
        );
        assert_eq!(
            Some(event.agreement_hash.clone()),
            outcome.agreement_digest_hex()
        );
    }

    #[test]
    fn offered_optional_storage_is_granted_without_reason() {
        let host = CapOfferSet::from_names(["http.fetch", "fs.sandbox.write"]);
        let outcome = evaluate(&fetch_with_optional_storage(), &host, &BTreeSet::new());
        let event = CapStateEvent::from_outcome(&outcome).unwrap();
        assert!(event.optional_granted("forecast-cache"));
        assert!(event.cap_granted("fs.sandbox.write"));
        let opt = &event.optional["forecast-cache"];
        assert_eq!(opt.reason, None);
        assert_eq!(opt.degrade_note, None);
        assert!(!event.to_json().unwrap().contains("reason"));
    }

    #[test]
    fn user_denial_of_an_optional_clause_names_the_user() {
        let host = CapOfferSet::from_names(["http.fetch", "fs.sandbox.write"]);
        let denied = BTreeSet::from(["fs.sandbox.write".to_owned()]);
        let outcome = evaluate(&fetch_with_optional_storage(), &host, &denied);
        let event = CapStateEvent::from_outcome(&outcome).unwrap();
        assert!(!event.optional_granted("forecast-cache"));
        assert_eq!(
            event.optional["forecast-cache"].reason,
            Some(ShortfallReason::DeniedByUser)
        );
    }

    #[test]
    fn unsatisfied_outcome_has_no_event() {
        let host = CapOfferSet::new();
        let outcome = evaluate(&fetch_with_optional_storage(), &host, &BTreeSet::new());
        assert!(!outcome.is_satisfied());
        assert_eq!(CapStateEvent::from_outcome(&outcome), None);
    }

    #[test]
    fn event_text_is_canonical_and_round_trips() {
        let host = CapOfferSet::from_names(["http.fetch"]);
        let outcome = evaluate(&fetch_with_optional_storage(), &host, &BTreeSet::new());
        let event = CapStateEvent::from_outcome(&outcome).unwrap();
        let text = event.to_json().unwrap();
        assert_eq!(
            text,
            format!(
                "{{\"agreement_hash\":\"{}\",\"granted\":{{\"http.fetch\":{{}}}},\"kind\":\"cap_state\",\"optional\":{{\"forecast-cache\":{{\"granted\":false,\"reason\":\"not_offered_by_host\",\"degrade_note\":\"Forecasts are fetched live each session.\"}}}},\"version\":1}}",
                event.agreement_hash
            )
        );
        // Same inputs, same bytes.
        let again = CapStateEvent::from_outcome(&evaluate(
            &fetch_with_optional_storage(),
            &host,
            &BTreeSet::new(),
        ))
        .unwrap();
        assert_eq!(again.to_json().unwrap(), text);
        assert_eq!(CapStateEvent::from_json(&text).unwrap(), event);
    }

    #[test]
    fn test_reordered_event_text_keeps_canonical_bytes_and_optional_status() {
        let canonical = concat!(
            r#"{"agreement_hash":"fixture","granted":{"fs.sandbox.write":{},"http.fetch":{}},"#,
            r#""kind":"cap_state","optional":{"forecast-cache":{"granted":false,"#,
            r#""reason":"not_offered_by_host"},"local-cache":{"granted":true}},"version":1}"#
        );
        let reordered = r#"{
            "version": 1,
            "optional": {
                "local-cache": {"granted": true},
                "forecast-cache": {"reason": "not_offered_by_host", "granted": false}
            },
            "kind": "cap_state",
            "granted": {"http.fetch": {}, "fs.sandbox.write": {}},
            "agreement_hash": "fixture"
        }"#;
        let event = CapStateEvent::from_json(reordered).unwrap();
        assert_eq!(event, CapStateEvent::from_json(canonical).unwrap());
        assert_eq!(event.to_json().unwrap(), canonical);
        assert!(event.optional_granted("local-cache"));
        assert!(!event.optional_granted("forecast-cache"));
        assert!(!event.optional_granted("unknown-cache"));
    }

    #[test]
    fn from_json_refuses_other_kinds_and_versions() {
        let other = r#"{"agreement_hash":"","granted":{},"kind":"tick","optional":{},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(other),
            Err(CapStateError::WrongKind(_))
        ));
        let future =
            r#"{"agreement_hash":"","granted":{},"kind":"cap_state","optional":{},"version":2}"#;
        assert!(matches!(
            CapStateEvent::from_json(future),
            Err(CapStateError::UnsupportedVersion(2))
        ));
        assert!(matches!(
            CapStateEvent::from_json("{"),
            Err(CapStateError::Json(_))
        ));
    }

    #[test]
    fn manifest_toml_drives_the_event() {
        let doc = parse_requirements_toml(
            r#"
[capabilities.requirements]
schema_version = 1
required = { op = "all_of", items = [{ cap = "http.fetch" }] }

[[capabilities.requirements.optional]]
id = "forecast-cache"
expr = { cap = "fs.sandbox.write" }
"#,
        )
        .unwrap();
        let host = CapOfferSet::from_names(["http.fetch"]);
        let event = CapStateEvent::from_outcome(&evaluate(&doc, &host, &BTreeSet::new())).unwrap();
        assert!(event.cap_granted("http.fetch"));
        assert!(!event.optional_granted("forecast-cache"));
    }

    #[test]
    fn first_reason_walks_depth_first() {
        let leaf = |reason| ShortfallNode::Atom {
            cap: String::new(),
            param: None,
            reason,
            detail: String::new(),
        };
        let tree = ShortfallNode::AllOfFailed {
            children: vec![
                ShortfallNode::PreferNoneMatched { attempted: vec![] },
                ShortfallNode::AnyOfNoneMatched {
                    attempted: vec![leaf(ShortfallReason::DeniedByUser)],
                },
                leaf(ShortfallReason::UnknownCapability),
            ],
        };
        assert_eq!(first_reason(&tree), Some(ShortfallReason::DeniedByUser));
        assert_eq!(
            first_reason(&ShortfallNode::AllOfFailed { children: vec![] }),
            None
        );
    }

    #[test]
    fn from_json_rejects_unknown_fields_in_event_and_optional() {
        let extra_root = r#"{"agreement_hash":"fixture","extra":true,"granted":{},"kind":"cap_state","optional":{},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(extra_root),
            Err(CapStateError::Json(_))
        ));
        let extra_opt = r#"{"agreement_hash":"fixture","granted":{},"kind":"cap_state","optional":{"cache":{"granted":true,"smuggled":1}},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(extra_opt),
            Err(CapStateError::Json(_))
        ));
    }

    #[test]
    fn from_json_rejects_blank_identifiers_and_contradictory_granted_optional() {
        let blank_hash =
            r#"{"agreement_hash":"   ","granted":{},"kind":"cap_state","optional":{},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(blank_hash),
            Err(CapStateError::Json(_))
        ));
        let blank_cap = r#"{"agreement_hash":"fixture","granted":{" ": {}},"kind":"cap_state","optional":{},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(blank_cap),
            Err(CapStateError::Json(_))
        ));
        let blank_opt = r#"{"agreement_hash":"fixture","granted":{},"kind":"cap_state","optional":{"": {"granted":true}},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(blank_opt),
            Err(CapStateError::Json(_))
        ));
        let contradictory_reason = r#"{"agreement_hash":"fixture","granted":{},"kind":"cap_state","optional":{"cache":{"granted":true,"reason":"not_offered_by_host"}},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(contradictory_reason),
            Err(CapStateError::Json(_))
        ));
        let contradictory_note = r#"{"agreement_hash":"fixture","granted":{},"kind":"cap_state","optional":{"cache":{"granted":true,"degrade_note":"offline"}},"version":1}"#;
        assert!(matches!(
            CapStateEvent::from_json(contradictory_note),
            Err(CapStateError::Json(_))
        ));
    }

    #[test]
    fn cap_state_query_helpers_inspect_grants_and_optional_degradation() {
        let mut granted = BTreeMap::new();
        let mut params = BTreeMap::new();
        params.insert("max_keys".to_owned(), ParamVal::Int(16));
        granted.insert("kv.set".to_owned(), params);

        let mut optional = BTreeMap::new();
        optional.insert(
            "cache".to_owned(),
            CapStateOptional {
                granted: false,
                reason: Some(ShortfallReason::NotOfferedByHost),
                degrade_note: Some("runs without local cache".to_owned()),
            },
        );
        optional.insert(
            "audio".to_owned(),
            CapStateOptional {
                granted: true,
                reason: None,
                degrade_note: None,
            },
        );

        let event = CapStateEvent {
            agreement_hash: "abcd".to_owned(),
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };

        assert_eq!(event.granted_count(), 1);
        assert_eq!(event.optional_count(), 2);
        assert_eq!(
            event
                .granted_params("kv.set")
                .and_then(|p| p.get("max_keys")),
            Some(&ParamVal::Int(16))
        );
        assert!(event.granted_params("chat.say").is_none());
        assert_eq!(
            event.optional_reason("cache"),
            Some(ShortfallReason::NotOfferedByHost)
        );
        assert_eq!(
            event.optional_degrade_note("cache"),
            Some("runs without local cache")
        );
        assert_eq!(event.optional_reason("audio"), None);
        assert_eq!(event.optional_degrade_note("audio"), None);
        assert_eq!(event.optional_reason("missing"), None);
    }
}
