//! Refusals: stable codes and feature names (design §3.2, §6).
//!
//! A refusal's grantee-visible body depends only on its code and
//! feature name — never on a column name, a value, or on whether a
//! column was withheld or simply absent. That is what makes an
//! undeclared column and a withheld column produce byte-identical
//! error bodies (§6.2), which the §10 model tests assert.

use std::fmt;

use serde::{Deserialize, Serialize};

/// The stable error code (design §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RefusalCode {
    /// The query shape is outside the §3.1 supported set. Shown as it
    /// is: it depends only on the query text.
    QueryShapeRefused,
    /// The requested limit exceeds the collection's declared cap.
    /// Refused, never clamped (§3.2, §6.2).
    LimitExceeded,
    /// The collapsed outcome for anything that depends on the data or
    /// the grant: unknown relation, unlisted relation (§6.2).
    NotAvailable,
}

impl RefusalCode {
    /// The stable wire name of the code.
    pub const fn name(self) -> &'static str {
        match self {
            Self::QueryShapeRefused => "query_shape_refused",
            Self::LimitExceeded => "limit_exceeded",
            Self::NotAvailable => "not_available",
        }
    }

    /// Whether this code represents a query-shape refusal rather than a
    /// limit cap or collapsed availability outcome.
    pub const fn is_shape_error(self) -> bool {
        matches!(self, Self::QueryShapeRefused)
    }
}

/// A refused query shape, named by its stable feature name (§3.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Feature {
    /// Joins and PostgREST embeds.
    JoinUnsupported,
    /// OR, NOT, or nested boolean trees.
    BooleanUnsupported,
    /// `like`, `ilike`, `match`, and the full-text operators.
    TextPatternUnsupported,
    /// Offset or page-number pagination.
    OffsetUnsupported,
    /// Exact or planned counts.
    CountUnsupported,
    /// RPC (`/rpc/*`).
    RpcUnsupported,
    /// Writes (`POST`, `PATCH`, `PUT`, `DELETE`, upsert).
    WriteUnsupported,
    /// Schema or OpenAPI discovery (`GET /`).
    DiscoveryUnsupported,
    /// Ordering, filtering, or projecting on an undeclared column —
    /// the same name for a withheld column (§6.1).
    FieldUnsupported,
    /// Raw SQL, or any `/query` endpoint.
    SqlUnsupported,
    /// A limit above the declared cap.
    LimitExceeded,
}

impl Feature {
    /// The stable feature name as it appears in the error (§3.2).
    pub const fn name(self) -> &'static str {
        match self {
            Self::JoinUnsupported => "join_unsupported",
            Self::BooleanUnsupported => "boolean_unsupported",
            Self::TextPatternUnsupported => "text_pattern_unsupported",
            Self::OffsetUnsupported => "offset_unsupported",
            Self::CountUnsupported => "count_unsupported",
            Self::RpcUnsupported => "rpc_unsupported",
            Self::WriteUnsupported => "write_unsupported",
            Self::DiscoveryUnsupported => "discovery_unsupported",
            Self::FieldUnsupported => "field_unsupported",
            Self::SqlUnsupported => "sql_unsupported",
            Self::LimitExceeded => "limit_exceeded",
        }
    }
}

/// A query refused before any network call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusal {
    /// The stable error code.
    pub code: RefusalCode,
    /// The refused feature, when the code carries one. `not_available`
    /// carries none: naming a feature would distinguish outcomes the
    /// collapse rule merges.
    pub feature: Option<Feature>,
}

impl Refusal {
    /// A `query_shape_refused` refusal naming `feature`.
    pub const fn shape(feature: Feature) -> Self {
        Self {
            code: RefusalCode::QueryShapeRefused,
            feature: Some(feature),
        }
    }

    /// The `limit_exceeded` refusal (§3.2, §6.2).
    pub const fn limit_exceeded() -> Self {
        Self {
            code: RefusalCode::LimitExceeded,
            feature: Some(Feature::LimitExceeded),
        }
    }

    /// The collapsed `not_available` refusal.
    pub const fn not_available() -> Self {
        Self {
            code: RefusalCode::NotAvailable,
            feature: None,
        }
    }

    /// Whether this refusal is the collapsed `not_available` outcome
    /// (carrying no feature name so withheld and absent targets stay
    /// indistinguishable).
    pub const fn is_collapsed(&self) -> bool {
        matches!(self.code, RefusalCode::NotAvailable) && self.feature.is_none()
    }

    /// The stable grantee-visible error body. It is a function of the
    /// code and feature name only, so two refusals with the same code
    /// and feature are byte-identical no matter what the query named.
    pub fn body(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.feature {
            Some(feature) => write!(
                f,
                "{{\"code\":\"{}\",\"feature\":\"{}\"}}",
                self.code.name(),
                feature.name()
            ),
            None => write!(f, "{{\"code\":\"{}\"}}", self.code.name()),
        }
    }
}

impl std::error::Error for Refusal {}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn display_and_body_are_byte_identical_across_all_refusals() {
        let features = [
            Feature::JoinUnsupported,
            Feature::BooleanUnsupported,
            Feature::TextPatternUnsupported,
            Feature::OffsetUnsupported,
            Feature::CountUnsupported,
            Feature::RpcUnsupported,
            Feature::WriteUnsupported,
            Feature::DiscoveryUnsupported,
            Feature::FieldUnsupported,
            Feature::SqlUnsupported,
            Feature::LimitExceeded,
        ];
        for feature in features {
            let refusal = Refusal::shape(feature);
            let expected = format!(
                "{{\"code\":\"query_shape_refused\",\"feature\":\"{}\"}}",
                feature.name()
            );
            assert_eq!(refusal.body(), expected);
            assert_eq!(format!("{refusal}"), expected);
            assert!(refusal.code.is_shape_error());
            assert!(!refusal.is_collapsed());
        }

        let limit = Refusal::limit_exceeded();
        assert_eq!(
            limit.body(),
            r#"{"code":"limit_exceeded","feature":"limit_exceeded"}"#
        );
        assert_eq!(format!("{limit}"), limit.body());
        assert!(!limit.code.is_shape_error());
        assert!(!limit.is_collapsed());

        let collapsed = Refusal::not_available();
        assert_eq!(collapsed.body(), r#"{"code":"not_available"}"#);
        assert_eq!(format!("{collapsed}"), collapsed.body());
        assert!(!collapsed.code.is_shape_error());
        assert!(collapsed.is_collapsed());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn refusal_roundtrips_canonical_and_rejects_unknown_fields() {
        let canonical = Refusal::not_available();
        let mut val = serde_json::to_value(&canonical).unwrap();
        let roundtrip: Refusal = serde_json::from_value(val.clone()).unwrap();
        assert_eq!(roundtrip, canonical);

        val.as_object_mut()
            .unwrap()
            .insert("detail".to_string(), serde_json::json!("leaked_relation"));
        let err = serde_json::from_value::<Refusal>(val).unwrap_err();
        assert!(
            err.to_string().contains("unknown field"),
            "unexpected error: {err}"
        );
    }
}
