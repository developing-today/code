//! RFC 9457 Problem Details for HTTP APIs.
//!
//! Slice 1 of #21544: a reusable [`Problem`] type for the `/api/*` and
//! `/v1/*` surfaces of `id-web`, serializing to
//! `application/problem+json` with the standard members defined by
//! RFC 9457 §3.1 (`type`, `title`, `status`, `detail`, `instance`)
//! plus flattened extension members (§3.2). Handlers return a
//! `Problem` anywhere an `axum` response is expected; the remaining
//! #21544 work (cursor pagination, `Idempotency-Key`, `Accept`
//! negotiation, rollout to every route) builds on this type.

use std::collections::BTreeMap;

use axum::{
    Json,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Serialize;
use serde_json::Value;

/// The media type RFC 9457 §3 assigns to problem details payloads.
pub const PROBLEM_CONTENT_TYPE: &str = "application/problem+json";

/// The default problem type URI (RFC 9457 §4.2): `about:blank` means
/// the problem has no semantics beyond the HTTP status code itself,
/// and in that case the `title` is the status's reason phrase.
pub const ABOUT_BLANK: &str = "about:blank";

/// An RFC 9457 problem details object.
///
/// Serialized field order follows the RFC's presentation: `type`,
/// `title`, `status`, then the optional `detail` and `instance`
/// members (omitted when unset), then any extension members
/// flattened into the same object.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Problem {
    /// URI reference identifying the problem type.
    #[serde(rename = "type")]
    pub type_uri: String,
    /// Short, human-readable summary of the problem type.
    pub title: String,
    /// The HTTP status code generated for this occurrence.
    pub status: u16,
    /// Human-readable explanation specific to this occurrence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// URI reference identifying this specific occurrence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instance: Option<String>,
    /// Extension members (RFC 9457 §3.2), flattened into the object.
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

impl Problem {
    /// A problem of the given type with an explicit title.
    #[must_use]
    pub fn new(status: StatusCode, type_uri: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            type_uri: type_uri.into(),
            title: title.into(),
            status: status.as_u16(),
            detail: None,
            instance: None,
            extensions: BTreeMap::new(),
        }
    }

    /// An `about:blank` problem: the title is the status code's
    /// canonical reason phrase, as RFC 9457 §4.2 requires.
    #[must_use]
    pub fn about_blank(status: StatusCode) -> Self {
        let title = status.canonical_reason().unwrap_or("Unknown Error");
        Self::new(status, ABOUT_BLANK, title)
    }

    /// Sets the occurrence-specific `detail` member.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Sets the `instance` member identifying this occurrence.
    #[must_use]
    pub fn with_instance(mut self, instance: impl Into<String>) -> Self {
        self.instance = Some(instance.into());
        self
    }

    /// Adds one extension member (RFC 9457 §3.2). Names colliding
    /// with the five standard RFC 9457 §3.1 members (`type`, `title`,
    /// `status`, `detail`, `instance`) are ignored so `#[serde(flatten)]`
    /// can neither overwrite standard fields in `serde_json::Value` nor
    /// emit duplicate JSON keys on the wire.
    #[must_use]
    pub fn with_extension(mut self, name: impl Into<String>, value: Value) -> Self {
        let name = name.into();
        if !is_reserved_member(&name) {
            self.extensions.insert(name, value);
        }
        self
    }

    /// The HTTP status this problem responds with.
    #[must_use]
    pub fn status_code(&self) -> StatusCode {
        StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    }
}

fn is_reserved_member(name: &str) -> bool {
    matches!(name, "type" | "title" | "status" | "detail" | "instance")
}

impl IntoResponse for Problem {
    fn into_response(self) -> Response {
        let status = self.status_code();
        let mut response = (status, Json(self)).into_response();
        // `Json` labels the body `application/json`; RFC 9457 §3
        // requires the more specific problem media type so clients
        // can dispatch on it.
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            header::HeaderValue::from_static(PROBLEM_CONTENT_TYPE),
        );
        response
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    use serde_json::json;

