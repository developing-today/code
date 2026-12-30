//! The native one-shot HTTPS legs of the hosted signed-object
//! bridge (#3818): `GET /v1/bridge/challenge`,
//! `GET /v1/bridge/heads`, `POST /v1/bridge/push`,
//! `POST /v1/bridge/pull`, and — the B02 revocation publisher
//! (#19800) — `POST /v1/bridge/b02-snapshot`; and, beside them, the
//! log routes (`/v1/log`, #29679) that resume a pull from a consumer
//! group's commit offset.
//!
//! The WebSocket session ([`crate::bridge`]) is the bridge's sync
//! protocol; these are its one-shot counterparts, the routes the
//! hosted worker's `user-do.ts` serves beside it. Each leg is a
//! single call: `heads` reads the hosted store's chain heads,
//! `push` ingests one bounded batch and reports its outcomes,
//! `pull` reads the sync set beyond the caller's per-author
//! positions. A caller that only needs to publish a few events, or
//! to catch up without holding a session open, uses these; the
//! session remains the way to reconcile two live stores.
//!
//! Every leg but `challenge` carries the ID-key proof of the
//! hosted `bridge-auth.ts`: the caller first fetches a fresh
//! single-use nonce from `challenge`, then signs the bridge-auth
//! transcript — binding, nonce, leg, BLAKE3 of the exact body —
//! and sends the nonce and signature as the `x-id-nonce` and
//! `x-id-proof` headers. The nonce is consumed on first use,
//! success or failure, so a proof authorizes exactly one call;
//! this client fetches a fresh one per leg, immediately before
//! signing. The account layer that routes a call to the caller's
//! binding (the front door) is the caller's concern, exactly as
//! with the session's [`crate::bridge::connect`]: a
//! [`BridgeHttp`] implementation may attach whatever headers that
//! layer needs.
//!
//! [`BridgeHttp`] is the transport seam: one request, one
//! response, whole bodies. Production speaks through
//! [`ReqwestHttp`]; tests speak to anything that answers.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signer as _, SigningKey};
use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, HashMap};

use id_store::event_types::{Ingest, Refusal};

use crate::admission::BridgeBatchAdmission;
use crate::bridge::{
    BridgeLimits, BridgeStore, Head, VerifiedBridgeBatchReceipt, auth_transcript, body_hash_hex,
    decode_batch, encode_batch,
};
use crate::federation::slices::b02_key_revocation::{
    RevocationReason, RevocationRecord, RevocationRegistry, RevocationSubject,
};
use crate::hex::hex_encode;

/// One HTTP request: a method, a full URL, headers, and a whole
/// body. The bridge's calls are small and bounded, so nothing
/// streams.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpRequest {
    /// The HTTP method (`GET` or `POST` for the bridge legs, `PUT`
    /// for a pkarr relay publish).
    pub method: String,
    /// The full URL the request goes to.
    pub url: String,
    /// The request headers, in send order.
    pub headers: Vec<(String, String)>,
    /// The exact request body bytes (the proof signs these).
    pub body: Vec<u8>,
}

/// One HTTP response: a status, headers, and a whole body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    /// The HTTP status code.
    pub status: u16,
    /// The response headers, as received.
    pub headers: Vec<(String, String)>,
    /// The exact response body bytes.
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// One header's value, matched case-insensitively, if sent.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// The bridge's HTTP transport seam: carries one whole request
/// and returns the whole response. A transport failure (no route,
/// a reset connection) is an error; an HTTP refusal is a response.
pub trait BridgeHttp {
    /// Carries one request to its response.
    fn request(
        &mut self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse>> + Send;
}

/// The per-request deadline a [`ReqwestHttp`] leg gets by
/// default (#16423): a wedged or hostile endpoint fails closed
/// instead of hanging the CLI forever.
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The connect deadline a [`ReqwestHttp`] leg gets by default
/// (#16423).
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The largest bridge response body [`ReqwestHttp`] will buffer,
/// by default (#16423): the default [`BridgeLimits::max_batch_bytes`]
/// — the pull leg's answer is one encoded batch under that bound —
/// plus a framing allowance for the JSON legs (challenge, heads,
/// push outcomes) and response headers echoed in the body. A larger
/// answer is refused before it is buffered whole.
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 1024 * 1024 + 64 * 1024;

/// The production [`BridgeHttp`]: reqwest over rustls, the same
/// stack the workspace's other HTTPS client (id-worlds) uses.
/// Every request carries a deadline and every response body is
/// read under a byte cap (#16423), so a stalled or hostile
/// endpoint fails closed instead of hanging or OOMing the caller.
#[derive(Debug)]
pub struct ReqwestHttp {
    client: reqwest::Client,
    request_timeout: Duration,
    max_response_bytes: usize,
}

impl ReqwestHttp {
    /// A transport on a default reqwest client, with the default
    /// deadline and response cap.
    pub fn new() -> Result<Self> {
        Self::with_bounds(DEFAULT_REQUEST_TIMEOUT, DEFAULT_MAX_RESPONSE_BYTES)
    }

    /// A transport with an explicit per-request deadline and
    /// response byte cap (tests use this to exercise both bounds
    /// without waiting out the defaults).
    pub fn with_bounds(request_timeout: Duration, max_response_bytes: usize) -> Result<Self> {
        let client = reqwest::Client::builder()
            .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
            .build()
            .context("bridge http client")?;
        Ok(Self {
            client,
            request_timeout,
            max_response_bytes,
        })
    }
}

/// Reads one response body under a byte cap: a declared
/// `Content-Length` over the cap is refused up front, and the
/// streamed read bails the moment the accumulated bytes pass the
/// cap, so an unbounded body is never buffered whole (#16423).
async fn read_body_capped(response: &mut reqwest::Response, cap: usize) -> Result<Vec<u8>> {
    if let Some(declared) = response.content_length() {
        ensure!(
            declared <= cap as u64,
            "bridge http response declares {declared} bytes, over the {cap}-byte cap"
        );
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .context("bridge http response body")?
    {
        ensure!(
            body.len() + chunk.len() <= cap,
            "bridge http response body is over the {cap}-byte cap"
        );
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

impl BridgeHttp for ReqwestHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let mut builder = match request.method.as_str() {
            "GET" => self.client.get(&request.url),
            "POST" => self.client.post(&request.url),
            // The pkarr relay sinks publish with PUT (#10706).
            "PUT" => self.client.put(&request.url),
            other => bail!("bridge http method {other} is not one the legs use"),
        };
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        let mut response = builder
            .timeout(self.request_timeout)
            .body(request.body)
            .send()
            .await
            .context("bridge http request")?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    value.to_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        let body = read_body_capped(&mut response, self.max_response_bytes).await?;
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}

/// A refusal the hosted side named: the leg's HTTP status and the
/// `{error, message}` body every bridge route fails closed with.
#[derive(Debug, thiserror::Error)]
pub enum BridgeHttpError {
    /// The server answered with a non-success status.
    #[error("bridge call refused with HTTP {status} ({code}): {message}")]
    Refused {
        /// The HTTP status code.
        status: u16,
        /// The failure's code (e.g. `bridge_proof_invalid`).
        code: String,
        /// The failure's human-readable message.
        message: String,
    },
}

#[derive(Deserialize)]
struct HttpErrorBody {
    error: String,
    message: String,
}

/// Returns the response when it succeeded, or its named refusal.
pub(crate) fn ensure_success(response: &HttpResponse) -> Result<()> {
    if (200..300).contains(&response.status) {
        return Ok(());
    }
    let (code, message) = match serde_json::from_slice::<HttpErrorBody>(&response.body) {
        Ok(body) => (body.error, body.message),
        Err(_) => (
            "unparseable_error".to_owned(),
            String::from_utf8_lossy(&response.body).into_owned(),
        ),
    };
    Err(BridgeHttpError::Refused {
        status: response.status,
        code,
        message,
    }
    .into())
}

/// The request header asking a signed leg to hand on the next
/// leg's nonce, and the answer header carrying it (#29731).
const WANT_NONCE_HEADER: &str = "x-id-want-nonce";
/// Asks a push leg for the heads of its batch's authors only (#29956).
const HEADS_FOR_HEADER: &str = "x-bridge-heads-for";
/// Asks a pull leg for heads on its last page only (#29894).
const HEADS_AT_END_HEADER: &str = "x-bridge-heads-at-end";
const NEXT_NONCE_HEADER: &str = "x-id-next-nonce";

/// Whether an answer is the server refusing a leg's proof (a stale
/// or replayed nonce, or a bad signature), which it does before the
/// leg acts.
fn is_proof_refusal(response: &HttpResponse) -> bool {
    response.status == 403
        && serde_json::from_slice::<HttpErrorBody>(&response.body)
            .is_ok_and(|body| body.error == "bridge_proof_invalid")
}

/// A minted challenge nonce and its expiry (the server's ISO
/// timestamp, kept as sent — a caller uses the nonce immediately
/// and never needs to read the expiry back).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Challenge {
    /// The single-use nonce, hex.
    pub nonce: String,
    /// When the nonce stops verifying, as an ISO timestamp.
    pub expires_at: String,
}

/// One author's pull position: the sequence number its next
/// wanted event takes (zero pulls from the start of the chain).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullPosition {
    /// The author's key, hex.
    pub author: String,
    /// The sequence number the author's next event takes.
    pub next_seq: u64,
}

impl From<&Head> for PullPosition {
    fn from(head: &Head) -> Self {
        Self {
            author: head.author.clone(),
            next_seq: head.next_seq,
        }
    }
}

/// One pushed event's outcome, as the push leg reports it — the
/// hosted store's ingest record, JSON-shaped (`serializeOutcome`
/// in `user-do.ts`).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PushOutcome {
    /// Stored and applied; `released` lists the waiting events
    /// that became applied because of it, in application order.
    Accepted {
        /// The event's ID, hex.
        id: String,
        /// The released waiting events' IDs, hex.
        released: Vec<String>,
    },
    /// Already held; nothing changed.
    Duplicate {
        /// The event's ID, hex.
        id: String,
    },
    /// The author signed two different events at one sequence
    /// number; the chain is frozen there.
    Fork {
        /// The author's key, hex.
        author: String,
        /// The fork point's sequence number.
        seq: u64,
    },
    /// Held for a dependency; not stored.
    Waiting {
        /// The event's ID, hex.
        id: String,
    },
    /// Refused; nothing changed.
    Refused {
        /// The refusal's reason.
        reason: String,
        /// The refusal's human-readable message.
        message: String,
    },
}

/// What one push did: every event's outcome, in batch order, and
/// the hosted store's heads after the batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushResult {
    /// The batch's outcomes, in the order the events were sent.
    pub outcomes: Vec<PushOutcome>,
    /// The hosted store's chain heads after the ingest.
    pub heads: Vec<Head>,
}

/// What one pull read: one bounded batch of the sync set beyond
/// the caller's positions, whether more remains, and the hosted
/// store's heads as the batch was cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullResult {
    /// The events, in (author, sequence) order.
    pub events: Vec<Vec<u8>>,
    /// More of the sync set remains beyond this batch.
    pub more: bool,
    /// The hosted store's chain heads. Empty on a page with `more`
    /// from a store that leaves its heads out of the header (#29872);
    /// the last page always carries them.
    pub heads: Vec<Head>,
    /// Where the next window starts, on a page with `more` from a
    /// server that pages by window (#31335); `None` from one that
    /// does not.
    pub next_from: Option<String>,
}

/// The longest validity a B02 snapshot may claim (#19800): the
/// publisher re-issues at least daily, so a lost publisher fails
/// closed within a day. Mirrors `B02_SNAPSHOT_MAX_TTL_MS` in the
/// hosted `bridge-admission.ts`.
pub const B02_SNAPSHOT_MAX_TTL_MS: u64 = 24 * 3600 * 1000;

/// The default validity a [`B02SnapshotPublisher`] stamps: half
/// the maximum, so the refresh cadence (half the validity) lands
/// a replacement a full quarter-day before the installed snapshot
/// expires.
pub const B02_SNAPSHOT_DEFAULT_TTL_MS: u64 = 12 * 3600 * 1000;

/// The largest B02 snapshot body the hosted route accepts
/// (`B02_SNAPSHOT_MAX_BYTES` in `bridge-admission.ts`).
pub const B02_SNAPSHOT_MAX_BYTES: usize = 256 * 1024;

/// What one snapshot publish did, as the hosted route reports it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct B02SnapshotReceipt {
    /// Whether this publish installed a new snapshot (an exact
    /// resend of the installed sequence is an idempotent no-op).
    pub installed: bool,
    /// The installed snapshot's sequence after the publish.
    pub sequence: u64,
    /// How many revocation records the installed snapshot carries.
    pub records: usize,
    /// The installed snapshot's expiry, in milliseconds.
    pub expires_at_ms: u64,
}

