//! POST /api/talk/discussions with action "graph". Select the discussion
//! window first. A MATCH query can only see that window's closed graph.

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::Response;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use id_core::cap_area::Area;
use id_core::portable_graph::{self, Objects, query, syntax};
use id_events::local_events::{DiscussionError, DiscussionPost};
use p2panda_core::Hash;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{AppState, DEFAULT_PER_PAGE, parse, respond};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Graph,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Format {
    #[default]
    Json,
    Pack,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Request {
    #[serde(rename = "action")]
    _action: Operation,
    group: String,
    target: Option<String>,
    category: Option<String>,
    area: Option<String>,
    before: Option<String>,
    limit: Option<usize>,
    #[serde(default)]
    include_text: bool,
    #[serde(default)]
    format: Format,
    query: Option<Value>,
}

impl Request {
    fn scope(&self, group: Hash) -> Result<Area, DiscussionError> {
        let filter = self.area.as_deref().map(decode_area).transpose()?;
        DiscussionPost::graph_area(
            group,
            self.target.as_deref(),
            self.category.as_deref(),
            filter.as_ref(),
        )
    }

    fn plan(&self) -> Result<Option<Value>, DiscussionError> {
        if self.format == Format::Pack && self.query.is_some() {
            return Err(DiscussionError::Invalid("query with pack format"));
        }
        match &self.query {
            None => Ok(None),
            Some(Value::String(text)) => syntax::parse(text)
                .map(Some)
                .map_err(|_| DiscussionError::Invalid("MATCH query")),
            Some(value @ Value::Object(_)) => Ok(Some(value.clone())),
            _ => Err(DiscussionError::Invalid("query")),
        }
    }
}

fn decode_area(raw: &str) -> Result<Area, DiscussionError> {
    if raw.len() > 512 {
        return Err(DiscussionError::Invalid("area"));
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| DiscussionError::Invalid("area"))?;
    Area::from_canonical_bytes(&bytes).map_err(|_| DiscussionError::Invalid("area"))
}

fn output(
    group: Hash,
    area: &Area,
    objects: Objects,
    before: Option<Hash>,
    format: Format,
    query: Option<&Value>,
) -> Result<Response, DiscussionError> {
    let pack = portable_graph::reference_pack(&objects)?;
    let selection = portable_graph::cid(&pack);
    let encoded = URL_SAFE_NO_PAD.encode(area.to_canonical_bytes().map_err(anyhow::Error::from)?);
    let cursor = before.map(|id| id.to_hex());
    if format == Format::Pack {
        let mut response = Response::builder()
            .header(header::CACHE_CONTROL, "private, no-store")
            .header(header::CONTENT_TYPE, "application/octet-stream")
            .header(
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"discussion.idgraph\"",
            )
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header("x-id-graph-selection", selection)
            .header("x-id-discussion-area", encoded);
        if let Some(id) = cursor {
            response = response.header("x-id-discussion-before", id);
        }
        return response
            .body(Body::from(pack))
            .map_err(|err| DiscussionError::Store(err.into()));
    }
    let mut body = json!({
        "group": group.to_hex(),
        "area": encoded,
        "selection": selection,
        "before": cursor,
    });
    if let Some(plan) = query {
        body["rows"] = query::query(&objects, plan)
            .map_err(|_| DiscussionError::Invalid("graph query or work limit"))?;
    } else {
        body["objects"] = json!(objects);
    }
    Ok(respond(StatusCode::OK, Ok(body)))
}

pub(super) async fn read(state: AppState, request: Request) -> Response {
    // Run synchronous store reads and query work off the async executor.
    // The shared event-store lock is released before pack encoding or MATCH.
    let events = state.local_events;
    let result = tokio::task::spawn_blocking(move || {
        let group = parse(&request.group)?;
        let area = request.scope(group)?;
        let before = request.before.as_deref().map(parse).transpose()?;
        let query = request.plan()?;
        let (objects, cursor) = events.blocking_lock().discussion_graph(
            group,
            &area,
            before,
            request.limit.unwrap_or(DEFAULT_PER_PAGE),
            request.include_text,
        )?;
        output(
            group,
            &area,
            objects,
            cursor,
            request.format,
            query.as_ref(),
        )
    })
    .await;
    match result {
        Ok(Ok(response)) => response,
        Ok(Err(error)) => respond(StatusCode::OK, Err(error)),
        Err(error) => respond(StatusCode::OK, Err(DiscussionError::Store(error.into()))),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::to_bytes;

    use super::super::Action;
    use super::*;

    #[test]
    fn test_discussion_actions_are_disjoint() {
        // Oracle: no malformed query, even one with valid signing fields,
        // can fall through to the write action.
        let mut request = json!({
            "group": "ab".repeat(32),
            "target": "id:app/forum",
            "text": "hello",
        });
        assert!(matches!(
            serde_json::from_value::<Action>(request.clone()),
            Ok(Action::Write(_))
        ));
        request["action"] = json!("graph");
        assert!(serde_json::from_value::<Action>(request.clone()).is_err());
        request.as_object_mut().unwrap().remove("text");
        assert!(matches!(
            serde_json::from_value::<Action>(request.clone()),
            Ok(Action::Read(_))
        ));
        request["action"] = json!("unknown");
        assert!(serde_json::from_value::<Action>(request).is_err());
    }

    #[tokio::test]
    async fn test_discussion_graph_pack_and_query_scope() {
        // Oracle: the JSON selection pin exactly identifies the binary
        // bytes. The canonical Area round-trips and malformed filters fail.
        let group = Hash::digest(b"example");
        let input = json!({
            "action": "graph",
            "group": group.to_hex(),
            "target": "id:app/forum",
            "query": "MATCH (m)-[e:quotes]->(q) RETURN m.event AS post",
        });
        let mut request: Request = serde_json::from_value(input).unwrap();
        assert!(!request.include_text);
        let area = request.scope(group).unwrap();
        let plan = request.plan().unwrap();
        let json = output(
            group,
            &area,
            Objects::new(),
            None,
            Format::Json,
            plan.as_ref(),
        )
        .unwrap();
        let bytes = to_bytes(json.into_body(), 8192).await.unwrap();
        let response: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(response["rows"], json!([]));
        assert!(response.get("objects").is_none());
        request.target = None;
        request.area = Some(response["area"].as_str().unwrap().to_owned());
        assert_eq!(request.scope(group).unwrap(), area);
        request.area = Some("corrupt".into());
        assert!(request.scope(group).is_err());
        request.format = Format::Pack;
        assert!(request.plan().is_err());
        let pack = output(
            group,
            &area,
            Objects::new(),
            Some(group),
            Format::Pack,
            None,
        )
        .unwrap();
        assert_eq!(pack.headers()[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(
            pack.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"discussion.idgraph\""
        );
        assert_eq!(pack.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            pack.headers()["x-id-discussion-before"].to_str().unwrap(),
            group.to_hex()
        );
        let bytes = to_bytes(pack.into_body(), 8192).await.unwrap();
        assert_eq!(response["selection"], portable_graph::cid(&bytes));
    }
}
