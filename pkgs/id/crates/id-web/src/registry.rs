//! The public registry endpoint's read surface (#18467; v2 public
//! registry design `doc/2026-11-27_design_id10712_public_registry_endpoint_v2.md`
//! §9).
//!
//! Read-only routes over the operator's local copies of the registry
//! lists it subscribes to, answered with the shared
//! [`id_sync::registry_view`] model, the same rows and attribution
//! `id registry` prints:
//!
//! - `GET /api/registry/worlds?q=&tag=&occupancy=`: browse (no filters)
//!   or search with the §3 filters, by name then `world_id`, every row
//!   attributed to every served list (§6) and carrying the §7 display
//!   facts.
//! - `GET /api/registry/worlds/{world}`: one world by `world_id` or a
//!   unique prefix, with every served list's standing and policy.
//! - `GET /api/registry/lists`: the served lists' keys, freshness and
//!   policies, and the lists refused as stale with the reason.
//! - `GET /api/registry/counters`: aggregate operation counters.
//!
//! No submission, no accounts and no per-client state: a handler never
//! reads who asked, and the only thing a request changes is one
//! aggregate counter (§9, §5). With no lists wired in, every route
//! answers 404.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};

use id_sync::registry::SignedRegistryList;
use id_sync::registry_view::{self, DetailError, ListView, RefusedList, RegistryFilter};

/// How long answers may be cached, in seconds: the lists change when
/// the operator refreshes its copies, and every row is signed.
const ANSWER_MAX_AGE: &str = "public, max-age=60";

/// Aggregate operation counts since the service started: totals only,
/// never anything about who asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryCounters {
    /// Browse answers (no filter given).
    pub browse: u64,
    /// Search answers (at least one filter given).
    pub search: u64,
    /// Detail answers, found or not.
    pub detail: u64,
    /// List-statement answers.
    pub lists: u64,
}

#[derive(Debug, Default)]
struct Counters {
    browse: AtomicU64,
    search: AtomicU64,
    detail: AtomicU64,
    lists: AtomicU64,
}

impl Counters {
    fn snapshot(&self) -> RegistryCounters {
        RegistryCounters {
            browse: self.browse.load(Ordering::Relaxed),
            search: self.search.load(Ordering::Relaxed),
            detail: self.detail.load(Ordering::Relaxed),
            lists: self.lists.load(Ordering::Relaxed),
        }
    }
}

/// The lists the endpoint serves, the clock it reads, and its
/// aggregate counters.
pub struct RegistryService {
    lists: RwLock<Vec<SignedRegistryList>>,
    clock: fn() -> u64,
    counters: Counters,
}

impl std::fmt::Debug for RegistryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RegistryService")
            .field("counters", &self.counters.snapshot())
            .finish_non_exhaustive()
    }
}

/// A registry service shared between the web routes and whatever
/// refreshes its list copies.
pub type SharedRegistry = Arc<RegistryService>;

fn system_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl RegistryService {
    /// Serve these lists, already verified by the caller, in this order:
    /// the order is the attribution order on every row.
    #[must_use]
    pub fn new(lists: Vec<SignedRegistryList>) -> Self {
        Self::with_clock(lists, system_now)
    }

    /// [`RegistryService::new`] reading the time from `clock`, in Unix
    /// seconds.
    #[must_use]
    pub fn with_clock(lists: Vec<SignedRegistryList>, clock: fn() -> u64) -> Self {
        Self {
            lists: RwLock::new(lists),
            clock,
            counters: Counters::default(),
        }
    }

    /// Replace the served lists with fresher copies.
    pub fn replace_lists(&self, lists: Vec<SignedRegistryList>) {
        *self
            .lists
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = lists;
    }

    /// The aggregate counters so far.
    #[must_use]
    pub fn counters(&self) -> RegistryCounters {
        self.counters.snapshot()
    }

    fn read<T>(&self, answer: impl FnOnce(&[SignedRegistryList], u64) -> T) -> T {
        let lists = self
            .lists
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        answer(&lists, (self.clock)())
    }
}

/// The lists the endpoint serves and refuses, with every policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListsAnswer {
    /// The time the answer was built for, in Unix seconds.
    pub now: u64,
    /// The served lists, in attribution order.
    pub lists: Vec<ListView>,
    /// The lists refused as stale, with the reason.
    pub refused: Vec<RefusedList>,
}

/// Why a detail lookup failed, as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailRefusal {
    /// The reason, in words.
    pub error: String,
    /// The matching keys, when the prefix was ambiguous.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<String>,
}

/// The registry routes, for merging into a router.
pub fn registry_routes() -> Router<Option<SharedRegistry>> {
    Router::new()
        .route("/api/registry/worlds", get(worlds_handler))
        .route("/api/registry/worlds/{world}", get(detail_handler))
        .route("/api/registry/lists", get(lists_handler))
        .route("/api/registry/counters", get(counters_handler))
}

fn cached(answer: impl Serialize) -> Response {
    let mut response = Json(answer).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(ANSWER_MAX_AGE),
    );
    response
}

