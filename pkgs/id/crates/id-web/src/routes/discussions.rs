//! Same-origin JSON API for the node's signed group discussions. Installed
//! only on the full protected node router, never the single-world bridge.

use axum::{
    Json,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use id_events::local_events::{
    DiscussionDraft, DiscussionError, DiscussionPost, discussion_target,
};
use id_groups::groups::log::hash_from_hex;
use p2panda_core::Hash;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{AppState, DEFAULT_PER_PAGE, MAX_PER_PAGE, hex_encode};

mod graph;

// A graph request must explicitly say "action": "graph". Neither branch
// accepts fields from the other, so a malformed read cannot sign a post.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum Action {
    Read(graph::Request),
    Write(Create),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Create {
    group: String,
    target: String,
    text: String,
    category: Option<String>,
    reply_to: Option<Hash>,
    quote: Option<Hash>,
    image: Option<String>,
}

impl Create {
    fn into_draft(self) -> DiscussionDraft {
        DiscussionDraft {
            target: self.target,
            text: self.text,
            category: self.category,
            reply_to: self.reply_to,
            quote: self.quote,
            image: self.image,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filters {
    group: String,
    target: Option<String>,
    category: Option<String>,
    id: Option<String>,
    before: Option<String>,
    limit: Option<usize>,
}

fn parse(raw: &str) -> Result<Hash, DiscussionError> {
    hash_from_hex(raw).map_err(|_| DiscussionError::Invalid("hash"))
}

fn post_json(post: &DiscussionPost) -> Value {
    let mut body = json!(post.draft);
    body["id"] = json!(post.id.to_hex());
    body["author"] = json!(hex_encode(&post.author));
    body
}

fn respond(status: StatusCode, result: Result<Value, DiscussionError>) -> Response {
    let (code, value) = match result {
        Ok(body) => (status, body),
        Err(err) => {
            let code = match &err {
                DiscussionError::Invalid(_) => StatusCode::BAD_REQUEST,
                DiscussionError::Reference => StatusCode::NOT_FOUND,
                DiscussionError::Forbidden => StatusCode::FORBIDDEN,
                DiscussionError::Store(cause) => {
                    tracing::error!("Discussion store failure: {cause:#}");
                    StatusCode::INTERNAL_SERVER_ERROR
                }
            };
            let message = if code == StatusCode::INTERNAL_SERVER_ERROR {
                "discussion store unavailable".to_owned()
            } else {
                err.to_string()
            };
            (code, json!({ "error": message }))
        }
    };
    (
        code,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(value),
    )
        .into_response()
}

pub(super) async fn create(State(state): State<AppState>, Json(action): Json<Action>) -> Response {
    let input = match action {
        Action::Read(request) => return graph::read(state, request).await,
        Action::Write(input) => input,
    };
    let result = async {
        let group = parse(&input.group)?;
        let post = state
            .local_events
            .lock()
            .await
            .send_discussion(group, input.into_draft())?;
        Ok(json!({ "group": group.to_hex(), "post": post_json(&post) }))
    }
    .await;
    respond(StatusCode::CREATED, result)
}

/// Filter only inside the member's visible projection. A quote can be
/// resolved with an ID-only query in that group. No body is copied.
fn page(
    group: Hash,
    posts: &[DiscussionPost],
    filters: &Filters,
) -> Result<Value, DiscussionError> {
    let limit = filters.limit.unwrap_or(DEFAULT_PER_PAGE);
    if !(1..=MAX_PER_PAGE).contains(&limit) {
        return Err(DiscussionError::Invalid("limit"));
    }
    let target = filters
        .target
        .as_deref()
        .map(discussion_target)
        .transpose()?;
    let id = filters.id.as_deref().map(parse).transpose()?;
    let end = if let Some(raw) = &filters.before {
        let cursor = parse(raw)?;
        posts
            .iter()
            .position(|post| post.id == cursor)
            .ok_or(DiscussionError::Reference)?
    } else {
        posts.len()
    };
    let mut matches = posts[..end].iter().rev().filter(|post| {
        id.is_none_or(|id| id == post.id)
            && target
                .as_ref()
                .is_none_or(|target| *target == post.draft.target)
            && filters
                .category
                .as_ref()
                .is_none_or(|category| Some(category) == post.draft.category.as_ref())
    });
    let mut rows: Vec<_> = matches.by_ref().take(limit).collect();
    rows.reverse();
    let before = matches
        .next()
        .and_then(|_| rows.first())
        .map(|post| post.id.to_hex());
    Ok(json!({
        "group": group.to_hex(),
        "posts": rows.into_iter().map(post_json).collect::<Vec<_>>(),
        "before": before,
    }))
}

pub(super) async fn list(
    State(state): State<AppState>,
    Query(filters): Query<Filters>,
) -> Response {
    let result = async {
        let group = parse(&filters.group)?;
        let posts = state.local_events.lock().await.discussions(group)?;
        page(group, &posts, &filters)
    }
    .await;
    respond(StatusCode::OK, result)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn test_discussion_input_and_pagination() {
        // Oracle: page through the filtered projection once, preserving
        // causal order and signer identity. Unrelated rows never count.
        let group = Hash::digest(b"group");
        let create: Create = serde_json::from_value(json!({
            "group": group.to_hex(),
            "target": "https://example.org/",
            "text": "Hello",
            "category": "work",
        }))
        .unwrap();
        let draft = create.into_draft();
        let mut posts: Vec<_> = (0_u8..5)
            .map(|n| DiscussionPost {
                id: Hash::digest(&[n]),
                author: [n; 32],
                draft: draft.clone(),
            })
            .collect();
        posts[1].draft.category = None;
        posts[3].draft.target = "id:app/forum".into();
        let mut filters: Filters = serde_json::from_value(json!({
            "group": group.to_hex(), "target": "https://EXAMPLE.org",
            "category": "work", "limit": 2,
        }))
        .unwrap();
        let newest = page(group, &posts, &filters).unwrap();
        assert_eq!(newest["posts"][0]["id"], posts[2].id.to_hex());
        assert_eq!(newest["posts"][1]["author"], "04".repeat(32));
        assert_eq!(newest["before"], posts[2].id.to_hex());
        filters.before = Some(posts[2].id.to_hex());
        let older = page(group, &posts, &filters).unwrap();
        assert_eq!(older["posts"], json!([post_json(&posts[0])]));
        assert!(older["before"].is_null());
        filters.before = Some(group.to_hex());
        assert!(matches!(
            page(group, &posts, &filters),
            Err(DiscussionError::Reference)
        ));
        filters.limit = Some(0);
        assert!(matches!(
            page(group, &posts, &filters),
            Err(DiscussionError::Invalid(_))
        ));
    }

    #[test]
    fn test_discussion_rejects_forged_author_and_accepts_native_event_ids() {
        // Oracle: the signer and ID are never caller-controlled.
        let mut request = json!({
            "group": "ab".repeat(32), "target": "id:app/forum", "text": "Hi",
            "replyTo": "cd".repeat(32), "quote": "ef".repeat(32),
        });
        let input = serde_json::from_value::<Create>(request.clone()).unwrap();
        assert_eq!(input.reply_to.unwrap().to_hex(), "cd".repeat(32));
        request["author"] = json!("11".repeat(32));
        assert!(serde_json::from_value::<Create>(request).is_err());
    }
}
