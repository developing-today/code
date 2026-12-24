//! Talk-thread routes: the /api/talk/threads JSON and page handlers,
//! the /api/talk/object lookup of an object's talk conversation,
//! the thread-step send/accept handlers, and the threads page renderer.
//!
//! Split out of `routes.rs` for the production-line guard (#19013
//! slice S4); the handlers are wired into the router in `routes.rs`
//! through the glob re-import there, exactly as `file_handlers` is.

use super::*;

/// Query for `GET /api/talk/threads`: the conversation group, as 64 hex characters.
#[derive(Debug, Deserialize)]
pub(super) struct TalkThreadsQuery {
    pub(super) group: String,
}

/// Reads this node's view of `raw`'s threads (#7849): the lines `id talk threads`
/// prints, from [`LocalEvents::thread_lines`](id_events::local_events::LocalEvents::thread_lines),
/// so a web view keeps the same no-leak cut.
///
/// A group that is not 64 hex characters is a 400. A group this node is not a
/// member of is a 403, as the CLI refuses the read. A store failure is a 500.
pub(super) async fn read_thread_lines(
    state: &AppState,
    raw: &str,
) -> Result<(p2panda_core::Hash, Vec<String>), (StatusCode, String)> {
    let group = id_groups::groups::log::hash_from_hex(raw)
        .map_err(|err| (StatusCode::BAD_REQUEST, format!("{err:#}")))?;
    let events = state.local_events.lock().await;
    let lines = match events.is_member(group) {
        Ok(true) => events.thread_lines(group),
        Ok(false) => {
            return Err((
                StatusCode::FORBIDDEN,
                "this node is not a member of the group, so its threads are not readable here"
                    .to_owned(),
            ));
        }
        Err(err) => Err(err),
    };
    lines.map(|lines| (group, lines)).map_err(|err| {
        tracing::error!("[routes] Could not read the group's threads: {err:#}");
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{err:#}"))
    })
}

/// This node's view of a group's thread resolutions and change proposals
/// (`GET /api/talk/threads?group=<hex>`, #7849), as `{group, lines}`. Read-only;
/// the statuses are [`read_thread_lines`]'s.
pub(super) async fn talk_threads_handler(
    State(state): State<AppState>,
    Query(query): Query<TalkThreadsQuery>,
) -> Response {
    match read_thread_lines(&state, &query.group).await {
        Ok((group, lines)) => {
            Json(serde_json::json!({ "group": group.to_hex(), "lines": lines })).into_response()
        }
        Err((status, error)) => {
            (status, Json(serde_json::json!({ "error": error }))).into_response()
        }
    }
}

/// One thread step to sign: the conversation group, as 64 hex characters, and the
/// step's terminal line, as `id talk` writes it (`POST /api/talk/threads` as JSON,
/// `POST /talk/threads` as a form).
#[derive(Debug, Deserialize)]
pub(super) struct TalkThreadStepForm {
    pub(super) group: String,
    pub(super) line: String,
}

/// Signs the thread step `line` names as this node in `raw`'s group (#7849), by
/// [`LocalEvents::send_thread_line`](id_events::local_events::LocalEvents::send_thread_line),
/// the same path `id talk propose`, `resolve`, `reject` and `withdraw` take.
///
/// A malformed group or line, or an `accept` line, is a 400: accepting is a revision
/// of the proposal's note, which `id talk accept` makes with the new content. A
/// group this node is not a member of is a 403, as the library refuses the write. A
/// store failure is a 500.
pub(super) async fn send_thread_step(
    state: &AppState,
    raw: &str,
    line: &str,
) -> Result<(p2panda_core::Hash, id_events::local_events::SentThreadStep), (StatusCode, String)> {
    use id_store::thread_text::{ThreadCommand, parse_command};

    let group = id_groups::groups::log::hash_from_hex(raw.trim())
        .map_err(|err| (StatusCode::BAD_REQUEST, format!("{err:#}")))?;
    match parse_command(line) {
        Ok(ThreadCommand::Event(_)) => {}
        Ok(ThreadCommand::Accept { .. }) => {
            return Err((
                StatusCode::BAD_REQUEST,
                "accepting a proposal is a revision of its note with the new content; \
                 use `id talk accept`"
                    .to_owned(),
            ));
        }
        Err(err) => return Err((StatusCode::BAD_REQUEST, err.to_string())),
    }
    let mut events = state.local_events.lock().await;
    match events.is_member(group) {
        Ok(true) => {}
        Ok(false) => {
            return Err((
                StatusCode::FORBIDDEN,
                "this node is not a member of the group, so it cannot write a thread step there"
                    .to_owned(),
            ));
        }
        Err(err) => {
            tracing::error!("[routes] Could not read the group's roster: {err:#}");
            return Err((StatusCode::INTERNAL_SERVER_ERROR, format!("{err:#}")));
        }
    }
    events
        .send_thread_line(group, line)
        .map(|sent| (group, sent))
        .map_err(|err| {
            tracing::error!("[routes] Could not sign the thread step: {err:#}");
            (StatusCode::INTERNAL_SERVER_ERROR, format!("{err:#}"))
        })
}

/// Signs one thread step (`POST /api/talk/threads`, #7849) and answers
/// `{group, kind, event, line}`, or `{error}` with [`send_thread_step`]'s status.
pub(super) async fn talk_thread_step_handler(
    State(state): State<AppState>,
    Json(form): Json<TalkThreadStepForm>,
) -> Response {
    match send_thread_step(&state, &form.group, &form.line).await {
        Ok((group, sent)) => Json(serde_json::json!({
            "group": group.to_hex(),
            "kind": sent.kind,
            "event": sent.event.to_hex(),
            "line": sent.line,
        }))
        .into_response(),
        Err((status, error)) => {
            (status, Json(serde_json::json!({ "error": error }))).into_response()
        }
    }
}

/// Query for `GET /api/talk/object`: the object, as 64 hex characters.
#[derive(Debug, Deserialize)]
pub(super) struct TalkObjectQuery {
    pub(super) object: String,
}

/// Finds the conversation bound as `raw`'s talk page (#7849), by
/// [`LocalEvents::object_talk`](id_events::local_events::LocalEvents::object_talk):
/// only conversations this node is a member of, and only a binding that names the
/// object's actual author.
///
/// An object that is not 64 hex characters is a 400. An object this node cannot see
/// is a 404, worded as the talk page words it, so the answer never confirms that the
/// object exists. A store failure is a 500.
pub(super) async fn find_object_talk(
    state: &AppState,
    raw: &str,
) -> Result<(p2panda_core::Hash, id_events::local_events::ObjectTalk), (StatusCode, String)> {
    let object = id_groups::groups::log::hash_from_hex(raw.trim())
        .map_err(|err| (StatusCode::BAD_REQUEST, format!("object: {err:#}")))?;
    let events = state.local_events.lock().await;
    events
        .object_talk(object)
        .map(|talk| (object, talk))
        .map_err(|err| {
            let text = format!("{err:#}");
            if text == id_events::local_events::OBJECT_NOT_VISIBLE {
                (StatusCode::NOT_FOUND, text)
            } else {
                tracing::error!("[routes] Could not read the object's talk binding: {text}");
                (StatusCode::INTERNAL_SERVER_ERROR, text)
            }
        })
}

/// The JSON form of an [`ObjectTalk`](id_events::local_events::ObjectTalk):
/// `{state, conversation?, binding?, conversations?}`.
fn object_talk_json(talk: &id_events::local_events::ObjectTalk) -> serde_json::Value {
    use id_events::local_events::ObjectTalk;

    match talk {
        ObjectTalk::Unbound => serde_json::json!({ "state": "unbound" }),
        ObjectTalk::Canonical {
            conversation,
            binding,
        } => serde_json::json!({
            "state": "canonical",
            "conversation": conversation.to_hex(),
            "binding": binding.to_hex(),
        }),
        ObjectTalk::Disputed { conversations } => serde_json::json!({
            "state": "disputed",
            "conversations": conversations.iter().map(p2panda_core::Hash::to_hex).collect::<Vec<_>>(),
        }),
        ObjectTalk::Withdrawn { conversation } => serde_json::json!({
            "state": "withdrawn",
            "conversation": conversation.to_hex(),
        }),
    }
}

/// Where an object's talk page is (`GET /api/talk/object?object=<hex>`, #7849), as
/// `{object, state, ...}`. Read-only; the statuses are [`find_object_talk`]'s.
pub(super) async fn talk_object_handler(
    State(state): State<AppState>,
    Query(query): Query<TalkObjectQuery>,
) -> Response {
    match find_object_talk(&state, &query.object).await {
        Ok((object, talk)) => {
            let mut body = object_talk_json(&talk);
            if let Some(map) = body.as_object_mut() {
                map.insert("object".to_owned(), serde_json::json!(object.to_hex()));
            }
            Json(body).into_response()
        }
        Err((status, error)) => {
            (status, Json(serde_json::json!({ "error": error }))).into_response()
        }
    }
}

/// Query for the `/talk/threads` page: the group is optional, since the page
/// without one is the form that asks for it.
#[derive(Debug, Deserialize)]
pub(super) struct TalkThreadsPageQuery {
    pub(super) group: Option<String>,
    /// An object whose talk page to open instead of naming its group (#7849).
    #[serde(default)]
    pub(super) object: Option<String>,
}

/// What a refused form sent, so the page can show it again for correction.
#[derive(Debug, Default)]
pub(super) struct ThreadsPageDraft {
    /// The step form's line.
    pub(super) line: String,
    /// The accept form's proposal, media type and content.
    pub(super) proposal: String,
    pub(super) media_type: String,
    pub(super) content: String,
}

/// Bind the panel to the canonical group returned by the membership check.
/// Only the rendered hash enters HTML. Message text is handled as DOM text.
fn linked_discussions(group: &p2panda_core::Hash) -> String {
    include_str!("linked_discussions.html").replace("__GROUP_HEX__", &group.to_hex())
}

/// The `/talk/threads` page for `raw`: the group form, the group's thread lines
/// when one is named, and the step and accept forms. `notice` leads the page with the outcome
/// of a step the form just sent; an error notice sets the page's status.
pub(super) async fn threads_page(
    state: &AppState,
    raw: &str,
    draft: &ThreadsPageDraft,
    notice: Option<Result<String, (StatusCode, String)>>,
) -> Response {
    use std::fmt::Write as _;

    let escape = super::super::templates::html_escape;
    let mut content = String::from(
        "<h1>Threads</h1>\
         <p>Thread resolutions and change proposals in a conversation group, as this node \
         may see them.</p>",
    );
    let mut status = StatusCode::OK;
    match notice {
        Some(Ok(text)) => {
            content.push_str("<p class=\"notice\">");
            content.push_str(&escape(&text));
            content.push_str("</p>");
        }
        Some(Err((code, error))) => {
            status = code;
            content.push_str("<p class=\"error\">");
            content.push_str(&escape(&error));
            content.push_str("</p>");
        }
        None => {}
    }
    let _ = write!(
        content,
        "<form method=\"get\" action=\"/talk/threads\">\
         <label>Group <input name=\"group\" value=\"{}\" size=\"66\" \
         placeholder=\"64 hex characters\"></label> <button type=\"submit\">Show</button>\
         </form>",
        escape(raw)
    );
    if !raw.is_empty() {
        match read_thread_lines(state, raw).await {
            Ok((group, lines)) => {
                content.push_str(&linked_discussions(&group));
                if lines.is_empty() {
                    content.push_str("<p>No resolutions or proposals in this group yet.</p>");
                } else {
                    content.push_str("<pre class=\"thread-lines\">");
                    for line in &lines {
                        content.push_str(&escape(line));
                        content.push('\n');
                    }
                    content.push_str("</pre>");
                }
            }
            Err((code, error)) => {
                if status == StatusCode::OK {
                    status = code;
                }
                content.push_str("<p class=\"error\">");
                content.push_str(&escape(&error));
                content.push_str("</p>");
            }
        }
        let _ = write!(
            content,
            "<h2>Send a step</h2>\
             <p>One line, as <code>id talk</code> writes it: \
             <code>propose &lt;object&gt; base &lt;revision&gt; content &lt;blob&gt; thread \
             &lt;thread&gt;</code>, <code>resolve &lt;thread&gt; no-action</code> (or \
             <code>decision &lt;blob&gt;</code>, or <code>edit &lt;object&gt; \
             &lt;edit&gt;</code>), <code>reject &lt;proposal&gt; because &lt;blob&gt;</code>, \
             or <code>withdraw &lt;proposal&gt;</code>. Accepting a proposal is the form \
             below.</p>\
             <form method=\"post\" action=\"/talk/threads\">\
             <input type=\"hidden\" name=\"group\" value=\"{}\">\
             <label>Step <input name=\"line\" value=\"{}\" size=\"100\"></label> \
             <button type=\"submit\">Send</button></form>",
            escape(raw),
            escape(&draft.line)
        );
        let media_type = if draft.media_type.is_empty() {
            DEFAULT_ACCEPT_MEDIA_TYPE
        } else {
            draft.media_type.as_str()
        };
        let _ = write!(
            content,
            "<h2>Accept a proposal</h2>\
             <p>Accepting revises the proposal's note with the content below, citing the \
             proposal, on the revision the proposal was made against. It counts when this \
             node may write the note.</p>\
             <form method=\"post\" action=\"/talk/threads/accept\">\
             <input type=\"hidden\" name=\"group\" value=\"{}\">\
             <label>Proposal <input name=\"proposal\" value=\"{}\" size=\"66\" \
             placeholder=\"64 hex characters\"></label> \
             <label>Media type <input name=\"media_type\" value=\"{}\"></label>\
             <label>Content <textarea name=\"content\" rows=\"8\" cols=\"80\">{}</textarea>\
             </label> <button type=\"submit\">Accept</button></form>",
            escape(raw),
            escape(&draft.proposal),
            escape(media_type),
            escape(&draft.content)
        );
    }
    (
        status,
        Html(render_page("Threads", &content, "", &state.assets)),
    )
        .into_response()
}

/// `GET /talk/threads?group=<hex>` (#7849): the page form of
/// [`talk_threads_handler`]. It asks for a group and shows that group's thread
/// lines, one per resolution head and per proposal, with the same statuses, and a
/// form that sends a step there. With `object=<hex>` and no group it opens the
/// object's talk page instead ([`object_threads_page`]).
pub(super) async fn talk_threads_page_handler(
    State(state): State<AppState>,
    Query(query): Query<TalkThreadsPageQuery>,
) -> Response {
    let raw = query.group.as_deref().map_or("", str::trim);
    let object = query.object.as_deref().map_or("", str::trim);
    if raw.is_empty() && !object.is_empty() {
        return object_threads_page(&state, object).await;
    }
    threads_page(&state, raw, &ThreadsPageDraft::default(), None).await
}

/// `GET /talk/threads?object=<hex>` (#7849): opens the object's talk page from the
/// object. Only a canonical binding opens a conversation, so the page never shows a
/// group the object is not bound to. A disputed binding (two conversations, or two
/// concurrent first bindings, possibly to the same conversation) lists every claimant
/// this node can read, as links, and opens none. No binding, a withdrawn one, or an
/// object this node cannot see leads the plain group form with the reason.
pub(super) async fn object_threads_page(state: &AppState, object: &str) -> Response {
    use id_events::local_events::ObjectTalk;

    match find_object_talk(state, object).await {
        Ok((object, ObjectTalk::Canonical { conversation, .. })) => {
            let notice = format!(
                "The talk page of object {} is conversation {}.",
                object.to_hex(),
                conversation.to_hex()
            );
            threads_page(
                state,
                &conversation.to_hex(),
                &ThreadsPageDraft::default(),
                Some(Ok(notice)),
            )
            .await
        }
        Ok((object, ObjectTalk::Disputed { conversations })) => {
            let content = disputed_object_threads_content(&object, &conversations);
            (
                StatusCode::CONFLICT,
                Html(render_page("Threads", &content, "", &state.assets)),
            )
                .into_response()
        }
        Ok((object, ObjectTalk::Unbound)) => {
            let error = format!(
                "No conversation this node can read is the talk page of object {}.",
                object.to_hex()
            );
            threads_page(
                state,
                "",
                &ThreadsPageDraft::default(),
                Some(Err((StatusCode::NOT_FOUND, error))),
            )
            .await
        }
        Ok((object, ObjectTalk::Withdrawn { conversation })) => {
            let error = format!(
                "Conversation {} was the talk page of object {}, and its binding was withdrawn.",
                conversation.to_hex(),
                object.to_hex()
            );
            threads_page(
                state,
                "",
                &ThreadsPageDraft::default(),
                Some(Err((StatusCode::NOT_FOUND, error))),
            )
            .await
        }
        Err(refused) => {
            threads_page(state, "", &ThreadsPageDraft::default(), Some(Err(refused))).await
        }
    }
}

/// Render a disputed object-talk result without assuming that distinct bindings
/// belong to distinct conversations. The claimant list is deduplicated by conversation.
pub(super) fn disputed_object_threads_content(
    object: &p2panda_core::Hash,
    conversations: &[p2panda_core::Hash],
) -> String {
    let escape = super::super::templates::html_escape;
    let distinct_conversation_count = conversations.len();
    let conversation_noun = if distinct_conversation_count == 1 {
        "conversation"
    } else {
        "conversations"
    };
    let mut content = format!(
        "<h1>Threads</h1>\
         <p class=\"error\">The talk-page bindings of object {} conflict, so none \
         is opened. This node can read {} distinct {}:</p><ul>",
        escape(&object.to_hex()),
        distinct_conversation_count,
        conversation_noun
    );
    for conversation in conversations {
        let hex = conversation.to_hex();
        content.push_str("<li><a href=\"/talk/threads?group=");
        content.push_str(&escape(&hex));
        content.push_str("\">");
        content.push_str(&escape(&hex));
        content.push_str("</a></li>");
    }
    content.push_str("</ul>");
    content
}

/// `POST /talk/threads` (#7849): the page form of [`talk_thread_step_handler`].
/// It signs the step and shows the group's page again, led by the outcome. A
/// refused step keeps its line in the form, so it can be corrected.
pub(super) async fn talk_thread_step_page_handler(
    State(state): State<AppState>,
    Form(form): Form<TalkThreadStepForm>,
) -> Response {
    let raw = form.group.trim();
    match send_thread_step(&state, raw, &form.line).await {
        Ok((_, sent)) => {
            let notice = format!("Sent {} {}: {}", sent.kind, sent.event.to_hex(), sent.line);
            threads_page(&state, raw, &ThreadsPageDraft::default(), Some(Ok(notice))).await
        }
        Err(refused) => {
            let draft = ThreadsPageDraft {
                line: form.line,
                ..ThreadsPageDraft::default()
            };
            threads_page(&state, raw, &draft, Some(Err(refused))).await
        }
    }
}

/// The media type the accept form and route assume when none is given.
const DEFAULT_ACCEPT_MEDIA_TYPE: &str = "text/markdown";

/// One proposal to accept: the conversation group and the proposal, as 64 hex
/// characters each, the new content's media type (default `text/markdown`), and the
/// content (`POST /api/talk/threads/accept` as JSON, `POST /talk/threads/accept` as
/// a form).
#[derive(Debug, Deserialize)]
pub(super) struct TalkThreadAcceptForm {
    pub(super) group: String,
    pub(super) proposal: String,
    #[serde(default)]
    pub(super) media_type: Option<String>,
    pub(super) content: String,
}

/// Accepts a proposal as this node (#7849), by
/// [`LocalEvents::accept_thread_proposal`](id_events::local_events::LocalEvents::accept_thread_proposal),
/// the path `id talk accept` takes: the note's new revision cites the proposal and
/// builds on the revision the proposal was made against.
///
/// A malformed group or proposal is a 400. A group this node is not a member of is
/// a 403, and a proposal this node cannot see there is a 404. A refused revision or
/// a store failure is a 500.
pub(super) async fn accept_thread_step(
    state: &AppState,
    form: &TalkThreadAcceptForm,
) -> Result<
    (
        p2panda_core::Hash,
        id_events::local_events::AcceptedThreadProposal,
    ),
    (StatusCode, String),
> {
    use id_groups::groups::log::hash_from_hex;

    let group = hash_from_hex(form.group.trim())
        .map_err(|err| (StatusCode::BAD_REQUEST, format!("group: {err:#}")))?;
    let proposal = hash_from_hex(form.proposal.trim())
        .map_err(|err| (StatusCode::BAD_REQUEST, format!("proposal: {err:#}")))?;
    let media_type = form
        .media_type
        .as_deref()
        .map(str::trim)
        .filter(|media_type| !media_type.is_empty())
        .unwrap_or(DEFAULT_ACCEPT_MEDIA_TYPE);
    let mut events = state.local_events.lock().await;
    let server_error = |err: anyhow::Error| {
        tracing::error!("[routes] Could not accept the proposal: {err:#}");
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{err:#}"))
    };
    if !events.is_member(group).map_err(server_error)? {
        return Err((
            StatusCode::FORBIDDEN,
            "this node is not a member of the group, so it cannot accept a proposal there"
                .to_owned(),
        ));
    }
    let view = events.thread_view(group).map_err(server_error)?;
    if !view.proposals.iter().any(|record| record.id == proposal) {
        return Err((
            StatusCode::NOT_FOUND,
            format!(
                "no proposal {} in the group's threads that this node can see",
                proposal.to_hex()
            ),
        ));
    }
    events
        .accept_thread_proposal(group, proposal, media_type, form.content.as_bytes(), &[])
        .map(|accepted| (group, accepted))
        .map_err(server_error)
}

/// Accepts one proposal (`POST /api/talk/threads/accept`, #7849) and answers
/// `{group, proposal, note, revision, matches_proposal, line}`, or `{error}` with
/// [`accept_thread_step`]'s status.
pub(super) async fn talk_thread_accept_handler(
    State(state): State<AppState>,
    Json(form): Json<TalkThreadAcceptForm>,
) -> Response {
    match accept_thread_step(&state, &form).await {
        Ok((group, accepted)) => Json(serde_json::json!({
            "group": group.to_hex(),
            "proposal": form.proposal.trim(),
            "note": accepted.note.to_hex(),
            "revision": accepted.revision.to_hex(),
            "matches_proposal": accepted.matches_proposal,
            "line": accepted.line,
        }))
        .into_response(),
        Err((status, error)) => {
            (status, Json(serde_json::json!({ "error": error }))).into_response()
        }
    }
}

/// `POST /talk/threads/accept` (#7849): the page form of
/// [`talk_thread_accept_handler`]. It accepts the proposal and shows the group's
/// page again, led by the outcome. A refused accept keeps what was typed.
pub(super) async fn talk_thread_accept_page_handler(
    State(state): State<AppState>,
    Form(form): Form<TalkThreadAcceptForm>,
) -> Response {
    let raw = form.group.trim().to_owned();
    match accept_thread_step(&state, &form).await {
        Ok((_, accepted)) => {
            let notice = format!(
                "Accepted: revision {} of note {}, {} the proposal's content",
                accepted.revision.to_hex(),
                accepted.note.to_hex(),
                if accepted.matches_proposal {
                    "matching"
                } else {
                    "differing from"
                }
            );
            threads_page(&state, &raw, &ThreadsPageDraft::default(), Some(Ok(notice))).await
        }
        Err(refused) => {
            let draft = ThreadsPageDraft {
                proposal: form.proposal,
                media_type: form.media_type.unwrap_or_default(),
                content: form.content,
                ..ThreadsPageDraft::default()
            };
            threads_page(&state, &raw, &draft, Some(Err(refused))).await
        }
    }
}

#[cfg(test)]
mod linked_discussion_tests {
    use super::linked_discussions;
    use p2panda_core::Hash;

    #[test]
    fn discussion_view_binds_to_one_verified_group() {
        // Oracle: the immutable fetch scope and visible recipient must match.
        let group = Hash::digest(b"verified group");
        let html = linked_discussions(&group);
        assert!(html.contains(&format!("data-group=\"{}\"", group.to_hex())));
        assert!(html.contains(&format!("<code>{}</code>", group.to_hex())));
        assert!(!html.contains("__GROUP_HEX__"));
        assert!(!html.contains("innerHTML"));
    }
}