/// Builds the wire body of one B02 snapshot for
/// `POST /v1/bridge/b02-snapshot`: version-1 snake_case JSON
/// mirroring the native [`RevocationRecord`] fields, records
/// sorted by record ID (the hosted registry canonicalizes the
/// same way), inside a tenant-bound, sequenced, time-boxed
/// envelope. Refuses — before anything is sent — a sequence below
/// 1, a validity window that is empty or longer than
/// [`B02_SNAPSHOT_MAX_TTL_MS`], a record with an inverted
/// interval, and a body over [`B02_SNAPSHOT_MAX_BYTES`].
pub fn b02_snapshot_wire(
    binding_id: &str,
    records: &[RevocationRecord],
    sequence: u64,
    issued_at_ms: u64,
    expires_at_ms: u64,
) -> Result<Vec<u8>> {
    ensure!(sequence >= 1, "B02 snapshot sequence must be at least 1");
    ensure!(
        expires_at_ms > issued_at_ms,
        "B02 snapshot expires_at_ms must be after issued_at_ms"
    );
    ensure!(
        expires_at_ms - issued_at_ms <= B02_SNAPSHOT_MAX_TTL_MS,
        "B02 snapshot validity of {} ms is over the {} ms bound",
        expires_at_ms - issued_at_ms,
        B02_SNAPSHOT_MAX_TTL_MS
    );
    let mut sorted: Vec<&RevocationRecord> = records.iter().collect();
    sorted.sort_by(|left, right| left.record_id.cmp(&right.record_id));
    let wire_records: Vec<serde_json::Value> = sorted
        .iter()
        .map(|record| {
            ensure!(
                record.interval_valid(),
                "revocation {} has an inverted effective interval",
                record.record_id
            );
            let (kind, value) = match &record.subject {
                RevocationSubject::Key(key) => ("key", hex_encode(key)),
                RevocationSubject::Peer(peer) => ("peer", peer.clone()),
            };
            let reason = match record.reason {
                RevocationReason::KeyCompromise => "key_compromise",
                RevocationReason::PeerCompromise => "peer_compromise",
                RevocationReason::AdministrativeDisable => "administrative_disable",
            };
            Ok(serde_json::json!({
                "record_id": record.record_id,
                "subject": { "kind": kind, "value": value },
                "effective_from_ms": record.effective_from,
                "effective_until_ms": record.effective_until,
                "reason": reason,
                "recorded_at_ms": record.recorded_at,
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let body = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "binding_id": binding_id,
        "sequence": sequence,
        "issued_at_ms": issued_at_ms,
        "expires_at_ms": expires_at_ms,
        "records": wire_records,
    }))
    .context("the B02 snapshot body does not serialize")?;
    ensure!(
        body.len() <= B02_SNAPSHOT_MAX_BYTES,
        "B02 snapshot body of {} bytes is over the {}-byte bound",
        body.len(),
        B02_SNAPSHOT_MAX_BYTES
    );
    Ok(body)
}

/// The B02 snapshot publisher's cadence state (#19800): the
/// sequence it will stamp next and when the installed snapshot
/// must be refreshed. Publishing is driven by the caller — on
/// every revocation change, and again when [`Self::refresh_due`]
/// fires (half the validity window after the last successful
/// publish, so a failed refresh still leaves half a window to
/// retry in before admission fails closed at expiry). A failed
/// publish consumes no sequence and moves no deadline: the same
/// publish can simply be retried.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct B02SnapshotPublisher {
    sequence: u64,
    ttl_ms: u64,
    last_published_at_ms: Option<u64>,
}

impl B02SnapshotPublisher {
    /// A publisher stamping snapshots with `ttl_ms` validity,
    /// starting at sequence 1.
    pub fn new(ttl_ms: u64) -> Result<Self> {
        ensure!(
            ttl_ms >= 1 && ttl_ms <= B02_SNAPSHOT_MAX_TTL_MS,
            "B02 snapshot ttl of {ttl_ms} ms is outside 1..={B02_SNAPSHOT_MAX_TTL_MS}"
        );
        Ok(Self {
            sequence: 0,
            ttl_ms,
            last_published_at_ms: None,
        })
    }

    /// A publisher with [`B02_SNAPSHOT_DEFAULT_TTL_MS`] validity.
    #[must_use]
    pub fn with_default_ttl() -> Self {
        Self {
            sequence: 0,
            ttl_ms: B02_SNAPSHOT_DEFAULT_TTL_MS,
            last_published_at_ms: None,
        }
    }

    /// The instant the next refresh is due, if one has published.
    #[must_use]
    pub fn refresh_due_at_ms(&self) -> Option<u64> {
        self.last_published_at_ms
            .map(|issued| issued.saturating_add(self.ttl_ms / 2))
    }

    /// Whether a refresh publish is due at `now_ms`: always true
    /// before the first successful publish.
    #[must_use]
    pub fn refresh_due(&self, now_ms: u64) -> bool {
        self.refresh_due_at_ms().is_none_or(|due| now_ms >= due)
    }

    /// Publishes the registry's current revocations as the next
    /// snapshot: sequence one past the last successful publish,
    /// issued at `now_ms`, expiring `ttl_ms` later. On success the
    /// sequence and refresh deadline advance; on any refusal or
    /// transport error nothing advances.
    pub async fn publish<H: BridgeHttp>(
        &mut self,
        client: &BridgeHttpClient,
        http: &mut H,
        registry: &RevocationRegistry,
        now_ms: u64,
    ) -> Result<B02SnapshotReceipt> {
        let receipt = client
            .publish_b02_snapshot(
                http,
                registry.revocations(),
                self.sequence + 1,
                now_ms,
                now_ms + self.ttl_ms,
            )
            .await?;
        self.sequence = receipt.sequence;
        self.last_published_at_ms = Some(now_ms);
        Ok(receipt)
    }
}

#[derive(Deserialize)]
struct HeadsBody {
    heads: Vec<Head>,
}

#[derive(Deserialize)]
struct PushBody {
    outcomes: Vec<PushOutcome>,
    heads: Vec<Head>,
}

#[derive(Serialize)]
struct PullBody<'a> {
    positions: &'a [PullPosition],
    #[serde(skip_serializing_if = "Option::is_none")]
    max_events: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<&'a str>,
}

/// The native client for the bridge's one-shot HTTPS legs: one
/// binding, one ID key, one hosted store's front-door base URL.
#[derive(Clone)]
pub struct BridgeHttpClient {
    binding_id: String,
    key: SigningKey,
    base: String,
    limits: BridgeLimits,
    admission: Option<Arc<BridgeBatchAdmission>>,
    log_poll_max: Option<usize>,
    // The nonce the last signed leg's answer handed on (#29731),
    // shared by clones: the server keeps one live nonce per
    // binding, so this is one slot too.
    handed_nonce: Arc<std::sync::Mutex<Option<String>>>,
}

