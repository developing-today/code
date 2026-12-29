//! `id atlas`: search Atlas — the fleet's cross-database search
//! surface — through its hosted Worker (#31062).
//!
//! The wire contract is the atlas-search Worker's
//! (`pkgs/atlas-search/worker`): `POST /v1/search` with the gate
//! token as a bearer header and a `{query, k}` JSON body; the
//! answer's `result` carries `status: "done"` and an `envelope`
//! whose `results` are the served chunks. This verb states no
//! Launchpad user, so it reads the operator scope the Worker pins
//! for gate-token callers — the unscoped path, unchanged. The
//! per-user Launchpad ceiling lives on the pm-search door's
//! `launchpad:search` route and in the Atlas search path itself;
//! nothing here can state a user, so nothing here can widen or
//! narrow that policy.
//!
//! The transport is the bridge's HTTP seam
//! ([`id_sync::bridge_http`]): production is [`ReqwestHttp`] under
//! explicit bounds; tests drive a recording mock.
//!
//! # Output
//!
//! Text prints a header line (`atlas search "<query>" results=<N>
//! ceiling=<CEILING>`), then the results grouped by the session
//! each chunk came from: a `## <session title or id>` line per
//! group, then `[<score>] <excerpt>` per chunk. `--json` prints one
//! object: `{query, effective_ceiling, effective_corpora, groups}`
//! with each group's full chunk texts.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, ReqwestHttp};
use serde_json::{Value as Json, json};

use crate::cli::{AtlasCommand, AtlasTarget};

/// How long one search may take: Atlas answers are seconds-scale
/// per source and the PM door allows its atlas leg 25 s; a wedged
/// endpoint must still fail closed instead of hanging the CLI.
const ATLAS_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// The largest search answer buffered whole. Chunks carry full
/// text (the door slices at 6 000 chars for its own rendering); a
/// 100-result answer of full chunks stays well under this, and a
/// hostile endpoint cannot OOM the caller past it.
const ATLAS_MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Excerpt width for the text rendering, matching the door's.
const EXCERPT_CHARS: usize = 280;

/// One served chunk of an Atlas answer.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasHit {
    /// The session the chunk came from, when the envelope names it.
    pub session_id: Option<String>,
    /// The session's title, when the envelope carries one.
    pub session_title: Option<String>,
    /// The chunk's id inside its store, when named.
    pub chunk_id: Option<i64>,
    /// The fusion score, when the envelope reports one.
    pub score: Option<f64>,
    /// The chunk's own text (the served unit).
    pub text: String,
}

/// The results of one session, in rank order.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasGroup {
    /// The session the group's chunks came from.
    pub session_id: Option<String>,
    /// The session's title, when any chunk carried one.
    pub title: Option<String>,
    /// The group's chunks, in the answer's rank order.
    pub hits: Vec<AtlasHit>,
}

/// A completed Atlas answer, grouped by session.
#[derive(Debug, Clone, PartialEq)]
pub struct AtlasAnswer {
    /// The ceiling the service reports the answer ran under.
    pub effective_ceiling: Option<String>,
    /// The corpora the service reports the answer covered.
    pub effective_corpora: Vec<String>,
    /// The results, grouped by session in first-ranked order.
    pub groups: Vec<AtlasGroup>,
    /// The total number of served chunks across all groups.
    pub total: usize,
}

/// A client of the atlas-search Worker: an origin plus the gate
/// token that admits the caller.
#[derive(Debug, Clone)]
pub struct AtlasClient {
    base_url: String,
    token: String,
}

impl AtlasClient {
    /// A client for `target`; fails before any call when the target
    /// carries no gate token.
    pub fn new(target: &AtlasTarget) -> Result<Self> {
        let Some(token) = target.token.as_deref().filter(|t| !t.is_empty()) else {
            bail!(
                "no Atlas gate token: pass --token or set ID_ATLAS_TOKEN \
                 (vault: atlas.search-worker-gate-token)"
            );
        };
        Ok(Self {
            base_url: target.url.clone(),
            token: token.to_owned(),
        })
    }