    /// Oracle: RFC 9457 §3.1 — the standard members serialize under
    /// exactly these names, and absent optional members are omitted.
    #[test]
    fn serializes_standard_members_and_omits_absent_optional_members() {
        let problem = Problem::new(
            StatusCode::NOT_FOUND,
            "https://example.com/problems/file-not-found",
            "File not found",
        );
        let value = serde_json::to_value(&problem).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "https://example.com/problems/file-not-found",
                "title": "File not found",
                "status": 404,
            })
        );
    }

    /// Oracle: RFC 9457 §4.2 — for `about:blank`, the title is the
    /// HTTP status code's reason phrase.
    #[test]
    fn about_blank_title_is_the_reason_phrase() {
        let problem = Problem::about_blank(StatusCode::UNAUTHORIZED);
        assert_eq!(problem.type_uri, ABOUT_BLANK);
        assert_eq!(problem.title, "Unauthorized");
        assert_eq!(problem.status, 401);
    }

    /// Oracle: RFC 9457 §3.1/§3.2 — `detail` and `instance` appear
    /// when set, and extension members are flattened alongside the
    /// standard members rather than nested.
    #[test]
    fn serializes_detail_instance_and_flattened_extensions() {
        let problem = Problem::about_blank(StatusCode::UNPROCESSABLE_ENTITY)
            .with_detail("name must not be empty")
            .with_instance("/api/identity/name")
            .with_extension("field", json!("name"));
        let value = serde_json::to_value(&problem).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "about:blank",
                "title": "Unprocessable Entity",
                "status": 422,
                "detail": "name must not be empty",
                "instance": "/api/identity/name",
                "field": "name",
            })
        );
    }

    /// Oracle: RFC 9457 §3 — the response carries the problem's
    /// status and the `application/problem+json` media type, and the
    /// body parses back to the same problem object.
    #[tokio::test]
    async fn response_uses_problem_status_and_media_type() {
        let problem = Problem::about_blank(StatusCode::UNAUTHORIZED)
            .with_detail("invalid or expired identity token");
        let response = problem.into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            PROBLEM_CONTENT_TYPE
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "about:blank",
                "title": "Unauthorized",
                "status": 401,
                "detail": "invalid or expired identity token",
            })
        );
    }

    /// Oracle: RFC 9457 §3.1/§3.2 — extension members cannot collide
    /// with reserved standard member names or emit duplicate JSON keys.
    #[test]
    fn with_extension_ignores_reserved_standard_member_names() {
        let problem = Problem::new(
            StatusCode::BAD_REQUEST,
            "https://example.com/problems/invalid-input",
            "Invalid input",
        )
        .with_detail("field was invalid")
        .with_instance("/api/items/1")
        .with_extension("type", json!("https://attacker.example/spoof"))
        .with_extension("title", json!("Spoofed"))
        .with_extension("status", json!(200))
        .with_extension("detail", json!("spoofed detail"))
        .with_extension("instance", json!("/spoofed"))
        .with_extension("retry_after", json!(30));

        let value = serde_json::to_value(&problem).unwrap();
        assert_eq!(
            value,
            json!({
                "type": "https://example.com/problems/invalid-input",
                "title": "Invalid input",
                "status": 400,
                "detail": "field was invalid",
                "instance": "/api/items/1",
                "retry_after": 30,
            })
        );

        let raw = serde_json::to_string(&problem).unwrap();
        assert_eq!(raw.matches("\"type\":").count(), 1);
        assert_eq!(raw.matches("\"title\":").count(), 1);
        assert_eq!(raw.matches("\"status\":").count(), 1);
        assert_eq!(raw.matches("\"detail\":").count(), 1);
        assert_eq!(raw.matches("\"instance\":").count(), 1);
    }
}