impl std::fmt::Debug for BridgeHttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The key never prints.
        f.debug_struct("BridgeHttpClient")
            .field("binding_id", &self.binding_id)
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl BridgeHttpClient {
    /// A client for `binding_id` at the front door's `base_url`
    /// (its origin, e.g. `https://host.example`), proving with
    /// `key` — the ID key the binding record names.
    pub fn new(
        binding_id: impl Into<String>,
        key: SigningKey,
        base_url: impl Into<String>,
    ) -> Self {
        let base = base_url.into();
        Self {
            binding_id: binding_id.into(),
            key,
            base: base.trim_end_matches('/').to_owned(),
            limits: BridgeLimits::default(),
            admission: None,
            log_poll_max: None,
            handed_nonce: Arc::default(),
        }
    }

    /// Attaches the fixed admission pipeline used when the client
    /// commits batches received from HTTP pull.
    #[must_use]
    pub fn with_admission(mut self, admission: Arc<BridgeBatchAdmission>) -> Self {
        self.admission = Some(admission);
        self
    }

    /// Sets the receipt bounds (the push leg also enforces them
    /// on the send side, so an over-bound batch never leaves).
    #[must_use]
    pub fn with_limits(mut self, limits: BridgeLimits) -> Self {
        self.limits = limits;
        self
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    /// The challenge leg: mints the single-use nonce the next
    /// leg's proof signs over. Minting replaces the binding's
    /// previous live nonce, and a nonce is consumed by the first
    /// leg that presents it. The legs below sign with the nonce
    /// the previous leg's answer handed on, and fetch their own
    /// only when there is none (#29731).
    pub async fn challenge<H: BridgeHttp>(&self, http: &mut H) -> Result<Challenge> {
        let response = http
            .request(HttpRequest {
                method: "GET".to_owned(),
                url: self.url("/v1/bridge/challenge"),
                headers: Vec::new(),
                body: Vec::new(),
            })
            .await?;
        ensure_success(&response)?;
        serde_json::from_slice(&response.body).context("the bridge challenge is not its JSON")
    }

    /// The proof headers for one leg over `body` with `nonce`:
    /// the ID key's signature over the bridge-auth transcript
    /// naming this leg.
    fn proof_headers(&self, nonce: String, context: &str, body: &[u8]) -> Vec<(String, String)> {
        let transcript = auth_transcript(&self.binding_id, &nonce, context, &body_hash_hex(body));
        let signature = self.key.sign(&transcript);
        let mut headers = vec![
            ("x-id-nonce".to_owned(), nonce),
            ("x-id-proof".to_owned(), hex_encode(&signature.to_bytes())),
            (WANT_NONCE_HEADER.to_owned(), "1".to_owned()),
        ];
        if context == "pull" {
            // Only the last pull page's heads are read (#29894); a
            // server that knows the hint skips them on the others.
            headers.push((HEADS_AT_END_HEADER.to_owned(), "1".to_owned()));
        }
        headers
    }

    fn take_handed_nonce(&self) -> Option<String> {
        self.handed_nonce
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    /// Keeps the nonce a successful answer handed on, if it
    /// carries a well-formed one. Anything else leaves the slot
    /// empty, so the next leg asks for a challenge.
    fn keep_handed_nonce(&self, response: &HttpResponse) {
        let handed = (response.status == 200)
            .then(|| response.header(NEXT_NONCE_HEADER))
            .flatten()
            .filter(|nonce| nonce.len() == 64 && nonce.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned);
        *self
            .handed_nonce
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = handed;
    }

    /// One signed leg. It signs with the nonce the previous leg's
    /// answer handed on when there is one, and otherwise fetches a
    /// challenge first, so a run of legs costs one round trip each
    /// rather than two (#29731). A handed nonce can go stale (it
    /// expired, or another client of the binding took a challenge
    /// since), and the server then refuses the proof before acting,
    /// so that one refusal is retried once with a fresh challenge. A
    /// server that hands on no nonce simply costs the challenge.
    pub(crate) async fn signed_leg<H: BridgeHttp>(
        &self,
        http: &mut H,
        method: &str,
        path: &str,
        context: &str,
        body: Vec<u8>,
    ) -> Result<HttpResponse> {
        self.signed_leg_with(http, method, path, context, body, &[])
            .await
    }

    /// [`Self::signed_leg`] with unsigned hint headers added to the
    /// request (the proof covers the body, not these).
    async fn signed_leg_with<H: BridgeHttp>(
        &self,
        http: &mut H,
        method: &str,
        path: &str,
        context: &str,
        body: Vec<u8>,
        hints: &[(&str, &str)],
    ) -> Result<HttpResponse> {
        let with_hints = |mut headers: Vec<(String, String)>| {
            headers.extend(
                hints
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
            );
            headers
        };
        let handed = self.take_handed_nonce();
        let reused = handed.is_some();
        let nonce = match handed {
            Some(nonce) => nonce,
            None => self.challenge(http).await?.nonce,
        };
        let mut response = http
            .request(HttpRequest {
                method: method.to_owned(),
                url: self.url(path),
                headers: with_hints(self.proof_headers(nonce, context, &body)),
                body: body.clone(),
            })
            .await?;
        if reused && is_proof_refusal(&response) {
            let nonce = self.challenge(http).await?.nonce;
            response = http
                .request(HttpRequest {
                    method: method.to_owned(),
                    url: self.url(path),
                    headers: with_hints(self.proof_headers(nonce, context, &body)),
                    body,
                })
                .await?;
        }
        self.keep_handed_nonce(&response);
        Ok(response)
    }

    /// The heads leg: the hosted store's chain heads, proven over
    /// an empty body.
    pub async fn heads<H: BridgeHttp>(&self, http: &mut H) -> Result<Vec<Head>> {
        let response = self
            .signed_leg(http, "GET", "/v1/bridge/heads", "heads", Vec::new())
            .await?;
        ensure_success(&response)?;
        let body: HeadsBody = serde_json::from_slice(&response.body)
            .context("the bridge heads are not their JSON")?;
        Ok(body.heads)
    }

    /// The push leg: ingests one batch of events into the hosted
    /// store and reports every event's outcome. The batch is
    /// bound-checked here first, in the hosted codec's terms, so
    /// an over-bound batch is a local error, never a sent call.
    pub async fn push<H: BridgeHttp>(
        &self,
        http: &mut H,
        events: &[Vec<u8>],
    ) -> Result<PushResult> {
        self.push_leg(http, events, false).await
    }

    /// The push leg for a caller that already holds the hosted heads
    /// (#29956): the answer's heads are only those of the batch's
    /// authors, so the server need not read every author's chain on
    /// every batch. A server without the hint answers with every head,
    /// which merges the same way.
    pub async fn push_for_batch<H: BridgeHttp>(
        &self,
        http: &mut H,
        events: &[Vec<u8>],
    ) -> Result<PushResult> {
        self.push_leg(http, events, true).await
    }

    async fn push_leg<H: BridgeHttp>(
        &self,
        http: &mut H,
        events: &[Vec<u8>],
        batch_heads: bool,
    ) -> Result<PushResult> {
        ensure!(
            events.len() <= self.limits.max_batch_events,
            "batch of {} events is over the {}-event bound",
            events.len(),
            self.limits.max_batch_events
        );
        for event in events {
            ensure!(
                event.len() <= self.limits.max_event_bytes,
                "event of {} bytes is over the {}-byte bound",
                event.len(),
                self.limits.max_event_bytes
            );
        }
        let body = encode_batch(events);
        ensure!(
            body.len() <= self.limits.max_batch_bytes,
            "batch of {} bytes is over the {}-byte bound",
            body.len(),
            self.limits.max_batch_bytes
        );
        let hints: &[(&str, &str)] = if batch_heads {
            &[(HEADS_FOR_HEADER, "batch")]
        } else {
            &[]
        };
        let response = self
            .signed_leg_with(http, "POST", "/v1/bridge/push", "push", body, hints)
            .await?;
        ensure_success(&response)?;
        let body: PushBody = serde_json::from_slice(&response.body)
            .context("the bridge push answer is not its JSON")?;
        Ok(PushResult {
            outcomes: body.outcomes,
            heads: body.heads,
        })
    }

    /// The pull leg: reads one bounded batch of the hosted
    /// store's sync set beyond `positions` (an author with no
    /// position is pulled from zero). `max_events` narrows the
    /// batch below the receipt bound when given; the answer's
    /// `more` says whether another pull would read further.
    pub async fn pull<H: BridgeHttp>(
        &self,
        http: &mut H,
        positions: &[PullPosition],
        max_events: Option<u32>,
    ) -> Result<PullResult> {
        self.pull_window(http, positions, max_events, None, None)
            .await
    }

    /// [`Self::pull`] over a window of authors (#31335): `from`
    /// (inclusive) to `until` (exclusive), either open. Inside it
    /// `positions` are the whole truth, an author they leave out being
    /// pulled from zero, so only the window's positions need be sent;
    /// past `until` the page ends with `more`, and
    /// [`PullResult::next_from`] says where the next window starts.
    pub async fn pull_window<H: BridgeHttp>(
        &self,
        http: &mut H,
        positions: &[PullPosition],
        max_events: Option<u32>,
        from: Option<&str>,
        until: Option<&str>,
    ) -> Result<PullResult> {
        let body = serde_json::to_vec(&PullBody {
            positions,
            max_events,
            from,
            until,
        })
        .context("the bridge pull body does not serialize")?;
        let response = self
            .signed_leg(http, "POST", "/v1/bridge/pull", "pull", body)
            .await?;
        ensure_success(&response)?;
        let more = response.header("x-bridge-more") == Some("1");
        // The leg asks for heads only on the last page (#29894), so a
        // page with more may leave them out.
        let events = decode_batch(&response.body, &self.limits)?;
        let heads: Vec<Head> = match response.header("x-bridge-heads") {
            Some(raw) => {
                serde_json::from_str(raw).context("the bridge pull heads header is not its JSON")?
            }
            // A store with many authors leaves its heads out of the header
            // (#29872); the last page reads them from the heads leg.
            None if response.header("x-bridge-heads-omitted") == Some("1") => {
                if more {
                    Vec::new()
                } else {
                    self.heads(http)
                        .await
                        .context("read the heads the pull answer left out")?
                }
            }
            None => bail!("the bridge pull answer carries no heads header"),
        };
        let next_from = response.header("x-bridge-next-from").map(str::to_owned);
        Ok(PullResult {
            events,
            more,
            heads,
            next_from,
        })
    }

    /// The B02 snapshot publish leg (#19800): installs `records`
    /// — the tenant's complete current revocation set, normally
    /// [`RevocationRegistry::revocations`] — as the hosted
    /// tenant's authoritative B02 snapshot under `sequence`,
    /// valid from `issued_at_ms` to `expires_at_ms`. The proof
    /// signs under the distinct `b02-snapshot` context, so an
    /// ordinary batch proof can never be replayed as policy and
    /// this leg's proof authorizes no batch. The snapshot is
    /// bound-checked here first (see [`b02_snapshot_wire`]), so a
    /// malformed snapshot is a local error, never a sent call.
    /// The client key must be the tenant's bound root ID key —
    /// the only publisher the hosted route accepts.
    pub async fn publish_b02_snapshot<H: BridgeHttp>(
        &self,
        http: &mut H,
        records: &[RevocationRecord],
        sequence: u64,
        issued_at_ms: u64,
        expires_at_ms: u64,
    ) -> Result<B02SnapshotReceipt> {
        let body = b02_snapshot_wire(
            &self.binding_id,
            records,
            sequence,
            issued_at_ms,
            expires_at_ms,
        )?;
        let response = self
            .signed_leg(
                http,
                "POST",
                "/v1/bridge/b02-snapshot",
                "b02-snapshot",
                body,
            )
            .await?;
        ensure_success(&response)?;
        serde_json::from_slice(&response.body)
            .context("the bridge b02-snapshot answer is not its JSON")
    }
}

// ----- whole-store push and pull (#15486) ----------------------------

/// The most pull calls one [`pull_all`] makes before it stops: a
/// guard against a hosted store that keeps answering `more`.
pub const MAX_PULLS: usize = 100_000;

/// How many authors' positions one [`pull_all`] page sends (#31335):
/// about 370 KB, well inside the hosted pull body cap of 1 MiB, which
/// every author's positions passed at about 11,000 authors.
pub const PULL_WINDOW_AUTHORS: usize = 4096;

/// What a whole-store transfer did, tallied across its batches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferReport {
    /// Events sent (push) or received (pull).
    pub events: usize,
    /// Calls made to the push or pull leg.
    pub calls: usize,
    /// Stored and applied (including stored but voided).
    pub accepted: usize,
    /// Already held.
    pub duplicate: usize,
    /// Held for a dependency, not stored.
    pub waiting: usize,
    /// Fork proofs: an author signed two events at one sequence.
    pub forks: usize,
    /// Refusals, each as `reason: message`.
    pub refused: Vec<String>,
    /// The hosted store's heads after the last call.
    pub heads: Vec<Head>,
}

impl TransferReport {
    /// Folds `other` into this report; its heads are the newer ones.
    fn add(&mut self, other: &TransferReport) {
        self.events = self.events.saturating_add(other.events);
        self.calls = self.calls.saturating_add(other.calls);
        self.accepted = self.accepted.saturating_add(other.accepted);
        self.duplicate = self.duplicate.saturating_add(other.duplicate);
        self.waiting = self.waiting.saturating_add(other.waiting);
        self.forks = self.forks.saturating_add(other.forks);
        self.refused.extend(other.refused.iter().cloned());
        self.heads.clone_from(&other.heads);
    }

    fn tally_push(&mut self, outcome: &PushOutcome) {
        match outcome {
            PushOutcome::Accepted { .. } => self.accepted = self.accepted.saturating_add(1),
            PushOutcome::Duplicate { .. } => self.duplicate = self.duplicate.saturating_add(1),
            PushOutcome::Waiting { .. } => self.waiting = self.waiting.saturating_add(1),
            PushOutcome::Fork { .. } => self.forks = self.forks.saturating_add(1),
            PushOutcome::Refused { reason, message } => {
                self.refused.push(format!("{reason}: {message}"));
            }
        }
    }

    fn tally_ingest(&mut self, outcome: &Ingest) {
        match outcome {
            Ingest::Accepted { .. } | Ingest::Voided { .. } => {
                self.accepted = self.accepted.saturating_add(1);
            }
            Ingest::Duplicate { .. } => self.duplicate = self.duplicate.saturating_add(1),
            Ingest::Waiting { .. } => self.waiting = self.waiting.saturating_add(1),
            Ingest::Fork { .. } => self.forks = self.forks.saturating_add(1),
            Ingest::Refused(refusal) => self.refused.push(match refusal {
                Refusal::Malformed(message) => format!("malformed: {message}"),
                Refusal::Frozen => "frozen: the event is above its author's fork point".to_owned(),
                Refusal::WaitingFull => {
                    "waiting_full: the author holds as many waiting events as the caps allow"
                        .to_owned()
                }
            }),
        }
    }
}

/// Splits events into batches under the push bounds: a batch
/// closes when the next event would cross the count or the encoded
/// byte bound. An event that cannot fit any batch is an error by
/// name, before anything is sent.
fn push_batches(events: Vec<Vec<u8>>, limits: &BridgeLimits) -> Result<Vec<Vec<Vec<u8>>>> {
    let mut batches = Vec::new();
    let mut batch: Vec<Vec<u8>> = Vec::new();
    // The encoded size: the 4-byte count prefix, then each event's
    // 4-byte length prefix and payload (#14644).
    let mut batch_bytes = 4usize;
    for event in events {
        ensure!(
            event.len() <= limits.max_event_bytes && 4 + 4 + event.len() <= limits.max_batch_bytes,
            "a local event of {} bytes cannot fit the bridge's bounds ({} bytes per event, {} per batch)",
            event.len(),
            limits.max_event_bytes,
            limits.max_batch_bytes
        );
        if !batch.is_empty()
            && (batch.len() >= limits.max_batch_events
                || batch_bytes + 4 + event.len() > limits.max_batch_bytes)
        {
            batches.push(std::mem::take(&mut batch));
            batch_bytes = 4;
        }
        batch_bytes += 4 + event.len();
        batch.push(event);
    }
    if !batch.is_empty() {
        batches.push(batch);
    }
    Ok(batches)
}

/// The author (hex) and sequence number a sync-set key names: the
/// key is the author's 32-byte key, then the big-endian sequence.
fn key_author_seq(key: &[u8]) -> Option<(String, u64)> {
    let author = key.get(0..32)?;
    let seq: [u8; 8] = key.get(32..40)?.try_into().ok()?;
    Some((hex_encode(author), u64::from_be_bytes(seq)))
}

/// Pushes every local event the hosted store has not applied.
///
/// It reads the hosted heads, sends each author's events from the
/// hosted next sequence on, in bounded batches, and tallies the
/// outcomes. A re-sent event is a duplicate, never a second copy,
/// so a push that stopped part way is safe to run again.
///
/// A sync-set event the local store lists but has no bytes for is
/// never skipped silently: the push fails, naming the ids it could
/// not send, rather than report a complete success that left the
/// hosted store short of the local index (#20206).
/// Replace or add each of `fresh` in `heads` by author, keeping the
/// author order.
fn merge_heads(heads: &mut Vec<Head>, fresh: Vec<Head>) {
    for head in fresh {
        match heads.iter_mut().find(|known| known.author == head.author) {
            Some(known) => *known = head,
            None => heads.push(head),
        }
    }
    heads.sort_by(|a, b| a.author.cmp(&b.author));
}

pub async fn push_all<S: BridgeStore, H: BridgeHttp>(
    client: &BridgeHttpClient,
    http: &mut H,
    store: &S,
) -> Result<TransferReport> {
    let hosted = client.heads(http).await.context("read the hosted heads")?;
    let hosted_next: HashMap<&str, u64> = hosted
        .iter()
        .map(|head| (head.author.as_str(), head.next_seq))
        .collect();
    let mut events = Vec::new();
    let mut missing = Vec::new();
    for (key, id) in store.bridge_sync_entries()? {
        let Some((author, seq)) = key_author_seq(&key) else {
            continue;
        };
        if seq < hosted_next.get(author.as_str()).copied().unwrap_or(0) {
            continue;
        }
        if let Some(bytes) = store.bridge_event_bytes(&id)? {
            events.push(bytes);
        } else {
            missing.push(hex_encode(&id));
        }
    }
    let mut report = TransferReport {
        heads: hosted.clone(),
        ..TransferReport::default()
    };
    for batch in push_batches(events, &client.limits)? {
        let pushed = client
            .push_for_batch(http, &batch)
            .await
            .context("push a batch")?;
        report.calls += 1;
        report.events += batch.len();
        for outcome in &pushed.outcomes {
            report.tally_push(outcome);
        }
        // Each answer names the heads it read; the rest stand as the
        // heads leg read them (#29956).
        merge_heads(&mut report.heads, pushed.heads);
    }
    ensure!(
        missing.is_empty(),
        "{} indexed event(s) hold no bytes and would not be pushed: {}",
        missing.len(),
        missing.join(", ")
    );
    Ok(report)
}

/// Pulls everything the hosted store holds beyond the local heads
/// into `store`.
///
/// It reads one bounded batch per call until the hosted side reports
/// nothing more. Positions advance past every event
/// received, applied or not, so an event that waits locally is not
/// pulled again; a call that reports more but advances nothing is
/// an error rather than a loop.
pub async fn pull_all<S: BridgeStore, H: BridgeHttp>(
    client: &BridgeHttpClient,
    http: &mut H,
    store: &mut S,
    now_ms: u64,
) -> Result<TransferReport> {
    pull_all_windowed(client, http, store, now_ms, PULL_WINDOW_AUTHORS).await
}

/// [`pull_all`] with `window` authors' positions a page (#31335). A
/// server that names no next window is pulled with every position, as
/// before.
async fn pull_all_windowed<S: BridgeStore, H: BridgeHttp>(
    client: &BridgeHttpClient,
    http: &mut H,
    store: &mut S,
    now_ms: u64,
    window: usize,
) -> Result<TransferReport> {
    let window = window.max(1);
    let admission = client
        .admission
        .as_deref()
        .context("native Bridge HTTP pull requires a configured admission pipeline")?;
    let mut positions: BTreeMap<String, u64> = store
        .bridge_heads()?
        .into_iter()
        .map(|head| (head.author, head.next_seq))
        .collect();
    let mut report = TransferReport::default();
    // Where this page's window starts; `windowed` turns off for a
    // server that does not page by window.
    let mut from: Option<String> = None;
    let mut windowed = true;
    loop {
        ensure!(
            report.calls < MAX_PULLS,
            "the hosted store still reports more after {MAX_PULLS} pulls"
        );
        let in_window = |author: &String| from.as_ref().is_none_or(|f| author >= f);
        let mut list: Vec<PullPosition> = Vec::new();
        let mut until: Option<String> = None;
        for (author, next_seq) in positions.iter().filter(|(author, _)| in_window(author)) {
            if windowed && list.len() == window {
                until = Some(author.clone());
                break;
            }
            list.push(PullPosition {
                author: author.clone(),
                next_seq: *next_seq,
            });
        }
        let window_from = if windowed { from.clone() } else { None };
        let pulled = client
            .pull_window(http, &list, None, window_from.as_deref(), until.as_deref())
            .await
            .context("pull a batch")?;
        report.calls += 1;
        report.events += pulled.events.len();
        report.heads = pulled.heads;
        let peer_id = client
            .base
            .strip_prefix("https://")
            .filter(|peer| !peer.is_empty())
            .context("Bridge HTTP pull requires a TLS-authenticated HTTPS peer")?;
        let wire_batch = encode_batch(&pulled.events);
        let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
            &client.binding_id,
            peer_id,
            "http/pull",
            &wire_batch,
        );
        let outcome = admission.admit(
            store,
            &receipt,
            &client.binding_id,
            "http/pull",
            &wire_batch,
            now_ms,
        )?;
        for outcome in outcome.ingest {
            report.tally_ingest(&outcome);
        }
        let mut advanced = false;
        for bytes in &pulled.events {
            // A malformed event was refused above; it names no
            // position to advance.
            let Ok(event) = id_store::chain::decode(bytes) else {
                continue;
            };
            let author = hex_encode(event.header.verifying_key.as_bytes());
            let next = u64::from(event.header.seq_num).saturating_add(1);
            let position = positions.entry(author).or_insert(0);
            if next > *position {
                *position = next;
                advanced = true;
            }
        }
        if !pulled.more {
            return Ok(report);
        }
        match pulled.next_from {
            Some(next) if windowed => {
                // A page may send nothing and only end its window; it
                // must then move the window on.
                ensure!(
                    advanced || from.as_ref().is_none_or(|f| next > *f),
                    "the hosted pull named no later window and sent nothing past the local positions"
                );
                from = Some(next);
            }
            _ => {
                ensure!(
                    advanced || (windowed && until.is_some()),
                    "the hosted pull reported more events but sent none past the local positions"
                );
                if windowed && until.is_some() {
                    // A server that ignores windows paged every author
                    // with only this window's positions; pull the rest
                    // with every position.
                    windowed = false;
                }
                from = None;
            }
        }
    }
}

// ----- resume from the bridge log's offset (#29679, #22870 slice 5) ---
//
// The hosted worker numbers every tenant's bridge log in commit order
// and keeps consumer groups over it (`log-routes.ts`,
// `log-consumers.ts`). A peer that has followed the log resumes with
// "everything after offset N" instead of sending one position per
// author. The log routes ride the front door's bearer credential
// alone: every entry still carries its own signature and passes the
// same admission pipeline as a pull, so they carry no bridge proof.

/// The hosted log's head offset and whether its commit order has
/// been numbered yet (`GET /v1/log`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct LogHead {
    /// The highest offset the log has assigned (0 when empty).
    pub head: u64,
    /// The commit order is numbered; polls are served.
    pub ready: bool,
}

/// One consumer group as the hosted log reports it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct LogGroup {
    /// The group's name.
    pub group: String,
    /// The last offset the group committed.
    pub committed: u64,
    /// The log's head offset when the state was read.
    pub head: u64,
    /// Offsets between the commit and the head.
    pub lag: u64,
    /// The member holding the live lease, if any.
    pub lease_holder: Option<String>,
    /// When that lease expires, in ms since the epoch.
    pub lease_until: Option<u64>,
}

/// One leased log entry: a stored event with its signed bytes, or a
/// fork, which carries none (its conflict report has the proof).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    /// The entry's offset in commit order.
    pub offset: u64,
    /// `event` or `fork`.
    pub kind: String,
    /// The author's key, hex.
    pub author: String,
    /// The author's sequence number.
    pub seq: u64,
    /// The event's signed bytes; `None` for a fork.
    pub bytes: Option<Vec<u8>>,
}

/// What one poll of a consumer group answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogPoll {
    /// A range of offsets is leased to this member until `until`.
    Leased {
        /// The lease's id, which the commit must name.
        lease_id: String,
        /// The first leased offset.
        from: u64,
        /// The last leased offset.
        to: u64,
        /// When the lease expires, in ms since the epoch.
        until: u64,
        /// The leased entries, in offset order.
        entries: Vec<LogEntry>,
    },
    /// Nothing lies after the group's commit.
    CaughtUp {
        /// The group's commit.
        committed: u64,
        /// The log's head.
        head: u64,
    },
    /// Another member holds the live lease.
    Busy {
        /// The member holding it.
        holder: String,
        /// When its lease expires, in ms since the epoch.
        until: u64,
    },
    /// The commit order is still being numbered; retry later.
    NotReady,
    /// No group of that name exists.
    UnknownGroup,
}

/// What one commit of a leased range answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogCommit {
    /// The group's commit moved to `committed`.
    Committed {
        /// The new commit.
        committed: u64,
    },
    /// The lease expired or another member took the range; the
    /// entries are delivered again on the next poll.
    LeaseLost,
    /// `to` lay outside the leased range.
    OutOfRange {
        /// The leased range's first offset.
        from: u64,
        /// The leased range's last offset.
        to: u64,
    },
    /// No group of that name exists.
    UnknownGroup,
}