async fn worlds_handler(
    State(service): State<Option<SharedRegistry>>,
    Query(filter): Query<RegistryFilter>,
) -> Response {
    let Some(service) = service else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let browsing = filter.q.trim().is_empty()
        && filter
            .tag
            .as_deref()
            .is_none_or(|tag| tag.trim().is_empty())
        && filter.occupancy.is_none();
    let counter = if browsing {
        &service.counters.browse
    } else {
        &service.counters.search
    };
    counter.fetch_add(1, Ordering::Relaxed);
    let view = service.read(|lists, now| registry_view::query(lists, &filter, now));
    cached(view)
}

async fn detail_handler(
    State(service): State<Option<SharedRegistry>>,
    Path(world): Path<String>,
) -> Response {
    let Some(service) = service else {
        return StatusCode::NOT_FOUND.into_response();
    };
    service.counters.detail.fetch_add(1, Ordering::Relaxed);
    match service.read(|lists, now| registry_view::detail(lists, &world, now)) {
        Ok(view) => cached(view),
        Err(refusal) => {
            let status = match &refusal {
                DetailError::NotHex(_) => StatusCode::BAD_REQUEST,
                DetailError::NotFound(_) => StatusCode::NOT_FOUND,
                DetailError::Ambiguous { .. } => StatusCode::CONFLICT,
            };
            let matches = match &refusal {
                DetailError::Ambiguous { matches, .. } => matches.clone(),
                _ => Vec::new(),
            };
            (
                status,
                Json(DetailRefusal {
                    error: refusal.to_string(),
                    matches,
                }),
            )
                .into_response()
        }
    }
}

async fn lists_handler(State(service): State<Option<SharedRegistry>>) -> Response {
    let Some(service) = service else {
        return StatusCode::NOT_FOUND.into_response();
    };
    service.counters.lists.fetch_add(1, Ordering::Relaxed);
    let answer = service.read(|lists, now| {
        let (lists, refused) = registry_view::statements(lists, now);
        ListsAnswer {
            now,
            lists,
            refused,
        }
    });
    cached(answer)
}