    /// Run one unscoped search and group the answer by session.
    pub async fn search<H: BridgeHttp>(
        &self,
        http: &mut H,
        query: &str,
        limit: u32,
        no_cache: bool,
        realtime: bool,
    ) -> Result<AtlasAnswer> {
        let mut body = json!({ "query": query, "k": limit });
        if no_cache {
            body["no_cache"] = json!(true);
        }
        if realtime {
            body["realtime"] = json!(true);
        }
        let response = http
            .request(HttpRequest {
                method: "POST".to_string(),
                url: format!("{}/v1/search", self.base_url),
                headers: vec![
                    (
                        "Authorization".to_string(),
                        format!("Bearer {}", self.token),
                    ),
                    ("Content-Type".to_string(), "application/json".to_string()),
                ],
                body: serde_json::to_vec(&body).context("atlas request body")?,
            })
            .await
            .context("atlas search request")?;
        if response.status != 200 {
            bail!("atlas search refused: {}", worker_error(&response.body));
        }
        let payload: Json =
            serde_json::from_slice(&response.body).context("atlas search answer is not JSON")?;
        parse_answer(&payload)
    }
}

/// The Worker's refusal, in its own words where it gave them: the
/// `{error: {code, message}}` envelope, else the raw body excerpt.
fn worker_error(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    if let Ok(parsed) = serde_json::from_slice::<Json>(body)
        && let Some(error) = parsed.get("error")
    {
        let code = error.get("code").and_then(Json::as_str).unwrap_or("error");
        let message = error.get("message").and_then(Json::as_str).unwrap_or("");
        return format!("{code}: {message}");
    }
    let excerpt: String = text.chars().take(160).collect();
    excerpt
}

/// Parse a Worker payload into a grouped answer. The answer must
/// be a completed one: a `result` whose `status` is not `done`
/// (a miss still computing, a failed job) is an error here, never
/// a partial serve — the same rule the PM door applies.
fn parse_answer(payload: &Json) -> Result<AtlasAnswer> {
    let Some(result) = payload.get("result") else {
        bail!("atlas search answer carries no result");
    };
    let status = result.get("status").and_then(Json::as_str).unwrap_or("");
    if status != "done" {
        bail!("atlas search did not complete: status {status}");
    }
    let effective_ceiling = result
        .get("effective_ceiling")
        .and_then(Json::as_str)
        .map(str::to_owned);
    let effective_corpora = result
        .get("effective_corpora")
        .and_then(Json::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let rows = result
        .get("envelope")
        .and_then(|envelope| envelope.get("results"))
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let mut groups: Vec<AtlasGroup> = Vec::new();
    let mut total = 0usize;
    for row in &rows {
        let hit = AtlasHit {
            session_id: row
                .get("session_id")
                .and_then(Json::as_str)
                .map(str::to_owned),
            session_title: row
                .get("session")
                .and_then(|session| session.get("title"))
                .and_then(Json::as_str)
                .map(str::to_owned),
            chunk_id: row.get("chunk_id").and_then(Json::as_i64),
            score: row.get("score").and_then(Json::as_f64),
            text: row
                .get("text")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
        };
        total += 1;
        match groups
            .iter_mut()
            .find(|group| group.session_id == hit.session_id)
        {
            Some(group) => {
                if group.title.is_none() {
                    group.title.clone_from(&hit.session_title);
                }
                group.hits.push(hit);
            }
            None => groups.push(AtlasGroup {
                session_id: hit.session_id.clone(),
                title: hit.session_title.clone(),
                hits: vec![hit],
            }),
        }
    }
    Ok(AtlasAnswer {
        effective_ceiling,
        effective_corpora,
        groups,
        total,
    })
}

/// One chunk's text as the text rendering shows it: whitespace
/// flattened, capped at [`EXCERPT_CHARS`] with an ellipsis.
fn excerpt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > EXCERPT_CHARS {
        let capped: String = flat.chars().take(EXCERPT_CHARS - 1).collect();
        format!("{capped}…")
    } else {
        flat
    }
}

/// The text rendering of one answer.
fn render_text(query: &str, answer: &AtlasAnswer) -> String {
    let mut out = format!(
        "atlas search \"{query}\" results={} ceiling={}\n",
        answer.total,
        answer.effective_ceiling.as_deref().unwrap_or("unknown"),
    );
    for group in &answer.groups {
        let heading = match (&group.title, &group.session_id) {
            (Some(title), Some(id)) => format!("{title} ({id})"),
            (Some(title), None) => title.clone(),
            (None, Some(id)) => id.clone(),
            (None, None) => "(unknown session)".to_string(),
        };
        out.push_str(&format!("\n## {heading}\n"));
        for hit in &group.hits {
            let score = hit.score.map(|s| format!("[{s:.2}] ")).unwrap_or_default();
            out.push_str(&format!("{score}{}\n", excerpt(&hit.text)));
        }
    }
    out
}