/// The default lease a poll asks for: the hosted default.
pub const DEFAULT_LOG_LEASE_MS: u64 = 30_000;

/// The most entries one poll may ask for when it carries bytes
/// (`MAX_POLL_WITH_BYTES` in `log-routes.ts`).
pub const MAX_LOG_POLL: usize = 64;

/// How many entries a poll asks for by default: as many
/// largest-size events as fit one [`DEFAULT_MAX_RESPONSE_BYTES`]
/// answer once base64 and the JSON around each entry are counted.
/// A poll must fit on the first try, because a member that polls
/// again while it holds the lease gets the same range back.
#[must_use]
pub fn log_poll_max(limits: &BridgeLimits, max_response_bytes: usize) -> usize {
    let per_entry = limits
        .max_event_bytes
        .div_ceil(3)
        .saturating_mul(4)
        .saturating_add(512);
    (max_response_bytes.saturating_sub(4096) / per_entry).clamp(1, MAX_LOG_POLL)
}

/// The hosted `GROUP_ID` rule: lowercase, 1 to 64 characters.
fn check_log_group(group: &str) -> Result<()> {
    let ok = !group.is_empty()
        && group.len() <= 64
        && group
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && group
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b":._-".contains(&b));
    ensure!(ok, "log group {group:?} is not a valid group name");
    Ok(())
}

/// The hosted `MEMBER_ID` rule: 1 to 128 characters.
fn check_log_member(member: &str) -> Result<()> {
    let ok = !member.is_empty()
        && member.len() <= 128
        && member
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && member
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b":._-".contains(&b));
    ensure!(ok, "log member {member:?} is not a valid member id");
    Ok(())
}

/// The named refusal code of a failed response, if it carries one.
fn refusal_code(response: &HttpResponse) -> Option<String> {
    serde_json::from_slice::<HttpErrorBody>(&response.body)
        .ok()
        .map(|body| body.error)
}

#[derive(Deserialize)]
struct GroupBody {
    group: Option<LogGroup>,
}

#[derive(Deserialize)]
struct PollEntryBody {
    offset: u64,
    kind: String,
    author: String,
    seq: u64,
    #[serde(default)]
    bytes: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum PollBody {
    Leased {
        lease_id: String,
        from: u64,
        to: u64,
        until: u64,
        entries: Vec<PollEntryBody>,
    },
    CaughtUp {
        committed: u64,
        head: u64,
    },
    Busy {
        holder: String,
        until: u64,
    },
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CommitBody {
    Committed { committed: u64 },
    LeaseLost,
    OutOfRange { from: u64, to: u64 },
}

impl BridgeHttpClient {
    /// Sets how many entries [`pull_from_offset`] asks for per poll
    /// (clamped to 1..=[`MAX_LOG_POLL`]). The default,
    /// [`log_poll_max`] over the receipt bounds, always fits the
    /// default transport's response cap.
    #[must_use]
    pub fn with_log_poll_max(mut self, max: usize) -> Self {
        self.log_poll_max = Some(max.clamp(1, MAX_LOG_POLL));
        self
    }

    fn log_poll_limit(&self) -> usize {
        self.log_poll_max
            .unwrap_or_else(|| log_poll_max(&self.limits, DEFAULT_MAX_RESPONSE_BYTES))
    }

    /// The log head leg: the head offset and whether polls are served.
    pub async fn log_head<H: BridgeHttp>(&self, http: &mut H) -> Result<LogHead> {
        let response = http
            .request(HttpRequest {
                method: "GET".to_owned(),
                url: self.url("/v1/log"),
                headers: Vec::new(),
                body: Vec::new(),
            })
            .await?;
        ensure_success(&response)?;
        serde_json::from_slice(&response.body).context("the log head is not its JSON")
    }

    /// Creates `group` reading after offset `from`; an existing group
    /// is left as it is. Returns whether it was created, and the
    /// group's state.
    pub async fn create_log_group<H: BridgeHttp>(
        &self,
        http: &mut H,
        group: &str,
        from: u64,
    ) -> Result<(bool, Option<LogGroup>)> {
        check_log_group(group)?;
        let response = http
            .request(HttpRequest {
                method: "PUT".to_owned(),
                url: self.url(&format!("/v1/log/groups/{group}")),
                headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                body: serde_json::to_vec(&serde_json::json!({ "from": from }))?,
            })
            .await?;
        ensure_success(&response)?;
        let body: GroupBody = serde_json::from_slice(&response.body)
            .context("the log group answer is not its JSON")?;
        Ok((response.status == 201, body.group))
    }

    /// Leases the next range of `group` to `member` for `lease_ms`.
    pub async fn poll_log<H: BridgeHttp>(
        &self,
        http: &mut H,
        group: &str,
        member: &str,
        max: usize,
        lease_ms: u64,
    ) -> Result<LogPoll> {
        check_log_group(group)?;
        check_log_member(member)?;
        let response = http
            .request(HttpRequest {
                method: "POST".to_owned(),
                url: self.url(&format!("/v1/log/groups/{group}/poll")),
                headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                body: serde_json::to_vec(&serde_json::json!({
                    "member": member,
                    "max": max.clamp(1, MAX_LOG_POLL),
                    "lease_ms": lease_ms,
                }))?,
            })
            .await?;
        match (response.status, refusal_code(&response).as_deref()) {
            (404, Some("unknown_group")) => return Ok(LogPoll::UnknownGroup),
            (503, Some("log_not_ready")) => return Ok(LogPoll::NotReady),
            (200 | 409, _) => {}
            _ => ensure_success(&response)?,
        }
        let body: PollBody = serde_json::from_slice(&response.body)
            .context("the log poll answer is not its JSON")?;
        Ok(match body {
            PollBody::Leased {
                lease_id,
                from,
                to,
                until,
                entries,
            } => {
                use base64::Engine as _;
                let mut out = Vec::with_capacity(entries.len());
                for entry in entries {
                    let bytes = match entry.bytes {
                        Some(text) => Some(
                            base64::engine::general_purpose::STANDARD
                                .decode(text)
                                .with_context(|| {
                                    format!("log entry {} bytes are not base64", entry.offset)
                                })?,
                        ),
                        None => None,
                    };
                    out.push(LogEntry {
                        offset: entry.offset,
                        kind: entry.kind,
                        author: entry.author,
                        seq: entry.seq,
                        bytes,
                    });
                }
                LogPoll::Leased {
                    lease_id,
                    from,
                    to,
                    until,
                    entries: out,
                }
            }
            PollBody::CaughtUp { committed, head } => LogPoll::CaughtUp { committed, head },
            PollBody::Busy { holder, until } => LogPoll::Busy { holder, until },
        })
    }

    /// Commits `group` through offset `to` under the lease `lease_id`.
    pub async fn commit_log<H: BridgeHttp>(
        &self,
        http: &mut H,
        group: &str,
        member: &str,
        lease_id: &str,
        to: u64,
    ) -> Result<LogCommit> {
        check_log_group(group)?;
        check_log_member(member)?;
        let response = http
            .request(HttpRequest {
                method: "POST".to_owned(),
                url: self.url(&format!("/v1/log/groups/{group}/commit")),
                headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                body: serde_json::to_vec(&serde_json::json!({
                    "member": member,
                    "lease_id": lease_id,
                    "to": to,
                }))?,
            })
            .await?;
        match (response.status, refusal_code(&response).as_deref()) {
            (404, Some("unknown_group")) => return Ok(LogCommit::UnknownGroup),
            (200 | 409, _) => {}
            _ => ensure_success(&response)?,
        }
        let body: CommitBody = serde_json::from_slice(&response.body)
            .context("the log commit answer is not its JSON")?;
        Ok(match body {
            CommitBody::Committed { committed } => LogCommit::Committed { committed },
            CommitBody::LeaseLost => LogCommit::LeaseLost,
            CommitBody::OutOfRange { from, to } => LogCommit::OutOfRange { from, to },
        })
    }
}

/// Why [`pull_from_offset`] could not use the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogFallback {
    /// The group does not exist yet.
    UnknownGroup,
    /// The commit order is still being numbered.
    NotReady,
    /// Another member holds the group's lease.
    Busy {
        /// The member holding it.
        holder: String,
    },
    /// The hosted store serves no log routes.
    NoLogRoutes,
}

/// How [`pull_from_offset`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OffsetPull {
    /// The group is caught up at `committed`.
    CaughtUp {
        /// What the polls received, tallied.
        report: TransferReport,
        /// The group's commit after the last batch.
        committed: u64,
        /// Leases that expired before their commit; their entries
        /// were delivered again, which admission treats as
        /// duplicates.
        redelivered: usize,
    },
    /// The log could not be used; nothing was polled after the
    /// reason arose, and `report` holds what came before it.
    Fallback {
        /// Why.
        reason: LogFallback,
        /// What the polls received before the reason arose.
        report: TransferReport,
    },
}

/// Pulls `group`'s entries after its commit into `store` through
/// the admission pipeline, committing each leased range only after
/// the store holds it.
///
/// Delivery is at least once: a crash or an expired lease between
/// ingest and commit delivers the range again, and admission answers
/// the repeats as duplicates. The cursor lives on the hosted side,
/// so a peer that restarts resumes from its group's commit with no
/// local state beyond the group's name.
pub async fn pull_from_offset<S: BridgeStore, H: BridgeHttp>(
    client: &BridgeHttpClient,
    http: &mut H,
    store: &mut S,
    group: &str,
    member: &str,
    now_ms: u64,
) -> Result<OffsetPull> {
    let admission = client
        .admission
        .as_deref()
        .context("native Bridge log pull requires a configured admission pipeline")?;
    let peer_id = client
        .base
        .strip_prefix("https://")
        .filter(|peer| !peer.is_empty())
        .context("Bridge log pull requires a TLS-authenticated HTTPS peer")?
        .to_owned();
    let max = client.log_poll_limit();
    let mut report = TransferReport::default();
    let mut redelivered = 0usize;
    loop {
        ensure!(
            report.calls < MAX_PULLS,
            "the hosted log still has entries after {MAX_PULLS} polls"
        );
        let polled = match client
            .poll_log(http, group, member, max, DEFAULT_LOG_LEASE_MS)
            .await
        {
            Ok(polled) => polled,
            Err(err) => {
                let missing = err.downcast_ref::<BridgeHttpError>().is_some_and(|e| {
                    matches!(e, BridgeHttpError::Refused { status: 404, code, .. } if code == "not_found")
                });
                if missing && report.calls == 0 {
                    return Ok(OffsetPull::Fallback {
                        reason: LogFallback::NoLogRoutes,
                        report,
                    });
                }
                return Err(err.context("poll the hosted log"));
            }
        };
        report.calls += 1;
        let (lease_id, to, entries) = match polled {
            LogPoll::Leased {
                lease_id,
                to,
                entries,
                ..
            } => (lease_id, to, entries),
            LogPoll::CaughtUp { committed, .. } => {
                return Ok(OffsetPull::CaughtUp {
                    report,
                    committed,
                    redelivered,
                });
            }
            LogPoll::Busy { holder, .. } => {
                return Ok(OffsetPull::Fallback {
                    reason: LogFallback::Busy { holder },
                    report,
                });
            }
            LogPoll::NotReady => {
                return Ok(OffsetPull::Fallback {
                    reason: LogFallback::NotReady,
                    report,
                });
            }
            LogPoll::UnknownGroup => {
                return Ok(OffsetPull::Fallback {
                    reason: LogFallback::UnknownGroup,
                    report,
                });
            }
        };
        let mut events = Vec::with_capacity(entries.len());
        for entry in entries {
            match (entry.kind.as_str(), entry.bytes) {
                ("event", Some(bytes)) => events.push(bytes),
                ("event", None) => bail!(
                    "log entry {} names an event the hosted store did not return",
                    entry.offset
                ),
                // A fork carries no bytes; its conflict report has
                // the proof.
                _ => {}
            }
        }
        report.events += events.len();
        if !events.is_empty() {
            let wire_batch = encode_batch(&events);
            let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
                &client.binding_id,
                &peer_id,
                "http/log",
                &wire_batch,
            );
            let outcome = admission.admit(
                store,
                &receipt,
                &client.binding_id,
                "http/log",
                &wire_batch,
                now_ms,
            )?;
            for outcome in outcome.ingest {
                report.tally_ingest(&outcome);
            }
        }
        match client
            .commit_log(http, group, member, &lease_id, to)
            .await?
        {
            LogCommit::Committed { .. } => {}
            LogCommit::LeaseLost => redelivered += 1,
            LogCommit::OutOfRange { from, to } => {
                bail!("the hosted log refused a commit outside its lease {from}..={to}")
            }
            LogCommit::UnknownGroup => {
                return Ok(OffsetPull::Fallback {
                    reason: LogFallback::UnknownGroup,
                    report,
                });
            }
        }
    }
}

/// Which path a [`pull_hosted`] took.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostedPullPath {
    /// The group's log offset; the group now stands at `committed`.
    Log {
        /// The group's commit.
        committed: u64,
    },
    /// Per-author positions, because the log could not be used.
    PerAuthor {
        /// Why the log was not used.
        reason: LogFallback,
        /// Whether the group was created at the log head read just
        /// before the per-author pull, so the next pull resumes from
        /// the log.
        group_created: bool,
    },
}

/// What a [`pull_hosted`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedPull {
    /// What was received, over both paths.
    pub report: TransferReport,
    /// The path that finished the pull.
    pub path: HostedPullPath,
}