async fn counters_handler(State(service): State<Option<SharedRegistry>>) -> Response {
    let Some(service) = service else {
        return StatusCode::NOT_FOUND.into_response();
    };
    Json(service.counters()).into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use axum::body::Body;
    use axum::http::Request;
    use ed25519_dalek::SigningKey;
    use tower::ServiceExt as _;

    use id_core::hex::hex_encode;
    use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
    use id_sync::registry::Registry;
    use id_sync::registry_view::{RegistryView, StandingView};

    use super::*;

    const NOW: u64 = 1_763_500_000;

    const fn fixed_now() -> u64 {
        NOW
    }

    const fn much_later() -> u64 {
        NOW + 30 * 24 * 60 * 60
    }

    fn world(seed: u8, name: &str, tags: &[&str], occupancy: Occupancy) -> SignedAnnouncement {
        let key = SigningKey::from_bytes(&[seed; 32]);
        SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id: key.verifying_key().to_bytes(),
                name: name.to_owned(),
                description: format!("{name} world"),
                subject: Subject::Endpoint {
                    node_id: [8; 32],
                    relay: None,
                },
                occupancy,
                tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                visibility: Visibility::Listed,
                issued_at: NOW - 60,
                expires_at: NOW + 3_600,
                seq: 1,
                facts_hash: None,
            },
        )
        .unwrap()
    }

    fn key(seed: u8) -> String {
        hex_encode(
            &SigningKey::from_bytes(&[seed; 32])
                .verifying_key()
                .to_bytes(),
        )
    }

    /// Two fixture lists that disagree: B delists Harbor, which A lists.
    fn lists() -> Vec<SignedRegistryList> {
        let mut a = Registry::new(SigningKey::from_bytes(&[100; 32]), "calm worlds only").unwrap();
        a.include(
            world(1, "Harbor", &["sailing"], Occupancy::HasRoom),
            NOW - 30,
        )
        .unwrap();
        a.include(world(2, "HARBOR", &["fishing"], Occupancy::Full), NOW - 30)
            .unwrap();
        a.include(world(3, "Atlas", &["maps"], Occupancy::NearFull), NOW - 30)
            .unwrap();
        let mut b = Registry::new(SigningKey::from_bytes(&[101; 32]), "anything legal").unwrap();
        b.include(world(3, "Atlas", &["maps"], Occupancy::NearFull), NOW - 20)
            .unwrap();
        b.include(
            world(4, "Quarry", &["sailing"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        b.include(
            world(1, "Harbor", &["sailing"], Occupancy::HasRoom),
            NOW - 20,
        )
        .unwrap();
        let harbor = SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes();
        b.delist(harbor, "spam", NOW - 10).unwrap();
        vec![a.publish(NOW - 5).unwrap(), b.publish(NOW - 5).unwrap()]
    }

    fn service(clock: fn() -> u64) -> SharedRegistry {
        Arc::new(RegistryService::with_clock(lists(), clock))
    }

    fn app(service: Option<SharedRegistry>) -> Router {
        registry_routes().with_state(service)
    }

    async fn get(app: &Router, uri: &str) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let response = app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, headers, body.to_vec())
    }

    fn names(view: &RegistryView) -> Vec<&str> {
        view.rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[tokio::test]
    async fn browse_answers_the_shared_view_with_every_lists_standing() {
        let app = app(Some(service(fixed_now)));
        let (status, headers, body) = get(&app, "/api/registry/worlds").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], ANSWER_MAX_AGE);
        let view: RegistryView = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            view,
            registry_view::query(&lists(), &RegistryFilter::default(), NOW)
        );
        assert_eq!(names(&view), ["Atlas", "HARBOR", "Harbor", "Quarry"]);
        let harbor = view.rows.iter().find(|row| row.world_id == key(1)).unwrap();
        assert!(matches!(
            harbor.attribution[0].standing,
            StandingView::Listed { .. }
        ));
        assert!(matches!(
            &harbor.attribution[1].standing,
            StandingView::Delisted { reason, .. } if reason == "spam"
        ));
        assert_eq!(harbor.lookalikes, [key(2)]);
    }

    #[tokio::test]
    async fn search_applies_the_section_3_filters() {
        let app = app(Some(service(fixed_now)));
        let (status, _, body) = get(
            &app,
            "/api/registry/worlds?q=harbor&tag=Sailing&occupancy=has_room",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let view: RegistryView = serde_json::from_slice(&body).unwrap();
        assert_eq!(names(&view), ["Harbor"]);
        assert_eq!(view.rows[0].tag_hint.as_deref(), Some("sailing"));
        let (status, _, _) = get(&app, "/api/registry/worlds?occupancy=busy").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn detail_answers_one_world_or_says_why_not() {
        let app = app(Some(service(fixed_now)));
        let atlas = key(3);
        let (status, _, body) = get(&app, &format!("/api/registry/worlds/{}", &atlas[..10])).await;
        assert_eq!(status, StatusCode::OK);
        let view: RegistryView = serde_json::from_slice(&body).unwrap();
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.rows[0].world_id, atlas);
        assert_eq!(view.lists.len(), 2);
        let (status, _, body) = get(&app, &format!("/api/registry/worlds/{}", key(9))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let refusal: DetailRefusal = serde_json::from_slice(&body).unwrap();
        assert!(refusal.error.contains("no live, listed world"));
        let (status, _, _) = get(&app, "/api/registry/worlds/not-hex").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn lists_carry_policies_and_stale_copies_are_refused_with_the_reason() {
        let (status, _, body) = get(&app(Some(service(fixed_now))), "/api/registry/lists").await;
        assert_eq!(status, StatusCode::OK);
        let answer: ListsAnswer = serde_json::from_slice(&body).unwrap();
        let policies: Vec<&str> = answer
            .lists
            .iter()
            .map(|list| list.policy.as_str())
            .collect();
        assert_eq!(policies, ["calm worlds only", "anything legal"]);
        assert_eq!(answer.refused, Vec::<RefusedList>::new());

        let stale = app(Some(service(much_later)));
        let (_, _, body) = get(&stale, "/api/registry/lists").await;
        let answer: ListsAnswer = serde_json::from_slice(&body).unwrap();
        assert_eq!(answer.refused.len(), 2);
        assert!(
            answer.refused[0]
                .reason
                .contains("refusing to serve a stale copy")
        );
        let (_, _, body) = get(&stale, "/api/registry/worlds").await;
        let view: RegistryView = serde_json::from_slice(&body).unwrap();
        assert_eq!(view.rows.len(), 0);
    }

    #[tokio::test]
    async fn only_aggregate_counters_are_kept() {
        let service = service(fixed_now);
        let app = app(Some(Arc::clone(&service)));
        get(&app, "/api/registry/worlds").await;
        get(&app, "/api/registry/worlds?q=").await;
        get(&app, "/api/registry/worlds?q=atlas").await;
        get(&app, &format!("/api/registry/worlds/{}", key(3))).await;
        get(&app, "/api/registry/lists").await;
        let (status, _, body) = get(&app, "/api/registry/counters").await;
        assert_eq!(status, StatusCode::OK);
        let counters: RegistryCounters = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            counters,
            RegistryCounters {
                browse: 2,
                search: 1,
                detail: 1,
                lists: 1,
            }
        );
        assert_eq!(service.counters(), counters);
    }

    #[tokio::test]
    async fn replaced_lists_are_served_from_the_next_request() {
        let service = service(fixed_now);
        let app = app(Some(Arc::clone(&service)));
        service.replace_lists(lists()[1..].to_vec());
        let (_, _, body) = get(&app, "/api/registry/worlds").await;
        let view: RegistryView = serde_json::from_slice(&body).unwrap();
        assert_eq!(names(&view), ["Atlas", "Quarry"]);
        assert_eq!(view.lists.len(), 1);
    }

    #[tokio::test]
    async fn every_route_is_absent_without_lists() {
        let app = app(None);
        for uri in [
            "/api/registry/worlds",
            "/api/registry/worlds/ab",
            "/api/registry/lists",
            "/api/registry/counters",
        ] {
            assert_eq!(get(&app, uri).await.0, StatusCode::NOT_FOUND, "{uri}");
        }
    }
}