/// The `--json` rendering of one answer: the grouped structure,
/// with full chunk texts.
fn render_json(query: &str, answer: &AtlasAnswer) -> Result<String> {
    let groups: Vec<Json> = answer
        .groups
        .iter()
        .map(|group| {
            json!({
                "session_id": group.session_id,
                "title": group.title,
                "results": group.hits.iter().map(|hit| json!({
                    "chunk_id": hit.chunk_id,
                    "score": hit.score,
                    "text": hit.text,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let body = json!({
        "query": query,
        "effective_ceiling": answer.effective_ceiling,
        "effective_corpora": answer.effective_corpora,
        "total": answer.total,
        "groups": groups,
    });
    serde_json::to_string_pretty(&body).context("atlas answer json")
}

/// Runs one `id atlas` action.
pub async fn cmd_atlas(json: bool, command: AtlasCommand) -> Result<()> {
    match command {
        AtlasCommand::Search {
            target,
            limit,
            no_cache,
            realtime,
            query,
        } => {
            let client = AtlasClient::new(&target)?;
            let query = query.join(" ");
            let mut http =
                ReqwestHttp::with_bounds(ATLAS_REQUEST_TIMEOUT, ATLAS_MAX_RESPONSE_BYTES)
                    .context("atlas http client")?;
            let answer = client
                .search(&mut http, &query, limit, no_cache, realtime)
                .await?;
            if json {
                println!("{}", render_json(&query, &answer)?);
            } else {
                print!("{}", render_text(&query, &answer));
            }
            Ok(())
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::collections::VecDeque;
    use std::future::Future;

    use anyhow::Result;
    use id_sync::bridge_http::{HttpRequest, HttpResponse};
    use serde_json::json;

    use super::*;
    use crate::cli::AtlasTarget;

    /// A recording transport: serves canned responses in order and
    /// keeps every request it carried.
    #[derive(Default)]
    struct MockHttp {
        requests: Vec<HttpRequest>,
        responses: VecDeque<HttpResponse>,
    }

    impl MockHttp {
        fn serving(body: Json) -> Self {
            Self {
                requests: Vec::new(),
                responses: VecDeque::from([HttpResponse {
                    status: 200,
                    headers: Vec::new(),
                    body: serde_json::to_vec(&body).unwrap(),
                }]),
            }
        }
    }

    impl BridgeHttp for MockHttp {
        fn request(
            &mut self,
            request: HttpRequest,
        ) -> impl Future<Output = Result<HttpResponse>> + Send {
            self.requests.push(request);
            let response = self.responses.pop_front();
            async move { response.ok_or_else(|| anyhow::anyhow!("mock ran out of responses")) }
        }
    }

    fn target() -> AtlasTarget {
        AtlasTarget {
            url: "https://atlas.example".to_string(),
            token: Some("gate-token".to_string()),
        }
    }

    fn done_payload() -> Json {
        json!({
            "cache": "miss",
            "query": "provider quota registry",
            "result": {
                "status": "done",
                "effective_ceiling": "personal",
                "effective_corpora": ["atlas-core-internal-ops-01"],
                "envelope": {
                    "results": [
                        {
                            "session_id": "muse:session-1",
                            "chunk_id": 11,
                            "score": 0.93,
                            "text": "the quota registry lives here",
                            "session": {"title": "Quota ops", "client": "muse"}
                        },
                        {
                            "session_id": "muse:session-2",
                            "chunk_id": 7,
                            "score": 0.5,
                            "text": "a second session answers",
                            "session": {"title": null}
                        },
                        {
                            "session_id": "muse:session-1",
                            "chunk_id": 12,
                            "score": 0.41,
                            "text": "more registry detail",
                            "session": {"title": "Quota ops"}
                        }
                    ]
                }
            }
        })
    }

    #[tokio::test]
    async fn test_search_request_shape_is_the_worker_contract() {
        // Oracle: the atlas-search Worker's POST /v1/search gate
        // contract, as the PM door's atlas leg states it — bearer
        // gate token, JSON {query, k}; cache flags appear only
        // when set, and no user is ever stated (operator scope).
        let client = AtlasClient::new(&target()).unwrap();
        let mut http = MockHttp::serving(done_payload());
        client
            .search(&mut http, "provider quota registry", 10, false, false)
            .await
            .unwrap();
        assert_eq!(http.requests.len(), 1);
        let request = &http.requests[0];
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "https://atlas.example/v1/search");
        assert!(
            request
                .headers
                .contains(&("Authorization".to_string(), "Bearer gate-token".to_string()))
        );
        let body: Json = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body["query"], json!("provider quota registry"));
        assert_eq!(body["k"], json!(10));
        assert!(body.get("no_cache").is_none());
        assert!(body.get("realtime").is_none());
        assert!(body.get("launchpad_user").is_none());

        let mut http = MockHttp::serving(done_payload());
        client.search(&mut http, "q", 3, true, true).await.unwrap();
        let body: Json = serde_json::from_slice(&http.requests[0].body).unwrap();
        assert_eq!(body["no_cache"], json!(true));
        assert_eq!(body["realtime"], json!(true));
    }

    #[tokio::test]
    async fn test_search_groups_the_done_envelope_by_session() {
        // Oracle: the grouped rendering the verb promises — hits
        // keep rank order inside their session group, groups keep
        // first-ranked order, and the reported ceiling/corpora are
        // carried through.
        let client = AtlasClient::new(&target()).unwrap();
        let mut http = MockHttp::serving(done_payload());
        let answer = client
            .search(&mut http, "provider quota registry", 10, false, false)
            .await
            .unwrap();
        assert_eq!(answer.total, 3);
        assert_eq!(answer.effective_ceiling.as_deref(), Some("personal"));
        assert_eq!(answer.effective_corpora, vec!["atlas-core-internal-ops-01"]);
        assert_eq!(answer.groups.len(), 2);
        let first = &answer.groups[0];
        assert_eq!(first.session_id.as_deref(), Some("muse:session-1"));
        assert_eq!(first.title.as_deref(), Some("Quota ops"));
        assert_eq!(first.hits.len(), 2);
        assert_eq!(first.hits[0].chunk_id, Some(11));
        assert_eq!(first.hits[1].chunk_id, Some(12));
        let second = &answer.groups[1];
        assert_eq!(second.session_id.as_deref(), Some("muse:session-2"));
        assert_eq!(second.title, None);
        let rendered = render_text("provider quota registry", &answer);
        assert!(rendered.contains("results=3 ceiling=personal"));
        assert!(rendered.contains("## Quota ops (muse:session-1)"));
        assert!(rendered.contains("[0.93] the quota registry lives here"));
        let rendered_json: Json =
            serde_json::from_str(&render_json("provider quota registry", &answer).unwrap())
                .unwrap();
        assert_eq!(
            rendered_json["groups"][0]["results"][0]["text"],
            json!("the quota registry lives here")
        );
    }

    #[tokio::test]
    async fn test_search_refuses_an_unfinished_answer() {
        // Oracle: the door's rule — a result that is not "done" is
        // never served as if it were the answer.
        let client = AtlasClient::new(&target()).unwrap();
        let mut http = MockHttp::serving(json!({
            "result": {"status": "running", "envelope": {"results": []}}
        }));
        let error = client
            .search(&mut http, "q", 10, false, false)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("did not complete"), "{error}");
    }

    #[tokio::test]
    async fn test_search_surfaces_the_worker_refusal() {
        // Oracle: the Worker's {error: {code, message}} envelope is
        // the refusal's own wording; the caller sees both halves.
        let client = AtlasClient::new(&target()).unwrap();
        let mut http = MockHttp {
            requests: Vec::new(),
            responses: VecDeque::from([HttpResponse {
                status: 401,
                headers: Vec::new(),
                body: serde_json::to_vec(&json!({
                    "error": {"code": "unauthorized", "message": "bad gate token"}
                }))
                .unwrap(),
            }]),
        };
        let error = client
            .search(&mut http, "q", 10, false, false)
            .await
            .unwrap_err();
        let text = format!("{error:#}");
        assert!(text.contains("unauthorized"), "{text}");
        assert!(text.contains("bad gate token"), "{text}");
    }

    #[test]
    fn test_client_refuses_a_missing_token_before_any_call() {
        // Oracle: no token, no call — the error names the two ways
        // to supply one and the vault name it lives under.
        let bare = AtlasTarget {
            url: "https://atlas.example".to_string(),
            token: None,
        };
        let error = AtlasClient::new(&bare).unwrap_err();
        assert!(error.to_string().contains("ID_ATLAS_TOKEN"), "{error}");
        assert!(
            error.to_string().contains("atlas.search-worker-gate-token"),
            "{error}"
        );
    }

    #[test]
    fn test_excerpt_flattens_and_caps() {
        assert_eq!(excerpt("a\n  b\tc"), "a b c");
        let long = "x".repeat(EXCERPT_CHARS + 50);
        let capped = excerpt(&long);
        assert_eq!(capped.chars().count(), EXCERPT_CHARS);
        assert!(capped.ends_with('…'));
    }
}