/// Pulls the hosted store into `store`, from `group`'s log offset
/// when it can and by per-author positions ([`pull_all`]) otherwise.
///
/// When the group does not exist yet, the log head is read first,
/// then the per-author pull runs, then the group is created at that
/// head. Every entry at or below the head was committed before the
/// read, so the per-author pull already holds it; entries after it
/// are read again from the log, where admission answers any repeat
/// as a duplicate. A busy group or an unnumbered log leaves the group
/// alone and falls back for this pull only.
pub async fn pull_hosted<S: BridgeStore, H: BridgeHttp>(
    client: &BridgeHttpClient,
    http: &mut H,
    store: &mut S,
    group: &str,
    member: &str,
    now_ms: u64,
) -> Result<HostedPull> {
    let (reason, mut report) =
        match pull_from_offset(client, http, store, group, member, now_ms).await? {
            OffsetPull::CaughtUp {
                report, committed, ..
            } => {
                return Ok(HostedPull {
                    report,
                    path: HostedPullPath::Log { committed },
                });
            }
            OffsetPull::Fallback { reason, report } => (reason, report),
        };
    let head = if reason == LogFallback::UnknownGroup {
        let head = client
            .log_head(http)
            .await
            .context("read the hosted log head")?;
        head.ready.then_some(head.head)
    } else {
        None
    };
    let pulled = pull_all(client, http, store, now_ms).await?;
    report.add(&pulled);
    let group_created = match head {
        Some(head) => client.create_log_group(http, group, head).await?.0,
        None => false,
    };
    Ok(HostedPull {
        report,
        path: HostedPullPath::PerAuthor {
            reason,
            group_created,
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    use std::sync::{Arc, Mutex};

    use ed25519_dalek::{Signature as DalekSignature, Verifier as _, VerifyingKey};
    use p2panda_core::SigningKey as PandaSigningKey;

    use id_core::waiting::WaitingLimits;
    use id_events::event_store::EventStore;
    use id_store::chain::{ChainExt, sign};
    use id_store::event_types::{Ingest, Refusal};

    use crate::admission::BridgeBatchAdmission;
    use crate::bridge::VerifiedBridgeBatchReceipt;
    use crate::federation::slices::b02_key_revocation::RevocationRegistry;
    use crate::hex::hex_to_array;
    use id_store::range::{Id, Key};

    const BINDING: &str = "binding-1";
    const BASE: &str = "https://mirror";
    // A fixed nonzero clock keeps the test transport deterministic.
    const NOW_MS: u64 = 1_000;
    const NONCE_TTL_MS: u64 = 5 * 60 * 1000;

    // ----- fixtures (the bridge.rs fixtures' shape) --------------

    fn dalek_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn message_ext() -> ChainExt {
        ChainExt {
            kind: "message".to_owned(),
            group: None,
            after: vec![],
            tag: None,
            document: None,
            removes: None,
            note: None,
            link: None,
            checkpoint: None,
            rotation: None,
            chat: None,
            anchor: None,
            thread: None,
        }
    }

    /// A signed chain of `count` events by the author with `seed`.
    fn make_events(seed: u8, count: u64) -> Vec<Vec<u8>> {
        let key = PandaSigningKey::from_bytes(&[seed; 32]);
        let mut out = Vec::new();
        let mut backlink = None;
        for seq in 0..count {
            let event = sign(
                &key,
                p2panda_core::SeqNum::try_from(seq).unwrap(),
                backlink,
                None,
                message_ext(),
            )
            .unwrap();
            backlink = Some(event.id);
            out.push(event.bytes);
        }
        out
    }

    fn author_hex(seed: u8) -> String {
        let key = PandaSigningKey::from_bytes(&[seed; 32]);
        hex_encode(key.verifying_key().as_bytes())
    }

    fn client(seed: u8) -> BridgeHttpClient {
        BridgeHttpClient::new(BINDING, dalek_key(seed), BASE).with_admission(Arc::new(
            BridgeBatchAdmission::memory(BINDING, Arc::new(Mutex::new(RevocationRegistry::new()))),
        ))
    }

    // ----- the mirror: the hosted routes, in memory ---------------
    //
    // The user-do bridge routes transcribed against a native
    // EventStore: the challenge mints one live nonce, every other
    // leg verifies and consumes it before acting, push ingests
    // through the same store seam the dialer uses, pull cuts the
    // sync set at the caller's positions. Outcomes serialize
    // exactly as `serializeOutcome` shapes them.

    struct MirrorDo {
        store: EventStore,
        limits: BridgeLimits,
        bound_key: VerifyingKey,
        nonce: Option<(String, u64)>,
        nonce_counter: u64,
        seen: Vec<String>,
        b02_bodies: Vec<Vec<u8>>,
        // The bridge log (#29679): (author, seq) in commit order,
        // offset = index + 1, and its consumer groups.
        log: Vec<(String, u64)>,
        log_ready: bool,
        log_routes: bool,
        groups: BTreeMap<String, MirrorGroup>,
        lease_counter: u64,
        lose_next_commit: bool,
        // Leave the heads out of pull answers, as a store with many
        // authors does (#29872).
        omit_heads: bool,
        // A push asked for its batch's heads only (#29956).
        batch_heads_asked: bool,
        // Honour the heads-at-end hint, as a current server does (#29894).
        heads_at_end: bool,
        // Hand on the next leg's nonce when asked (#29731); off, the
        // mirror is a server from before nonce chaining.
        hands_nonces: bool,
        // Page pulls by author window (#31335); off, the mirror is a
        // server from before windows.
        windows: bool,
        _dir: tempfile::TempDir,
    }

    #[derive(Default)]
    struct MirrorGroup {
        committed: u64,
        // (lease id, member, from, to)
        lease: Option<(String, String, u64, u64)>,
    }

    impl MirrorDo {
        fn new(bound_seed: u8) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = EventStore::open(dir.path(), WaitingLimits::default(), NOW_MS).unwrap();
            Self {
                store,
                limits: BridgeLimits::default(),
                bound_key: dalek_key(bound_seed).verifying_key(),
                nonce: None,
                nonce_counter: 0,
                seen: Vec::new(),
                b02_bodies: Vec::new(),
                log: Vec::new(),
                log_ready: true,
                log_routes: true,
                groups: BTreeMap::new(),
                lease_counter: 0,
                lose_next_commit: false,
                omit_heads: false,
                batch_heads_asked: false,
                heads_at_end: false,
                hands_nonces: false,
                windows: true,
                _dir: dir,
            }
        }

        /// Stores `events` as the hosted ingest would and numbers
        /// each accepted one in the log.
        fn seed(&mut self, events: &[Vec<u8>]) {
            let wire = encode_batch(events);
            let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
                BINDING,
                "seed",
                "http/push",
                &wire,
            );
            let outcomes = self
                .store
                .bridge_ingest_verified(events, &receipt, BINDING, "http/push", &wire, NOW_MS)
                .unwrap();
            for (bytes, outcome) in events.iter().zip(&outcomes) {
                if matches!(outcome, Ingest::Accepted { .. }) {
                    let event = id_store::chain::decode(bytes).unwrap();
                    self.log.push((
                        hex_encode(event.header.verifying_key.as_bytes()),
                        u64::from(event.header.seq_num),
                    ));
                }
            }
        }

        fn bytes_at(&self, author: &str, seq: u64) -> Option<Vec<u8>> {
            for (key, id) in self.store.bridge_sync_entries().unwrap() {
                if hex_encode(&key[0..32]) == author
                    && u64::from_be_bytes(key[32..40].try_into().unwrap()) == seq
                {
                    return self.store.bridge_event_bytes(&id).unwrap();
                }
            }
            None
        }

        fn group_json(&self, name: &str) -> serde_json::Value {
            let g = &self.groups[name];
            let head = self.log.len() as u64;
            serde_json::json!({
                "group": name,
                "committed": g.committed,
                "head": head,
                "lag": head.saturating_sub(g.committed),
                "lease_holder": g.lease.as_ref().map(|l| l.1.clone()),
                "lease_until": g.lease.as_ref().map(|_| NOW_MS + DEFAULT_LOG_LEASE_MS),
            })
        }

        /// The `log-routes.ts` routes, transcribed over the mirror's
        /// log; leases never expire on their own here.
        fn log_route(&mut self, method: &str, path: &str, body: &[u8]) -> HttpResponse {
            if path == "/v1/log" && method == "GET" {
                return Self::json(
                    200,
                    serde_json::json!({ "head": self.log.len(), "ready": self.log_ready }),
                );
            }
            let rest = path.strip_prefix("/v1/log/groups/").unwrap_or_default();
            let (name, action) = match rest.split_once('/') {
                Some((name, action)) => (name.to_owned(), Some(action.to_owned())),
                None => (rest.to_owned(), None),
            };
            let input: serde_json::Value = if body.is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_slice(body).unwrap()
            };
            match (method, action.as_deref()) {
                ("PUT", None) => {
                    let created = !self.groups.contains_key(&name);
                    if created {
                        let from = input["from"].as_u64().unwrap_or(0);
                        self.groups.insert(
                            name.clone(),
                            MirrorGroup {
                                committed: from,
                                lease: None,
                            },
                        );
                    }
                    Self::json(
                        if created { 201 } else { 200 },
                        serde_json::json!({ "created": created, "group": self.group_json(&name) }),
                    )
                }
                ("POST", Some("poll")) => {
                    if !self.log_ready {
                        return Self::refusal(503, "log_not_ready", "retry");
                    }
                    let member = input["member"].as_str().unwrap().to_owned();
                    let max = input["max"].as_u64().unwrap();
                    let len = self.log.len() as u64;
                    let Some(group) = self.groups.get_mut(&name) else {
                        return Self::refusal(404, "unknown_group", "no such consumer group");
                    };
                    let (lease_id, from, to) = match &group.lease {
                        Some((_, holder, _, _)) if *holder != member => {
                            return Self::json(
                                409,
                                serde_json::json!({
                                    "status": "busy",
                                    "holder": holder,
                                    "until": NOW_MS + DEFAULT_LOG_LEASE_MS,
                                }),
                            );
                        }
                        Some((id, _, from, to)) => (id.clone(), *from, *to),
                        None => {
                            if group.committed >= len {
                                let committed = group.committed;
                                return Self::json(
                                    200,
                                    serde_json::json!({ "status": "caught_up", "committed": committed, "head": len }),
                                );
                            }
                            self.lease_counter += 1;
                            let id = format!("lease-{}", self.lease_counter);
                            let from = group.committed + 1;
                            let to = (group.committed + max).min(len);
                            group.lease = Some((id.clone(), member, from, to));
                            (id, from, to)
                        }
                    };
                    let mut entries = Vec::new();
                    for offset in from..=to {
                        let (author, seq) = self.log[(offset - 1) as usize].clone();
                        let bytes = self.bytes_at(&author, seq).unwrap();
                        use base64::Engine as _;
                        entries.push(serde_json::json!({
                            "offset": offset,
                            "kind": "event",
                            "author": author,
                            "seq": seq,
                            "id": "x",
                            "bytes": base64::engine::general_purpose::STANDARD.encode(bytes),
                        }));
                    }
                    Self::json(
                        200,
                        serde_json::json!({
                            "status": "leased",
                            "lease_id": lease_id,
                            "from": from,
                            "to": to,
                            "until": NOW_MS + DEFAULT_LOG_LEASE_MS,
                            "entries": entries,
                        }),
                    )
                }
                ("POST", Some("commit")) => {
                    let lose = std::mem::take(&mut self.lose_next_commit);
                    let Some(group) = self.groups.get_mut(&name) else {
                        return Self::refusal(404, "unknown_group", "no such consumer group");
                    };
                    let to = input["to"].as_u64().unwrap();
                    let lease_id = input["lease_id"].as_str().unwrap();
                    if lose {
                        // The lease ran out before the commit landed.
                        group.lease = None;
                        return Self::json(409, serde_json::json!({ "status": "lease_lost" }));
                    }
                    match &group.lease {
                        Some((id, _, from, last)) if id == lease_id => {
                            if to < *from || to > *last {
                                return Self::json(
                                    409,
                                    serde_json::json!({ "status": "out_of_range", "from": from, "to": last }),
                                );
                            }
                        }
                        _ => return Self::json(409, serde_json::json!({ "status": "lease_lost" })),
                    }
                    group.committed = to;
                    group.lease = None;
                    Self::json(
                        200,
                        serde_json::json!({ "status": "committed", "committed": to }),
                    )
                }
                _ => Self::refusal(404, "not_found", "no such log route"),
            }
        }

        fn json(status: u16, value: serde_json::Value) -> HttpResponse {
            HttpResponse {
                status,
                headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                body: serde_json::to_vec(&value).unwrap(),
            }
        }

        fn refusal(status: u16, code: &str, message: &str) -> HttpResponse {
            Self::json(
                status,
                serde_json::json!({ "error": code, "message": message }),
            )
        }

        /// The bridgeProof gate: the nonce is consumed either way;
        /// only a fresh nonce and a signature by the bound key over
        /// the exact transcript for this leg and body pass.
        fn verify(
            &mut self,
            request: &HttpRequest,
            context: &str,
            body: &[u8],
        ) -> Result<(), HttpResponse> {
            let live = self.nonce.take();
            let nonce = request
                .headers
                .iter()
                .find(|(name, _)| name == "x-id-nonce")
                .map(|(_, value)| value.clone());
            let proof = request
                .headers
                .iter()
                .find(|(name, _)| name == "x-id-proof")
                .map(|(_, value)| value.clone());
            let (Some(nonce), Some(proof)) = (nonce, proof) else {
                return Err(Self::refusal(
                    401,
                    "bridge_proof_required",
                    "bridge calls carry an x-id-nonce and x-id-proof header",
                ));
            };
            let verified = live.is_some_and(|(minted, expires_at)| {
                minted == nonce
                    && NOW_MS <= expires_at
                    && hex_to_array::<64>(&proof).is_some_and(|bytes| {
                        let signature = DalekSignature::from_bytes(&bytes);
                        let transcript =
                            auth_transcript(BINDING, &nonce, context, &body_hash_hex(body));
                        self.bound_key.verify(&transcript, &signature).is_ok()
                    })
            });
            if verified {
                Ok(())
            } else {
                Err(Self::refusal(
                    403,
                    "bridge_proof_invalid",
                    "the ID-key proof did not verify",
                ))
            }
        }

        fn heads_json(&self) -> serde_json::Value {
            serde_json::to_value(self.store.bridge_heads().unwrap()).unwrap()
        }
    }

    /// One pushed event's outcome in the push leg's JSON shape.
    fn outcome_json(outcome: &Ingest) -> serde_json::Value {
        match outcome {
            Ingest::Accepted { id, released } | Ingest::Voided { id, released } => {
                serde_json::json!({
                    "kind": "accepted",
                    "id": hex_encode(id.as_bytes()),
                    "released": released.iter().map(|id| hex_encode(id.as_bytes())).collect::<Vec<_>>(),
                })
            }
            Ingest::Duplicate { id } => {
                serde_json::json!({ "kind": "duplicate", "id": hex_encode(id.as_bytes()) })
            }
            Ingest::Fork { author, seq } => {
                serde_json::json!({
                    "kind": "fork",
                    "author": hex_encode(author),
                    "seq": u64::from(*seq),
                })
            }
            Ingest::Waiting { id } => {
                serde_json::json!({ "kind": "waiting", "id": hex_encode(id.as_bytes()) })
            }
            Ingest::Refused(refusal) => {
                let (reason, message) = match refusal {
                    Refusal::Malformed(message) => ("malformed", message.clone()),
                    Refusal::Frozen => (
                        "frozen",
                        "the event is above its author's fork point".to_owned(),
                    ),
                    Refusal::WaitingFull => (
                        "waiting_full",
                        "the author holds as many waiting events as the caps allow".to_owned(),
                    ),
                };
                serde_json::json!({ "kind": "refused", "reason": reason, "message": message })
            }
        }
    }

    impl BridgeHttp for MirrorDo {
        async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
            let wants = request
                .headers
                .iter()
                .any(|(name, value)| name == "x-id-want-nonce" && value == "1");
            let leg = request.url.ends_with("/v1/bridge/heads")
                || request.url.ends_with("/v1/bridge/push")
                || request.url.ends_with("/v1/bridge/pull")
                || request.url.ends_with("/v1/bridge/b02-snapshot");
            let mut response = self.serve(request).await?;
            if self.hands_nonces && wants && leg && response.status == 200 {
                self.nonce_counter += 1;
                let nonce = format!("{:064x}", self.nonce_counter);
                self.nonce = Some((nonce.clone(), NOW_MS + NONCE_TTL_MS));
                response.headers.push(("x-id-next-nonce".to_owned(), nonce));
            }
            Ok(response)
        }
    }

    impl MirrorDo {
        async fn serve(&mut self, request: HttpRequest) -> Result<HttpResponse> {
            let path = request
                .url
                .strip_prefix(BASE)
                .unwrap_or_default()
                .to_owned();
            self.seen.push(format!("{} {path}", request.method));
            let limits = self.limits;
            match (request.method.as_str(), path.as_str()) {
                ("GET", "/v1/bridge/challenge") => {
                    self.nonce_counter += 1;
                    let nonce = format!("{:064x}", self.nonce_counter);
                    self.nonce = Some((nonce.clone(), NOW_MS + NONCE_TTL_MS));
                    Ok(Self::json(
                        200,
                        serde_json::json!({ "nonce": nonce, "expires_at": "1970-01-01T00:05:00.000Z" }),
                    ))
                }
                ("GET", "/v1/bridge/heads") => {
                    if let Err(refusal) = self.verify(&request, "heads", &[]) {
                        return Ok(refusal);
                    }
                    Ok(Self::json(
                        200,
                        serde_json::json!({ "heads": self.heads_json() }),
                    ))
                }
                ("POST", "/v1/bridge/push") => {
                    if request.body.len() > limits.max_batch_bytes {
                        return Ok(Self::refusal(
                            413,
                            "batch_too_large",
                            "push body is too large",
                        ));
                    }
                    if let Err(refusal) = self.verify(&request, "push", &request.body) {
                        return Ok(refusal);
                    }
                    let events = match decode_batch(&request.body, &limits) {
                        Ok(events) => events,
                        Err(err) => {
                            return Ok(Self::refusal(400, "invalid_batch", &format!("{err}")));
                        }
                    };
                    let receipt = VerifiedBridgeBatchReceipt::after_authenticated_transport(
                        BINDING,
                        &hex_encode(&self.bound_key.to_bytes()),
                        "http/push",
                        &request.body,
                    );
                    let outcomes = self
                        .store
                        .bridge_ingest_verified(
                            &events,
                            &receipt,
                            BINDING,
                            "http/push",
                            &request.body,
                            NOW_MS,
                        )
                        .unwrap();
                    let batch_only = request
                        .headers
                        .iter()
                        .any(|(name, value)| name == HEADS_FOR_HEADER && value == "batch");
                    let heads = if batch_only {
                        // The batch's authors, through the ids it carried.
                        let ids: std::collections::HashSet<[u8; 32]> = events
                            .iter()
                            .map(|bytes| *blake3::hash(bytes).as_bytes())
                            .collect();
                        let authors: std::collections::HashSet<String> = self
                            .store
                            .bridge_sync_entries()
                            .unwrap()
                            .into_iter()
                            .filter(|(_, id)| ids.contains(id))
                            .filter_map(|(key, _)| key_author_seq(&key).map(|(author, _)| author))
                            .collect();
                        let all = self.store.bridge_heads().unwrap();
                        serde_json::to_value(
                            all.into_iter()
                                .filter(|head| authors.contains(&head.author))
                                .collect::<Vec<_>>(),
                        )
                        .unwrap()
                    } else {
                        self.heads_json()
                    };
                    self.batch_heads_asked |= batch_only;
                    Ok(Self::json(
                        200,
                        serde_json::json!({
                            "outcomes": outcomes.iter().map(outcome_json).collect::<Vec<_>>(),
                            "heads": heads,
                        }),
                    ))
                }
                ("POST", "/v1/bridge/pull") => {
                    if let Err(refusal) = self.verify(&request, "pull", &request.body) {
                        return Ok(refusal);
                    }
                    #[derive(Deserialize)]
                    struct PullIn {
                        #[serde(default)]
                        positions: Vec<PullPosition>,
                        max_events: Option<u32>,
                        from: Option<String>,
                        until: Option<String>,
                    }
                    let parsed: PullIn = match serde_json::from_slice(&request.body) {
                        Ok(parsed) => parsed,
                        Err(_) => {
                            return Ok(Self::refusal(
                                400,
                                "invalid_pull",
                                "pull body must be JSON positions",
                            ));
                        }
                    };
                    let max_events = parsed
                        .max_events
                        .map_or(limits.max_batch_events, |max| (max as usize).clamp(1, 512));
                    let mut batch: Vec<Vec<u8>> = Vec::new();
                    // The encoded size so far: the 4-byte count
                    // prefix, then each event's 4-byte length
                    // prefix and payload (#14644).
                    let mut batch_bytes = 4usize;
                    let mut more = false;
                    let mut last_author: Option<String> = None;
                    // The sync set is key-ordered: author, then
                    // sequence — the hosted pull's sort.
                    for (key, id) in self.store.bridge_sync_entries().unwrap() {
                        let author = hex_encode(&key[0..32]);
                        let seq = u64::from_be_bytes(key[32..40].try_into().unwrap());
                        if self.windows {
                            if parsed.from.as_ref().is_some_and(|from| author < *from) {
                                continue;
                            }
                            if parsed.until.as_ref().is_some_and(|until| author >= *until) {
                                more = true;
                                break;
                            }
                        }
                        let wanted_from = parsed
                            .positions
                            .iter()
                            .find(|position| position.author == author)
                            .map_or(0, |position| position.next_seq);
                        if seq < wanted_from {
                            continue;
                        }
                        let Some(bytes) = self.store.bridge_event_bytes(&id).unwrap() else {
                            continue;
                        };
                        if batch.len() >= max_events
                            || batch_bytes + 4 + bytes.len() > limits.max_batch_bytes
                        {
                            if batch.is_empty() {
                                // The first event alone cannot fit
                                // any batch under the bound: refuse
                                // by name rather than answer with an
                                // empty batch the caller would retry
                                // forever (#14644).
                                return Ok(Self::refusal(
                                    413,
                                    "event_too_large",
                                    &format!(
                                        "event of {} bytes cannot fit the {}-byte batch bound",
                                        bytes.len(),
                                        limits.max_batch_bytes
                                    ),
                                ));
                            }
                            more = true;
                            break;
                        }
                        batch_bytes += 4 + bytes.len();
                        batch.push(bytes);
                        last_author = Some(author);
                    }
                    let next_from = last_author.or_else(|| parsed.until.clone());
                    let heads_at_end = request
                        .headers
                        .iter()
                        .any(|(name, value)| name == HEADS_AT_END_HEADER && value == "1");
                    let heads = if self.omit_heads || (self.heads_at_end && heads_at_end && more) {
                        ("x-bridge-heads-omitted".to_owned(), "1".to_owned())
                    } else {
                        (
                            "x-bridge-heads".to_owned(),
                            serde_json::to_string(&self.store.bridge_heads().unwrap()).unwrap(),
                        )
                    };
                    Ok(HttpResponse {
                        status: 200,
                        headers: vec![
                            (
                                "x-bridge-more".to_owned(),
                                if more { "1" } else { "0" }.to_owned(),
                            ),
                            heads,
                        ]
                        .into_iter()
                        .chain(
                            next_from
                                .filter(|_| self.windows && more)
                                .map(|next| ("x-bridge-next-from".to_owned(), next)),
                        )
                        .collect(),
                        body: encode_batch(&batch),
                    })
                }
                (method, path)
                    if self.log_routes && (path == "/v1/log" || path.starts_with("/v1/log/")) =>
                {
                    Ok(self.log_route(method, path, &request.body))
                }
                ("POST", "/v1/bridge/b02-snapshot") => {
                    if let Err(refusal) = self.verify(&request, "b02-snapshot", &request.body) {
                        return Ok(refusal);
                    }
                    let value: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
                    self.b02_bodies.push(request.body.clone());
                    Ok(Self::json(
                        200,
                        serde_json::json!({
                            "installed": true,
                            "sequence": value["sequence"],
                            "records": value["records"].as_array().map_or(0, Vec::len),
                            "expires_at_ms": value["expires_at_ms"],
                        }),
                    ))
                }
                _ => Ok(Self::refusal(404, "not_found", "no such bridge route")),
            }
        }
    }

    // ----- resume from the log offset (#29679) ---------------------

    const GROUP: &str = "peer:laptop";
    const MEMBER: &str = "laptop-1";

    fn empty_store() -> (EventStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), NOW_MS).unwrap();
        (store, dir)
    }

    fn bridge_pulls(mirror: &MirrorDo) -> usize {
        mirror
            .seen
            .iter()
            .filter(|s| *s == "POST /v1/bridge/pull")
            .count()
    }

    #[test]
    fn the_default_poll_fits_the_default_response_cap() {
        let limits = BridgeLimits::default();
        let max = log_poll_max(&limits, DEFAULT_MAX_RESPONSE_BYTES);
        assert_eq!(max, 12);
        let per_entry = limits.max_event_bytes.div_ceil(3) * 4 + 512;
        assert!(max * per_entry + 4096 <= DEFAULT_MAX_RESPONSE_BYTES);
        let small = BridgeLimits {
            max_event_bytes: 1024,
            ..BridgeLimits::default()
        };
        assert_eq!(
            log_poll_max(&small, DEFAULT_MAX_RESPONSE_BYTES),
            MAX_LOG_POLL
        );
        assert_eq!(log_poll_max(&limits, 0), 1);
    }

    #[tokio::test]
    async fn a_log_pull_resumes_from_the_group_commit() {
        let mut mirror = MirrorDo::new(1);
        let events = make_events(7, 8);
        mirror.seed(&events[..5]);
        let client = client(1).with_log_poll_max(2);
        client
            .create_log_group(&mut mirror, GROUP, 0)
            .await
            .unwrap();
        let (mut store, _dir) = empty_store();

        let first = pull_from_offset(&client, &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        let OffsetPull::CaughtUp {
            report,
            committed,
            redelivered,
        } = first
        else {
            panic!("expected a caught-up log pull, got {first:?}");
        };
        assert_eq!((committed, redelivered), (5, 0));
        assert_eq!((report.events, report.accepted, report.calls), (5, 5, 4));

        // Three more land; the next pull reads only those, and never
        // sends a per-author position.
        mirror.seed(&events[5..]);
        let second = pull_from_offset(&client, &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        let OffsetPull::CaughtUp {
            report, committed, ..
        } = second
        else {
            panic!("expected a caught-up log pull, got {second:?}");
        };
        assert_eq!((committed, report.events, report.accepted), (8, 3, 3));
        assert_eq!(bridge_pulls(&mirror), 0);
        assert_eq!(
            store.bridge_heads().unwrap(),
            mirror.store.bridge_heads().unwrap()
        );
    }

    #[tokio::test]
    async fn pull_hosted_falls_back_once_then_follows_the_log() {
        let mut mirror = MirrorDo::new(1);
        let events = make_events(7, 7);
        mirror.seed(&events[..5]);
        let client = client(1);
        let (mut store, _dir) = empty_store();

        let first = pull_hosted(&client, &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        assert_eq!(
            first.path,
            HostedPullPath::PerAuthor {
                reason: LogFallback::UnknownGroup,
                group_created: true,
            }
        );
        assert_eq!(first.report.accepted, 5);
        assert_eq!(mirror.groups[GROUP].committed, 5);
        let pulls_before = bridge_pulls(&mirror);
        assert!(pulls_before >= 1);

        mirror.seed(&events[5..]);
        let second = pull_hosted(&client, &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        assert_eq!(second.path, HostedPullPath::Log { committed: 7 });
        assert_eq!((second.report.events, second.report.accepted), (2, 2));
        assert_eq!(bridge_pulls(&mirror), pulls_before);
        assert_eq!(
            store.bridge_heads().unwrap(),
            mirror.store.bridge_heads().unwrap()
        );
    }

    #[tokio::test]
    async fn a_lost_lease_delivers_the_range_again_as_duplicates() {
        let mut mirror = MirrorDo::new(1);
        mirror.seed(&make_events(7, 5));
        let client = client(1).with_log_poll_max(2);
        client
            .create_log_group(&mut mirror, GROUP, 0)
            .await
            .unwrap();
        mirror.lose_next_commit = true;
        let (mut store, _dir) = empty_store();

        let pulled = pull_from_offset(&client, &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        let OffsetPull::CaughtUp {
            report,
            committed,
            redelivered,
        } = pulled
        else {
            panic!("expected a caught-up log pull, got {pulled:?}");
        };
        assert_eq!((committed, redelivered), (5, 1));
        assert_eq!(
            (report.accepted, report.duplicate, report.events),
            (5, 2, 7)
        );
    }

    #[tokio::test]
    async fn an_unnumbered_log_falls_back_and_leaves_the_group_alone() {
        let mut mirror = MirrorDo::new(1);
        mirror.seed(&make_events(7, 3));
        mirror.log_ready = false;
        let (mut store, _dir) = empty_store();

        let pulled = pull_hosted(&client(1), &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        assert_eq!(
            pulled.path,
            HostedPullPath::PerAuthor {
                reason: LogFallback::NotReady,
                group_created: false,
            }
        );
        assert_eq!(pulled.report.accepted, 3);
        assert!(mirror.groups.is_empty());
    }

    #[tokio::test]
    async fn a_busy_group_falls_back_for_this_pull_only() {
        let mut mirror = MirrorDo::new(1);
        mirror.seed(&make_events(7, 3));
        let client = client(1);
        client
            .create_log_group(&mut mirror, GROUP, 0)
            .await
            .unwrap();
        let held = client
            .poll_log(&mut mirror, GROUP, "desktop-1", 1, 1_000)
            .await
            .unwrap();
        assert!(matches!(held, LogPoll::Leased { from: 1, to: 1, .. }));
        let (mut store, _dir) = empty_store();

        let pulled = pull_hosted(&client, &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        assert_eq!(
            pulled.path,
            HostedPullPath::PerAuthor {
                reason: LogFallback::Busy {
                    holder: "desktop-1".to_owned(),
                },
                group_created: false,
            }
        );
        assert_eq!(pulled.report.accepted, 3);
        assert_eq!(mirror.groups[GROUP].committed, 0);
    }

    #[tokio::test]
    async fn a_store_without_log_routes_falls_back() {
        let mut mirror = MirrorDo::new(1);
        mirror.seed(&make_events(7, 2));
        mirror.log_routes = false;
        let (mut store, _dir) = empty_store();

        let pulled = pull_hosted(&client(1), &mut mirror, &mut store, GROUP, MEMBER, NOW_MS)
            .await
            .unwrap();
        assert_eq!(
            pulled.path,
            HostedPullPath::PerAuthor {
                reason: LogFallback::NoLogRoutes,
                group_created: false,
            }
        );
        assert_eq!(pulled.report.accepted, 2);
    }

    #[tokio::test]
    async fn a_bad_group_name_is_refused_before_any_call() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        for bad in ["", "Peer", "-peer", &"a".repeat(65)] {
            assert!(
                client
                    .poll_log(&mut mirror, bad, MEMBER, 1, 1_000)
                    .await
                    .is_err()
            );
            assert!(client.create_log_group(&mut mirror, bad, 0).await.is_err());
        }
        assert!(
            client
                .poll_log(&mut mirror, GROUP, "", 1, 1_000)
                .await
                .is_err()
        );
        assert!(mirror.seen.is_empty());
    }

    // ----- the legs -------------------------------------------------

    #[tokio::test]
    async fn heads_on_an_empty_store() {
        let mut mirror = MirrorDo::new(1);
        let heads = client(1).heads(&mut mirror).await.unwrap();
        assert_eq!(heads, [] as [Head; 0]);
        assert_eq!(
            mirror.seen,
            ["GET /v1/bridge/challenge", "GET /v1/bridge/heads"]
        );
    }

    // ----- the B02 snapshot publisher (#19800) -------------------
    //
    // Oracle: the hosted `parseB02SnapshotWire` contract — a
    // version-1 envelope naming the binding, a monotonic sequence
    // and a validity window of at most a day, with snake_case
    // records mirroring the native RevocationRecord fields.

    fn b02_registry() -> RevocationRegistry {
        let mut registry = RevocationRegistry::new();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-peer".to_owned(),
                subject: RevocationSubject::Peer("peer-7".to_owned()),
                effective_from: 100,
                effective_until: Some(900),
                reason: RevocationReason::AdministrativeDisable,
                recorded_at: 110,
            })
            .unwrap();
        registry
            .apply_revocation(RevocationRecord {
                record_id: "rev-key".to_owned(),
                subject: RevocationSubject::Key([9; 32]),
                effective_from: 50,
                effective_until: None,
                reason: RevocationReason::KeyCompromise,
                recorded_at: 60,
            })
            .unwrap();
        registry
    }

    #[tokio::test]
    async fn publish_b02_snapshot_sends_the_wire_contract() {
        let mut mirror = MirrorDo::new(1);
        let registry = b02_registry();
        let receipt = client(1)
            .publish_b02_snapshot(&mut mirror, registry.revocations(), 3, 1_000, 13_000)
            .await
            .unwrap();
        assert_eq!(
            receipt,
            B02SnapshotReceipt {
                installed: true,
                sequence: 3,
                records: 2,
                expires_at_ms: 13_000,
            }
        );
        assert_eq!(
            mirror.seen,
            ["GET /v1/bridge/challenge", "POST /v1/bridge/b02-snapshot"]
        );
        // Records ride sorted by record ID, subjects and reasons in
        // the hosted wire's terms.
        let sent: serde_json::Value = serde_json::from_slice(&mirror.b02_bodies[0]).unwrap();
        assert_eq!(
            sent,
            serde_json::json!({
                "version": 1,
                "binding_id": BINDING,
                "sequence": 3,
                "issued_at_ms": 1_000,
                "expires_at_ms": 13_000,
                "records": [
                    {
                        "record_id": "rev-key",
                        "subject": { "kind": "key", "value": "09".repeat(32) },
                        "effective_from_ms": 50,
                        "effective_until_ms": null,
                        "reason": "key_compromise",
                        "recorded_at_ms": 60,
                    },
                    {
                        "record_id": "rev-peer",
                        "subject": { "kind": "peer", "value": "peer-7" },
                        "effective_from_ms": 100,
                        "effective_until_ms": 900,
                        "reason": "administrative_disable",
                        "recorded_at_ms": 110,
                    },
                ],
            })
        );
    }

    #[tokio::test]
    async fn publish_b02_snapshot_with_a_wrong_key_is_refused_by_name() {
        let mut mirror = MirrorDo::new(1);
        let registry = b02_registry();
        let err = client(2)
            .publish_b02_snapshot(&mut mirror, registry.revocations(), 1, 1_000, 13_000)
            .await
            .unwrap_err();
        let refused = err.downcast_ref::<BridgeHttpError>().unwrap();
        assert!(matches!(
            refused,
            BridgeHttpError::Refused { status: 403, code, .. } if code == "bridge_proof_invalid"
        ));
        assert!(mirror.b02_bodies.is_empty());
    }

    #[test]
    fn b02_snapshot_wire_refuses_bad_windows_before_any_send() {
        let registry = b02_registry();
        // Sequence below 1, an empty window, and a window over the
        // one-day bound are all local errors.
        assert!(b02_snapshot_wire(BINDING, registry.revocations(), 0, 1_000, 2_000).is_err());
        assert!(b02_snapshot_wire(BINDING, registry.revocations(), 1, 2_000, 2_000).is_err());
        assert!(
            b02_snapshot_wire(
                BINDING,
                registry.revocations(),
                1,
                0,
                B02_SNAPSHOT_MAX_TTL_MS + 1,
            )
            .is_err()
        );
        // Exactly one day is the bound, not over it.
        assert!(
            b02_snapshot_wire(
                BINDING,
                registry.revocations(),
                1,
                0,
                B02_SNAPSHOT_MAX_TTL_MS
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn b02_publisher_advances_sequence_and_refresh_only_on_success() {
        let mut mirror = MirrorDo::new(1);
        let registry = b02_registry();
        let mut publisher = B02SnapshotPublisher::new(12_000).unwrap();
        assert!(publisher.refresh_due(0), "unpublished is always due");
        let receipt = publisher
            .publish(&client(1), &mut mirror, &registry, 1_000)
            .await
            .unwrap();
        assert_eq!(receipt.sequence, 1);
        assert_eq!(publisher.refresh_due_at_ms(), Some(7_000));
        assert!(!publisher.refresh_due(6_999));
        assert!(publisher.refresh_due(7_000));
        let receipt = publisher
            .publish(&client(1), &mut mirror, &registry, 7_000)
            .await
            .unwrap();
        assert_eq!(receipt.sequence, 2);
        // A refused publish consumes no sequence: the retry after a
        // wrong-key refusal still stamps the next sequence.
        let mut failed = B02SnapshotPublisher::new(12_000).unwrap();
        assert!(
            failed
                .publish(&client(2), &mut mirror, &registry, 1_000)
                .await
                .is_err()
        );
        let receipt = failed
            .publish(&client(1), &mut mirror, &registry, 1_000)
            .await
            .unwrap();
        assert_eq!(receipt.sequence, 1);
    }

    #[tokio::test]
    async fn a_wrong_key_proof_is_refused_by_name() {
        let mut mirror = MirrorDo::new(1);
        let err = client(2).heads(&mut mirror).await.unwrap_err();
        let refused = err.downcast_ref::<BridgeHttpError>().unwrap();
        assert!(matches!(
            refused,
            BridgeHttpError::Refused { status: 403, code, .. } if code == "bridge_proof_invalid"
        ));
    }

    #[tokio::test]
    async fn a_nonce_proves_exactly_one_call() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let challenge = client.challenge(&mut mirror).await.unwrap();
        let transcript = auth_transcript(BINDING, &challenge.nonce, "heads", &body_hash_hex(&[]));
        let signature = client.key.sign(&transcript);
        let request = HttpRequest {
            method: "GET".to_owned(),
            url: format!("{BASE}/v1/bridge/heads"),
            headers: vec![
                ("x-id-nonce".to_owned(), challenge.nonce.clone()),
                ("x-id-proof".to_owned(), hex_encode(&signature.to_bytes())),
            ],
            body: Vec::new(),
        };
        let first = mirror.request(request.clone()).await.unwrap();
        assert_eq!(first.status, 200);
        // The nonce was consumed by the first call, success or
        // failure — the identical proof cannot be replayed.
        let replay = mirror.request(request).await.unwrap();
        assert_eq!(replay.status, 403);
    }

    #[tokio::test]
    async fn chained_legs_take_one_challenge_for_a_whole_transfer() {
        let mut mirror = MirrorDo::new(1);
        mirror.hands_nonces = true;
        mirror.limits.max_batch_events = 2;
        let client = client(1).with_limits(BridgeLimits {
            max_batch_events: 2,
            ..BridgeLimits::default()
        });
        let events = make_events(7, 5);
        let (local, _dir) = local_store(&events);
        let pushed = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!((pushed.events, pushed.accepted), (5, 5));
        let (mut fresh, _fresh_dir) = local_store(&[]);
        let pulled = pull_all(&client, &mut mirror, &mut fresh, NOW_MS)
            .await
            .unwrap();
        assert_eq!(pulled.events, 5);
        assert_eq!(fresh.bridge_heads().unwrap(), local.bridge_heads().unwrap());
        let challenges = mirror
            .seen
            .iter()
            .filter(|call| call.as_str() == "GET /v1/bridge/challenge")
            .count();
        assert_eq!(
            challenges, 1,
            "only the first leg fetched a challenge: {:?}",
            mirror.seen
        );
    }

    #[tokio::test]
    async fn a_stale_handed_nonce_is_retried_once_with_a_challenge() {
        let mut mirror = MirrorDo::new(1);
        mirror.hands_nonces = true;
        let client = client(1);
        client.heads(&mut mirror).await.unwrap();
        // Another client of the binding took a challenge since, so
        // the handed nonce is no longer the live one.
        let other = client.clone();
        *other.handed_nonce.lock().unwrap() = None;
        other.challenge(&mut mirror).await.unwrap();
        *client.handed_nonce.lock().unwrap() = Some(format!("{:064x}", 999));
        mirror.seen.clear();
        let heads = client.heads(&mut mirror).await.unwrap();
        assert_eq!(heads, Vec::new());
        assert_eq!(
            mirror.seen,
            [
                "GET /v1/bridge/heads",
                "GET /v1/bridge/challenge",
                "GET /v1/bridge/heads"
            ]
        );
        // A wrong key is refused after its one retry, by name.
        let mut wrong = MirrorDo::new(2);
        wrong.hands_nonces = true;
        *client.handed_nonce.lock().unwrap() = Some(format!("{:064x}", 1));
        let err = client.heads(&mut wrong).await.unwrap_err();
        assert!(
            format!("{err:#}").contains("bridge_proof_invalid"),
            "{err:#}"
        );
        assert_eq!(wrong.seen.len(), 3);
    }

    #[tokio::test]
    async fn a_server_that_hands_on_no_nonce_costs_a_challenge_per_leg() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        client.heads(&mut mirror).await.unwrap();
        client.heads(&mut mirror).await.unwrap();
        assert_eq!(
            mirror.seen,
            [
                "GET /v1/bridge/challenge",
                "GET /v1/bridge/heads",
                "GET /v1/bridge/challenge",
                "GET /v1/bridge/heads"
            ]
        );
    }

    #[tokio::test]
    async fn push_all_asks_for_batch_heads_and_ends_with_every_head() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1).with_limits(BridgeLimits {
            max_batch_events: 2,
            ..BridgeLimits::default()
        });
        // Two authors already hosted, then a third author's events.
        let first = make_events(7, 2);
        let second = make_events(8, 1);
        let (seeded, _seeded_dir) = local_store(&[first.clone(), second.clone()].concat());
        push_all(&client, &mut mirror, &seeded).await.unwrap();
        let third = make_events(9, 3);
        let (local, _dir) = local_store(&[first, second, third].concat());
        mirror.batch_heads_asked = false;
        let report = push_all(&client, &mut mirror, &local).await.unwrap();
        assert!(
            mirror.batch_heads_asked,
            "the push asked for its batch's heads"
        );
        let expected = client.heads(&mut mirror).await.unwrap();
        assert_eq!(report.heads, expected, "the merged heads are every head");
        assert_eq!(report.heads.len(), 3);
    }

    #[tokio::test]
    async fn a_paged_pull_asks_for_heads_on_its_last_page_only() {
        let mut mirror = MirrorDo::new(1);
        mirror.limits.max_batch_events = 2;
        mirror.heads_at_end = true;
        let client = client(1).with_limits(BridgeLimits {
            max_batch_events: 2,
            ..BridgeLimits::default()
        });
        let events = make_events(7, 5);
        let (local, _dir) = local_store(&events);
        push_all(&client, &mut mirror, &local).await.unwrap();
        let expected = client.heads(&mut mirror).await.unwrap();
        mirror.seen.clear();
        let (mut fresh, _fresh_dir) = local_store(&[]);
        let pulled = pull_all(&client, &mut mirror, &mut fresh, NOW_MS)
            .await
            .unwrap();
        assert_eq!(pulled.events, 5);
        assert_eq!(pulled.heads, expected, "the last page carried them");
        assert!(
            !mirror
                .seen
                .iter()
                .any(|call| call == "GET /v1/bridge/heads"),
            "no extra heads read: {:?}",
            mirror.seen
        );
    }

    /// A fresh store and one holding part of a mirror of many authors
    /// both converge by windowed pulls, with a window smaller than
    /// their authors and pages that cut authors (#31335).
    async fn windowed_pull_converges(windows: bool) {
        let mut mirror = MirrorDo::new(1);
        mirror.windows = windows;
        mirror.limits.max_batch_events = 3;
        let mut all = Vec::new();
        for seed in 20..34u8 {
            all.extend(make_events(seed, u64::from(seed % 3) + 1));
        }
        mirror.seed(&all);
        let want = mirror.store.bridge_sync_entries().unwrap();
        // One store holds every other author's first event.
        let partial: Vec<Vec<u8>> = (20..34u8)
            .filter(|seed| seed % 2 == 0)
            .map(|seed| make_events(seed, 1).remove(0))
            .collect();
        for start in [Vec::new(), partial] {
            // A client per store: an admission pipeline belongs to one
            // store, and it skips a batch it already admitted as a replay.
            let client = client(1).with_limits(BridgeLimits {
                max_batch_events: 3,
                ..BridgeLimits::default()
            });
            let (mut local, _dir) = local_store(&start);
            let report = pull_all_windowed(&client, &mut mirror, &mut local, NOW_MS, 2)
                .await
                .unwrap();
            assert_eq!(local.bridge_sync_entries().unwrap(), want);
            if windows {
                assert_eq!(
                    report.events,
                    want.len() - start.len(),
                    "an event arrived twice"
                );
            }
        }
    }

    #[tokio::test]
    async fn a_windowed_pull_converges() {
        windowed_pull_converges(true).await;
    }

    #[tokio::test]
    async fn a_windowed_pull_from_a_server_without_windows_still_converges() {
        // Such a server pages every author with only the first
        // window's positions, so an event may arrive twice; the client
        // then pulls with every position and still converges.
        windowed_pull_converges(false).await;
    }

    #[tokio::test]
    async fn a_pull_from_a_store_that_leaves_heads_out_reads_them_at_the_end() {
        let mut mirror = MirrorDo::new(1);
        mirror.limits.max_batch_events = 2;
        let client = client(1).with_limits(BridgeLimits {
            max_batch_events: 2,
            ..BridgeLimits::default()
        });
        let events = make_events(7, 5);
        let (local, _dir) = local_store(&events);
        push_all(&client, &mut mirror, &local).await.unwrap();
        let expected = client.heads(&mut mirror).await.unwrap();
        mirror.omit_heads = true;
        let first = client.pull(&mut mirror, &[], None).await.unwrap();
        assert!(first.more);
        assert!(first.heads.is_empty(), "a page with more carries no heads");
        mirror.seen.clear();
        let (mut fresh, _fresh_dir) = local_store(&[]);
        let pulled = pull_all(&client, &mut mirror, &mut fresh, NOW_MS)
            .await
            .unwrap();
        assert_eq!(pulled.events, 5);
        assert_eq!(pulled.heads, expected, "the last page read the heads leg");
        let heads_reads = mirror
            .seen
            .iter()
            .filter(|call| call.as_str() == "GET /v1/bridge/heads")
            .count();
        assert_eq!(heads_reads, 1, "once, at the end: {:?}", mirror.seen);
    }

    #[tokio::test]
    async fn push_heads_and_pull_round_trip() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let events = make_events(7, 3);

        let pushed = client.push(&mut mirror, &events).await.unwrap();
        assert_eq!(pushed.outcomes.len(), 3);
        assert!(
            pushed
                .outcomes
                .iter()
                .all(|outcome| matches!(outcome, PushOutcome::Accepted { released, .. } if released.is_empty()))
        );
        assert_eq!(
            pushed.heads,
            vec![Head {
                author: author_hex(7),
                next_seq: 3,
                head: pushed.heads[0].head.clone(),
            }]
        );

        // A re-push is all duplicates: the sender retries exactly
        // what was refused, and nothing here was.
        let repushed = client.push(&mut mirror, &events).await.unwrap();
        assert!(
            repushed
                .outcomes
                .iter()
                .all(|outcome| matches!(outcome, PushOutcome::Duplicate { .. }))
        );

        let heads = client.heads(&mut mirror).await.unwrap();
        assert_eq!(heads, pushed.heads);

        let pulled = client.pull(&mut mirror, &[], None).await.unwrap();
        assert_eq!(pulled.events, events);
        assert!(!pulled.more);
        assert_eq!(pulled.heads, heads);

        // A caller already at the head pulls nothing.
        let positions: Vec<PullPosition> = heads.iter().map(PullPosition::from).collect();
        let caught_up = client.pull(&mut mirror, &positions, None).await.unwrap();
        assert_eq!(caught_up.events, [] as [Vec<u8>; 0]);
        assert!(!caught_up.more);
    }

    #[tokio::test]
    async fn pull_paginates_at_max_events() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let events = make_events(7, 3);
        client.push(&mut mirror, &events).await.unwrap();

        let mut position = PullPosition {
            author: author_hex(7),
            next_seq: 0,
        };
        let mut collected: Vec<Vec<u8>> = Vec::new();
        loop {
            let page = client
                .pull(&mut mirror, std::slice::from_ref(&position), Some(1))
                .await
                .unwrap();
            assert!(page.events.len() <= 1);
            collected.extend(page.events);
            position.next_seq += 1;
            if !page.more {
                break;
            }
        }
        assert_eq!(collected, events);
        assert_eq!(position.next_seq, 3);
    }

    #[tokio::test]
    async fn pull_paginates_at_the_encoded_byte_bound() {
        // The mirror's pull budgets the encoded batch (4-byte count
        // + 4-byte length per event), not the payload sum (#14644):
        // with room for exactly one framed event per page, three
        // events arrive one per pull, in order.
        let mut mirror = MirrorDo::new(1);
        let events = make_events(7, 3);
        // Room for exactly one framed event: the count prefix plus
        // the longest event's length prefix and payload (seq 0 is
        // shorter — it carries no backlink).
        let longest = events.iter().map(|e| e.len()).max().unwrap();
        mirror.limits = BridgeLimits {
            max_batch_bytes: 4 + 4 + longest,
            ..BridgeLimits::default()
        };
        let client = client(1).with_limits(mirror.limits);
        for event in &events {
            client
                .push(&mut mirror, std::slice::from_ref(event))
                .await
                .unwrap();
        }
        let mut position = PullPosition {
            author: author_hex(7),
            next_seq: 0,
        };
        let mut collected: Vec<Vec<u8>> = Vec::new();
        loop {
            let page = client
                .pull(&mut mirror, std::slice::from_ref(&position), None)
                .await
                .unwrap();
            assert_eq!(page.events.len(), 1);
            collected.extend(page.events);
            position.next_seq += 1;
            if !page.more {
                break;
            }
        }
        assert_eq!(collected, events);
    }

    #[tokio::test]
    async fn pull_refuses_an_event_that_cannot_fit_any_batch() {
        let mut mirror = MirrorDo::new(1);
        let events = make_events(7, 1);
        client(1).push(&mut mirror, &events).await.unwrap();
        // One byte short of a single framed event.
        mirror.limits = BridgeLimits {
            max_batch_bytes: 4 + 4 + events[0].len() - 1,
            ..BridgeLimits::default()
        };
        let tight = client(1).with_limits(mirror.limits);
        let position = PullPosition {
            author: author_hex(7),
            next_seq: 0,
        };
        let err = tight
            .pull(&mut mirror, &[position], None)
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("event_too_large"), "{err:#}");
    }

    #[tokio::test]
    async fn a_malformed_event_is_a_refused_outcome() {
        let mut mirror = MirrorDo::new(1);
        let pushed = client(1).push(&mut mirror, &[vec![1, 2, 3]]).await.unwrap();
        assert!(matches!(
            pushed.outcomes.as_slice(),
            [PushOutcome::Refused { .. }]
        ));
    }

    #[tokio::test]
    async fn an_over_bound_batch_never_leaves_the_client() {
        let mut mirror = MirrorDo::new(1);
        let oversize = vec![0u8; BridgeLimits::default().max_event_bytes + 1];
        let err = client(1).push(&mut mirror, &[oversize]).await.unwrap_err();
        assert!(format!("{err}").contains("over the"));
        // Not even the challenge was fetched: the bound is local.
        assert_eq!(mirror.seen, [] as [String; 0]);
    }

    // ----- whole-store push and pull (#15486) -----------------------

    fn local_store(events: &[Vec<u8>]) -> (EventStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = EventStore::open(dir.path(), WaitingLimits::default(), NOW_MS).unwrap();
        if !events.is_empty() {
            EventStore::ingest_batch(&mut store, events, NOW_MS).unwrap();
        }
        (store, dir)
    }

    /// A local store whose event bytes are absent for one indexed
    /// sync-set id: a store that still lists the event in its range
    /// sync set but can no longer produce its payload (#20206).
    struct MissingBytes {
        store: EventStore,
        missing: Id,
        _dir: tempfile::TempDir,
    }

    impl MissingBytes {
        fn new(events: &[Vec<u8>], missing_index: usize) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let mut store = EventStore::open(dir.path(), WaitingLimits::default(), NOW_MS).unwrap();
            if !events.is_empty() {
                EventStore::ingest_batch(&mut store, events, NOW_MS).unwrap();
            }
            let missing = store.bridge_sync_entries().unwrap()[missing_index].1;
            Self {
                store,
                missing,
                _dir: dir,
            }
        }
    }

    impl BridgeStore for MissingBytes {
        fn bridge_heads(&self) -> Result<Vec<Head>> {
            self.store.bridge_heads()
        }

        fn bridge_sync_entries(&self) -> Result<Vec<(Key, Id)>> {
            self.store.bridge_sync_entries()
        }

        fn bridge_event_bytes(&self, id: &Id) -> Result<Option<Vec<u8>>> {
            if *id == self.missing {
                return Ok(None);
            }
            self.store.bridge_event_bytes(id)
        }

        fn bridge_ingest(&mut self, batch: &[Vec<u8>], now_ms: u64) -> Result<Vec<Ingest>> {
            self.store.bridge_ingest(batch, now_ms)
        }

        fn bridge_ingest_verified(
            &mut self,
            batch: &[Vec<u8>],
            receipt: &VerifiedBridgeBatchReceipt,
            binding_id: &str,
            topic: &str,
            wire_batch: &[u8],
            now_ms: u64,
        ) -> Result<Vec<Ingest>> {
            self.store
                .bridge_ingest_verified(batch, receipt, binding_id, topic, wire_batch, now_ms)
        }

        fn bridge_chain_next_seq(&self, author: &[u8; 32]) -> Result<u64> {
            self.store.bridge_chain_next_seq(author)
        }
    }

    #[tokio::test]
    async fn push_all_then_pull_all_round_trips_into_a_fresh_store() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let mut events = make_events(7, 3);
        events.extend(make_events(8, 2));
        let (local, _dir) = local_store(&events);

        let pushed = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!((pushed.events, pushed.accepted, pushed.calls), (5, 5, 1));
        assert!(pushed.refused.is_empty());
        assert_eq!(pushed.heads, local.bridge_heads().unwrap());

        // Nothing left to send: the hosted heads match the local ones.
        let again = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!((again.events, again.calls), (0, 0));

        let (mut fresh, _fresh_dir) = local_store(&[]);
        let pulled = pull_all(&client, &mut mirror, &mut fresh, NOW_MS)
            .await
            .unwrap();
        assert_eq!((pulled.events, pulled.accepted), (5, 5));
        assert_eq!(fresh.bridge_heads().unwrap(), local.bridge_heads().unwrap());
        for (_, id) in local.bridge_sync_entries().unwrap() {
            assert_eq!(
                fresh.bridge_event_bytes(&id).unwrap(),
                local.bridge_event_bytes(&id).unwrap()
            );
        }

        // A store already at the hosted heads pulls nothing.
        let caught_up = pull_all(&client, &mut mirror, &mut fresh, NOW_MS)
            .await
            .unwrap();
        assert_eq!((caught_up.events, caught_up.calls), (0, 1));
    }

    #[tokio::test]
    async fn push_all_sends_only_what_the_hosted_store_lacks() {
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let events = make_events(7, 5);
        client.push(&mut mirror, &events[..2]).await.unwrap();
        let (local, _dir) = local_store(&events);
        let pushed = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!(
            (pushed.events, pushed.accepted, pushed.duplicate),
            (3, 3, 0)
        );
    }

    #[tokio::test]
    async fn push_all_and_pull_all_page_through_the_bounds() {
        let mut mirror = MirrorDo::new(1);
        mirror.limits.max_batch_events = 2;
        let client = client(1).with_limits(BridgeLimits {
            max_batch_events: 2,
            ..BridgeLimits::default()
        });
        let events = make_events(7, 5);
        let (local, _dir) = local_store(&events);
        let pushed = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!((pushed.events, pushed.calls, pushed.accepted), (5, 3, 5));

        let (mut fresh, _fresh_dir) = local_store(&[]);
        let pulled = pull_all(&client, &mut mirror, &mut fresh, NOW_MS)
            .await
            .unwrap();
        assert_eq!((pulled.events, pulled.calls), (5, 3));
        assert_eq!(fresh.bridge_heads().unwrap(), local.bridge_heads().unwrap());
    }

    #[tokio::test]
    async fn push_all_fails_when_an_indexed_event_has_no_bytes() {
        // One indexed, not-yet-hosted event has no bytes in the local
        // store: the push must fail, naming the id, rather than
        // succeed with the event silently omitted (#20206).
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let events = make_events(7, 3);
        let local = MissingBytes::new(&events, 1);
        let missing_id = hex_encode(&local.missing);

        let err = push_all(&client, &mut mirror, &local).await.unwrap_err();
        let message = format!("{err:#}");
        assert!(
            message.contains("hold no bytes"),
            "the failure names the condition: {message}"
        );
        assert!(
            message.contains(&missing_id),
            "the failure names the missing event id {missing_id}: {message}"
        );

        // The two readable events still reached the hosted store; only
        // the bytes-less one is missing, and the hosted frontier shows
        // the gap.
        let heads = client.heads(&mut mirror).await.unwrap();
        let author = author_hex(7);
        let head = heads.iter().find(|head| head.author == author).unwrap();
        assert_eq!(head.next_seq, 1, "only seq 0 applied");
    }

    #[tokio::test]
    async fn push_all_still_succeeds_when_every_indexed_event_has_bytes() {
        // The missing-bytes guard must not fire on a healthy store.
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let events = make_events(7, 4);
        let (local, _dir) = local_store(&events);
        let pushed = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!((pushed.events, pushed.accepted), (4, 4));
    }

    #[tokio::test]
    async fn push_all_does_not_require_bytes_for_an_already_hosted_event() {
        // The host already holds the complete chain, so an unavailable
        // local payload for an event below its frontier is irrelevant.
        let mut mirror = MirrorDo::new(1);
        let client = client(1);
        let events = make_events(7, 3);
        client.push(&mut mirror, &events).await.unwrap();
        let local = MissingBytes::new(&events, 1);

        let report = push_all(&client, &mut mirror, &local).await.unwrap();
        assert_eq!((report.events, report.calls), (0, 0));
    }

    #[tokio::test]
    async fn a_wrong_key_fails_push_all_and_pull_all_by_name() {
        let mut mirror = MirrorDo::new(1);
        let wrong = client(2);
        let (mut local, _dir) = local_store(&make_events(7, 1));
        let err = push_all(&wrong, &mut mirror, &local).await.unwrap_err();
        assert!(
            format!("{err:#}").contains("bridge_proof_invalid"),
            "{err:#}"
        );
        let err = pull_all(&wrong, &mut mirror, &mut local, NOW_MS)
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("bridge_proof_invalid"),
            "{err:#}"
        );
    }

    #[test]
    fn push_batches_refuses_an_event_no_batch_can_carry() {
        let limits = BridgeLimits::default();
        let err = push_batches(vec![vec![0u8; limits.max_event_bytes + 1]], &limits).unwrap_err();
        assert!(format!("{err}").contains("cannot fit"), "{err}");
        let batches = push_batches(
            vec![vec![1u8; 10]; 5],
            &BridgeLimits {
                max_batch_events: 2,
                ..limits
            },
        )
        .unwrap();
        assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2, 1]);
    }

    // ----- ReqwestHttp bounds (#16423) ---------------------------

    /// Serves one canned raw HTTP response on a loopback socket
    /// and returns the address to dial.
    async fn serve_once(response: Vec<u8>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            use tokio::io::AsyncReadExt as _;
            let mut sink = [0u8; 1024];
            let _ = socket.read(&mut sink).await;
            use tokio::io::AsyncWriteExt as _;
            let _ = socket.write_all(&response).await;
        });
        address
    }

    fn get(url: String) -> HttpRequest {
        HttpRequest {
            method: "GET".to_owned(),
            url,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    #[tokio::test]
    async fn reqwest_http_refuses_an_oversized_body_without_buffering_it() {
        // The declared length alone is over the cap: refused
        // before any body byte is read.
        let address = serve_once(b"HTTP/1.1 200 OK\r\ncontent-length: 4096\r\n\r\n".to_vec()).await;
        let mut http = ReqwestHttp::with_bounds(Duration::from_secs(5), 1024).unwrap();
        let err = http
            .request(get(format!("http://{address}/v1/bridge/heads")))
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("over the 1024-byte cap"),
            "{err:#}"
        );

        // No declared length: the streamed read bails as soon as
        // the accumulated body passes the cap.
        let mut raw = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n".to_vec();
        raw.extend_from_slice(b"800\r\n");
        raw.extend_from_slice(&[7u8; 2048]);
        raw.extend_from_slice(b"\r\n0\r\n\r\n");
        let address = serve_once(raw).await;
        let mut http = ReqwestHttp::with_bounds(Duration::from_secs(5), 1024).unwrap();
        let err = http
            .request(get(format!("http://{address}/v1/bridge/heads")))
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("over the 1024-byte cap"),
            "{err:#}"
        );
    }

    #[tokio::test]
    async fn reqwest_http_fails_a_stalled_endpoint_at_its_deadline() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            // Accept and never answer; the client's deadline is
            // the only way the request can end.
            let (_socket, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(60)).await;
        });
        let mut http = ReqwestHttp::with_bounds(Duration::from_millis(200), 1024).unwrap();
        let err = http
            .request(get(format!("http://{address}/v1/bridge/challenge")))
            .await
            .unwrap_err();
        assert!(
            format!("{err:#}").contains("bridge http request"),
            "{err:#}"
        );
    }
}
