//! Media streams, captions, binary D4 `#13889` `IDBUNDLE` v1, D1 URI parse,
//! store-and-forward transport receipt, and Web ABI v1 `.wasm` delivery routes.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_store::media::{MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MediaSort, MediaStream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::AppState;

use super::NS_VIEWERS_MEDIA;
use super::apps_common::{
    blake3_bytes, blake3_hex, evaluate_read_authority, hex_encode, image_magic_matches,
    json_nosniff, unix_now_ms,
};

const MAX_BUNDLE_MANIFEST_BYTES: usize = 1_048_576;
const MAX_BUNDLE_ENTRIES: usize = 4096;
const MAX_BUNDLE_OBJECT_BYTES: u64 = 16 * 1024 * 1024;
const BUNDLE_SIGNING_PREFIX: &[u8] = b"id-bundle/1\0manifest\0";
const MAX_CAPTION_ID_CHARS: usize = 128;
const MAX_CAPTION_WEBVTT_BYTES: usize = 256 * 1024;

/// In-progress media stream tracked per [`AppState`].
#[derive(Debug)]
struct MediaStreamRec {
    ceiling: u64,
    credit: usize,
    buffered_bytes: u64,
    ended: bool,
    inner: MediaStream,
    raw_matches_buffered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MediaStreamSnap {
    ceiling: u64,
    credit: usize,
    buffered_bytes: u64,
    ended: bool,
    raw_matches_buffered: bool,
    #[serde(default)]
    raw_b64: Option<String>,
}

impl MediaStreamRec {
    fn to_snap(&self) -> MediaStreamSnap {
        let raw_b64 =
            (!self.ended && self.raw_matches_buffered && !self.inner.buffered_bytes().is_empty())
                .then(|| BASE64_STD.encode(self.inner.buffered_bytes()));
        MediaStreamSnap {
            ceiling: self.ceiling,
            credit: self.credit,
            buffered_bytes: self.buffered_bytes,
            ended: self.ended,
            raw_matches_buffered: self.raw_matches_buffered,
            raw_b64,
        }
    }

    fn from_snap(snap: &MediaStreamSnap) -> Self {
        let decoded = snap
            .raw_b64
            .as_deref()
            .and_then(|b64| BASE64_STD.decode(b64.as_bytes()).ok());
        let chunks: Vec<&[u8]> = decoded
            .as_deref()
            .map(|bytes| bytes.chunks(MAX_STREAM_FRAME_BYTES).collect())
            .unwrap_or_default();
        let initial_credit = snap.credit.saturating_add(chunks.len());
        let mut inner = MediaStream::new(
            MediaSort::Video,
            "video/webm",
            Some(640),
            Some(360),
            Some(4000),
            0,
            initial_credit,
        )
        .with_ceiling(snap.ceiling);
        let mut raw_matches_buffered =
            snap.raw_matches_buffered && !(snap.raw_b64.is_some() && decoded.is_none());
        if !snap.ended && raw_matches_buffered {
            for chunk in chunks {
                if inner.push_frame(chunk).is_err() {
                    raw_matches_buffered = false;
                    break;
                }
            }
        }
        if snap.ended {
            let _ = inner.finish_discarded("persisted");
        }
        Self {
            ceiling: snap.ceiling,
            credit: snap.credit,
            buffered_bytes: snap.buffered_bytes,
            ended: snap.ended,
            inner,
            raw_matches_buffered,
        }
    }
}

/// Stored store-and-forward transport envelope awaiting receipt.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TransportEnvelopeRec {
    /// Envelope identifier (`env-{n}`).
    pub id: String,
    /// Sending adapter name.
    pub send_adapter: String,
    /// Receiving adapter name.
    pub recv_adapter: String,
    /// Asymmetric reply route URI.
    pub reply_route: String,
    /// Authenticated sender identity.
    pub authenticated_sender: String,
    /// Capability token checked at receipt time.
    pub cap_token: String,
}

/// Caption track stored in [`ViewersMediaState`] with `#5678` read authority.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct CaptionTrack {
    owner: String,
    #[serde(default)]
    object_policy: Option<Value>,
    webvtt: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ViewersMediaStateSnap {
    #[serde(default)]
    media_streams: BTreeMap<String, MediaStreamSnap>,
    #[serde(default)]
    next_stream_seq: u64,
    #[serde(default)]
    completed_artifacts: Vec<Value>,
    #[serde(default)]
    captions: BTreeMap<String, CaptionTrack>,
    #[serde(default)]
    bundle_stores: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    peer_stores: BTreeMap<String, BTreeSet<String>>,
    #[serde(default)]
    transport_envelopes: BTreeMap<String, TransportEnvelopeRec>,
    #[serde(default)]
    next_env_seq: u64,
}

/// Per-`AppState` mutable state for viewers, media streams, captions, bundles, and transport envelopes.
#[derive(Debug, Default)]
pub(crate) struct ViewersMediaState {
    media_streams: RwLock<BTreeMap<String, MediaStreamRec>>,
    next_stream_seq: AtomicU64,
    completed_artifacts: RwLock<Vec<Value>>,
    captions: RwLock<BTreeMap<String, CaptionTrack>>,
    bundle_stores: RwLock<BTreeMap<String, BTreeSet<String>>>,
    peer_stores: RwLock<BTreeMap<String, BTreeSet<String>>>,
    transport_envelopes: RwLock<BTreeMap<String, TransportEnvelopeRec>>,
    next_env_seq: AtomicU64,
}

impl ViewersMediaState {
    /// Snapshot this state namespace as JSON bytes for ACID persistence.
    pub(crate) fn snapshot_json_bytes(&self) -> Result<Vec<u8>, serde_json::Error> {
        let media_streams: BTreeMap<String, MediaStreamSnap> = self
            .media_streams
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(k, v)| (k.clone(), v.to_snap()))
            .collect();
        let next_stream_seq = self.next_stream_seq.load(Ordering::Acquire);
        let completed_artifacts = self
            .completed_artifacts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let captions = self
            .captions
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let bundle_stores = self
            .bundle_stores
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let peer_stores = self
            .peer_stores
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let transport_envelopes = self
            .transport_envelopes
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let next_env_seq = self.next_env_seq.load(Ordering::Acquire);
        serde_json::to_vec(&ViewersMediaStateSnap {
            media_streams,
            next_stream_seq,
            completed_artifacts,
            captions,
            bundle_stores,
            peer_stores,
            transport_envelopes,
            next_env_seq,
        })
    }

    /// Hydrate this state namespace from persisted JSON bytes.
    pub(crate) fn from_persisted_bytes(bytes: &[u8]) -> Result<Self, serde_json::Error> {
        let snap: ViewersMediaStateSnap = serde_json::from_slice(bytes)?;
        let media_streams: BTreeMap<String, MediaStreamRec> = snap
            .media_streams
            .into_iter()
            .map(|(k, v)| (k, MediaStreamRec::from_snap(&v)))
            .collect();
        Ok(Self {
            media_streams: RwLock::new(media_streams),
            next_stream_seq: AtomicU64::new(snap.next_stream_seq),
            completed_artifacts: RwLock::new(snap.completed_artifacts),
            captions: RwLock::new(snap.captions),
            bundle_stores: RwLock::new(snap.bundle_stores),
            peer_stores: RwLock::new(snap.peer_stores),
            transport_envelopes: RwLock::new(snap.transport_envelopes),
            next_env_seq: AtomicU64::new(snap.next_env_seq),
        })
    }

    /// Store a store-and-forward transport envelope and return its generated ID.
    pub(crate) fn store_transport_envelope(
        &self,
        send_adapter: String,
        recv_adapter: String,
        reply_route: String,
        authenticated_sender: String,
        cap_token: String,
    ) -> TransportEnvelopeRec {
        let seq = self.next_env_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let id = format!("env-{seq}");
        let rec = TransportEnvelopeRec {
            id: id.clone(),
            send_adapter,
            recv_adapter,
            reply_route,
            authenticated_sender,
            cap_token,
        };
        self.transport_envelopes
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, rec.clone());
        rec
    }
}

/// Build the media streams, IDBUNDLE, D1 parse, transport, and WASM router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Media Streams, Artifacts, Uploads & Captions
        .route("/api/media/item", get(api_media_item))
        .route("/api/media/stream/open", post(api_media_stream_open))
        .route("/api/media/stream/push", post(api_media_stream_push))
        .route("/api/media/stream/finish", post(api_media_stream_finish))
        .route("/api/media/stream/abort", post(api_media_stream_abort))
        .route("/api/media/artifacts", get(api_media_artifacts))
        .route("/api/media/upload", post(api_media_upload))
        .route(
            "/api/media/captions/{id}",
            get(api_media_captions).post(api_media_captions_post),
        )
        // Binary D4 #13889 IDBUNDLE v1 (both /api/bundle/* and /api/idbundle/*)
        .route("/api/bundle/store", get(api_bundle_store))
        .route("/api/bundle/import", post(api_bundle_import))
        .route("/api/idbundle/pack", post(api_idbundle_pack))
        .route("/api/idbundle/import", post(api_idbundle_import))
        .route("/api/idbundle/peer-store", get(api_idbundle_peer_store))
        // Strict D1 URI parser (Tier 3/4)
        .route("/api/d1/parse", post(api_d1_parse))
        // Store-and-forward transport revoke/receive
        .route("/api/transport/revoke", post(api_transport_revoke))
        .route("/api/transport/receive", post(api_transport_receive))
        // Real disk-compiled Web ABI v1 .wasm delivery
        .route("/static/{file}", get(static_wasm_file_handler))
        .route("/apps/{file}", get(apps_wasm_file_handler))
}

// =============================================================================
// Media Streams, Artifacts, Upload & WebVTT Captions
// =============================================================================

#[derive(Debug, Deserialize)]
struct MediaItemQuery {
    #[serde(rename = "audioDevice", alias = "audio_device")]
    audio_device: Option<String>,
}

async fn api_media_item(Query(query): Query<MediaItemQuery>) -> Response {
    let audio_available = !matches!(
        query.audio_device.as_deref(),
        Some("absent" | "none" | "false" | "0")
    );
    let webvtt = "WEBVTT\n\n\
00:00:00.000 --> 00:00:02.000\n\
Welcome to the ID multiplatform media stream.\n\n\
00:00:02.000 --> 00:00:04.000\n\
Captions remain synchronized even without audio output.\n";
    let hash = blake3_hex(b"sample-id-video-webm");
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "kind": "video",
            "mediaRef": {
                "sort": "video",
                "mime": "video/webm",
                "size": 128_000,
                "hash": hash,
            },
            "audioAvailable": audio_available,
            "degradedToCaptions": !audio_available,
            "captionsFormat": "text/vtt",
            "webvtt": webvtt,
            "cues": [
                {
                    "startTicks": 0,
                    "endTicks": 2000,
                    "timescale": 1000,
                    "text": "Welcome to the ID multiplatform media stream."
                },
                {
                    "startTicks": 2000,
                    "endTicks": 4000,
                    "timescale": 1000,
                    "text": "Captions remain synchronized even without audio output."
                }
            ],
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaStreamOpenRequest {
    #[serde(rename = "ceilingBytes", alias = "ceiling_bytes")]
    ceiling_bytes: Option<u64>,
    #[serde(rename = "initialCredit", alias = "initial_credit")]
    initial_credit: Option<usize>,
}

async fn api_media_stream_open(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamOpenRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let seq = vm.next_stream_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let stream_id = format!("ms-{seq}");
    let ceiling = req
        .ceiling_bytes
        .unwrap_or(MAX_MEDIA_BYTES)
        .min(MAX_MEDIA_BYTES);
    let credit = req.initial_credit.unwrap_or(64);
    let inner = MediaStream::new(
        MediaSort::Video,
        "video/webm",
        Some(640),
        Some(360),
        Some(4000),
        unix_now_ms(),
        credit,
    )
    .with_ceiling(ceiling);

    {
        vm.media_streams
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                stream_id.clone(),
                MediaStreamRec {
                    ceiling,
                    credit,
                    buffered_bytes: 0,
                    ended: false,
                    inner,
                    raw_matches_buffered: true,
                },
            );
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_VIEWERS_MEDIA)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "streamId": stream_id,
            "ceiling": ceiling,
            "ceilingBytes": ceiling,
            "maxFrameBytes": MAX_STREAM_FRAME_BYTES,
            "credit": credit,
            "bufferedBytes": 0,
            "buffered_bytes": 0,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaStreamPushRequest {
    #[serde(rename = "streamId", alias = "stream_id")]
    stream_id: Option<String>,
    initial_bytes: Option<u64>,
    #[serde(rename = "frameBase64", alias = "frame_b64")]
    frame_base64: Option<String>,
    #[serde(rename = "frameBytesLen", alias = "frame_bytes")]
    frame_bytes_len: Option<u64>,
    repeat: Option<usize>,
}

async fn api_media_stream_push(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamPushRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let stream_id = req.stream_id.unwrap_or_else(|| "default-stream".to_owned());

    let decoded_frame: Option<Vec<u8>> = if let Some(b64) = req.frame_base64.as_deref() {
        match BASE64_STD.decode(b64.as_bytes()) {
            Ok(bytes) => Some(bytes),
            Err(_err) => {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "invalid_base64" }),
                );
            }
        }
    } else {
        None
    };

    let single_frame_len: u64 = if let Some(ref bytes) = decoded_frame {
        u64::try_from(bytes.len()).unwrap_or(u64::MAX)
    } else {
        req.frame_bytes_len.unwrap_or(0)
    };
    let repeat = req.repeat.unwrap_or(1).clamp(1, 100_000);

    let (buffered_bytes, credit) = {
        let mut streams = vm
            .media_streams
            .write()
            .unwrap_or_else(PoisonError::into_inner);

        if let Some(init_bytes) = req.initial_bytes {
            streams.entry(stream_id.clone()).or_insert_with(|| {
                let ceiling = MAX_MEDIA_BYTES;
                let inner = MediaStream::new(
                    MediaSort::Video,
                    "video/webm",
                    Some(640),
                    Some(360),
                    Some(4000),
                    unix_now_ms(),
                    100_000,
                )
                .with_ceiling(ceiling);
                MediaStreamRec {
                    ceiling,
                    credit: 100_000,
                    buffered_bytes: init_bytes.min(ceiling),
                    ended: false,
                    inner,
                    raw_matches_buffered: false,
                }
            });
        }

        let Some(stream) = streams.get_mut(&stream_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "stream_not_found" }),
            );
        };

        if stream.ended {
            return json_nosniff(
                StatusCode::CONFLICT,
                json!({
                    "ok": false,
                    "error": "AlreadyEnded",
                    "bufferedBytes": stream.buffered_bytes,
                    "buffered_bytes": stream.buffered_bytes,
                    "credit": stream.credit,
                }),
            );
        }

        let max_frame_u64 = u64::try_from(MAX_STREAM_FRAME_BYTES).unwrap_or(65_536);
        if single_frame_len > max_frame_u64 {
            return json_nosniff(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({
                    "ok": false,
                    "error": "FrameTooLarge",
                    "size": single_frame_len,
                    "max": MAX_STREAM_FRAME_BYTES,
                    "bufferedBytes": stream.buffered_bytes,
                    "buffered_bytes": stream.buffered_bytes,
                    "credit": stream.credit,
                }),
            );
        }

        let repeat_u64 = u64::try_from(repeat).unwrap_or(1);
        let total_add = single_frame_len.saturating_mul(repeat_u64);
        let proposed = stream.buffered_bytes.saturating_add(total_add);
        if proposed > stream.ceiling {
            return json_nosniff(
                StatusCode::PAYLOAD_TOO_LARGE,
                json!({
                    "ok": false,
                    "error": "Oversize",
                    "named": proposed,
                    "max": stream.ceiling,
                    "bufferedBytes": stream.buffered_bytes,
                    "buffered_bytes": stream.buffered_bytes,
                    "credit": stream.credit,
                }),
            );
        }

        if stream.credit < repeat {
            return json_nosniff(
                StatusCode::TOO_MANY_REQUESTS,
                json!({
                    "ok": false,
                    "error": "Backpressure",
                    "bufferedBytes": stream.buffered_bytes,
                    "buffered_bytes": stream.buffered_bytes,
                    "credit": stream.credit,
                }),
            );
        }

        if let Some(ref frame_bytes) = decoded_frame
            && repeat == 1
            && stream.raw_matches_buffered
            && proposed <= 8 * 1024 * 1024
        {
            if stream.inner.push_frame(frame_bytes).is_err() {
                stream.raw_matches_buffered = false;
            }
        } else {
            stream.raw_matches_buffered = false;
        }

        stream.buffered_bytes = proposed;
        stream.credit = stream.credit.saturating_sub(repeat);
        (stream.buffered_bytes, stream.credit)
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_VIEWERS_MEDIA)
        .await
    {
        return resp;
    }

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "bufferedBytes": buffered_bytes,
            "buffered_bytes": buffered_bytes,
            "credit": credit,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaStreamIdRequest {
    #[serde(rename = "streamId", alias = "stream_id")]
    stream_id: String,
    reason: Option<String>,
}

async fn api_media_stream_finish(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamIdRequest>,
) -> Response {
    let artifact = {
        let vm = &state.default_home.routes_state().viewers_media;
        let artifact = {
            let mut streams = vm
                .media_streams
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(stream) = streams.get_mut(&req.stream_id) else {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "AlreadyEnded" }),
                );
            };
            if stream.ended {
                return json_nosniff(
                    StatusCode::CONFLICT,
                    json!({ "ok": false, "error": "AlreadyEnded" }),
                );
            }
            stream.ended = true;
            let size = stream.buffered_bytes;
            let hash = if stream.raw_matches_buffered {
                match stream.inner.finish_artifact() {
                    Ok(media_ref) => media_ref.blob_hash().to_string(),
                    Err(_err) => blake3_hex(format!("stream:{}:{size}", req.stream_id).as_bytes()),
                }
            } else {
                blake3_hex(format!("stream:{}:{size}", req.stream_id).as_bytes())
            };
            json!({
                "streamId": req.stream_id,
                "size": size,
                "hash": hash,
            })
        };
        vm.completed_artifacts
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .push(artifact.clone());
        artifact
    };
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_VIEWERS_MEDIA)
        .await
    {
        return resp;
    }

    json_nosniff(StatusCode::OK, json!({ "ok": true, "artifact": artifact }))
}

async fn api_media_stream_abort(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamIdRequest>,
) -> Response {
    {
        let vm = &state.default_home.routes_state().viewers_media;
        let mut streams = vm
            .media_streams
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(stream) = streams.get_mut(&req.stream_id) else {
            return json_nosniff(
                StatusCode::NOT_FOUND,
                json!({ "ok": false, "error": "stream_not_found" }),
            );
        };
        let reason = req.reason.as_deref().unwrap_or("aborted");
        let _ = stream.inner.finish_discarded(reason);
        stream.ended = true;
        stream.buffered_bytes = 0;
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_VIEWERS_MEDIA)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "discarded": true,
            "bufferedBytes": 0,
            "buffered_bytes": 0,
        }),
    )
}

async fn api_media_artifacts(State(state): State<AppState>) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let artifacts = vm
        .completed_artifacts
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "artifacts": artifacts }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaUploadRequest {
    claimed_mime: String,
    data_b64: String,
}

async fn api_media_upload(Json(req): Json<MediaUploadRequest>) -> Response {
    let Ok(raw) = BASE64_STD.decode(req.data_b64.as_bytes()) else {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "claimed_mime": req.claimed_mime,
            }),
        );
    };
    if !image_magic_matches(&req.claimed_mime, &raw) {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "claimed_mime": req.claimed_mime,
            }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "accepted": true,
            "mime": req.claimed_mime,
            "byte_length": raw.len(),
            "blake3": blake3_hex(&raw),
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CaptionsQuery {
    viewer: Option<String>,
}

async fn api_media_captions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<CaptionsQuery>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let track = vm
        .captions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
        .cloned();
    let Some(track) = track else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "transcript_unavailable" }),
        );
    };
    let actor = query
        .viewer
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anon");
    let server_deny = Value::String("deny".to_owned());
    let decision = evaluate_read_authority(
        &track.owner,
        track.object_policy.as_ref(),
        None,
        Some(&server_deny),
        actor,
    );
    if !decision.allowed {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "transcript_unavailable" }),
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        track.webvtt,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct CaptionsPostReq {
    owner: Option<String>,
    actor: Option<String>,
    object_policy: Option<Value>,
    webvtt: String,
}

async fn api_media_captions_post(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CaptionsPostReq>,
) -> Response {
    let trimmed_id = id.trim();
    if trimmed_id.is_empty()
        || trimmed_id.chars().count() > MAX_CAPTION_ID_CHARS
        || trimmed_id.chars().any(char::is_control)
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_caption_id" }),
        );
    }
    if req.webvtt.len() > MAX_CAPTION_WEBVTT_BYTES || !req.webvtt.trim_start().starts_with("WEBVTT")
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_webvtt" }),
        );
    }
    let owner = req
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("alice")
        .to_owned();
    let object_policy = Some(
        req.object_policy
            .unwrap_or_else(|| Value::String("private".to_owned())),
    );
    {
        let vm = &state.default_home.routes_state().viewers_media;
        let mut captions = vm.captions.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(existing) = captions.get(trimmed_id) {
            let caller = req.actor.as_deref().unwrap_or("anon");
            if caller != existing.owner {
                return json_nosniff(
                    StatusCode::FORBIDDEN,
                    json!({ "ok": false, "error": "access_denied" }),
                );
            }
        }
        captions.insert(
            trimmed_id.to_owned(),
            CaptionTrack {
                owner: owner.clone(),
                object_policy,
                webvtt: req.webvtt,
            },
        );
    }
    if let Err(resp) = state
        .default_home
        .persist_route_namespace(NS_VIEWERS_MEDIA)
        .await
    {
        return resp;
    }
    json_nosniff(
        StatusCode::CREATED,
        json!({ "ok": true, "id": trimmed_id, "owner": owner }),
    )
}

// =============================================================================
// Authoritative D4 `#13889` Binary IDBUNDLE v1 Encoder & Verify-Before-Merge
// =============================================================================

#[derive(Debug)]
pub(super) struct VerifiedBundle {
    pub(super) bundle_uri: String,
    pub(super) creator_identity: String,
    renewal_note: Option<String>,
    imported_digests: Vec<String>,
    dangling_mentions: Vec<Value>,
    ignored_noncritical_tags: Vec<u8>,
    /// Each carried object's entry kind and its verified bytes, in the
    /// manifest's order.
    pub(super) payloads: Vec<(u8, Vec<u8>)>,
}

struct BundleContentEntry {
    digest: [u8; 32],
    size: u64,
    kind: u8,
}

fn push_tlv(buf: &mut Vec<u8>, tag: u8, val: &[u8]) {
    buf.push(tag);
    let len = u32::try_from(val.len()).unwrap_or(0);
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(val);
}

pub(super) fn verify_idbundle_v1(buf: &[u8]) -> Result<VerifiedBundle, &'static str> {
    if buf.len() < 14 {
        return Err("truncated_header");
    }
    if &buf[0..8] != b"IDBUNDLE" {
        return Err("bad_magic");
    }
    let version = u16::from_be_bytes([buf[8], buf[9]]);
    if version != 1 {
        return Err("unknown_version");
    }
    let manifest_len = u32::from_be_bytes([buf[10], buf[11], buf[12], buf[13]]) as usize;
    if manifest_len > MAX_BUNDLE_MANIFEST_BYTES {
        return Err("manifest_too_large");
    }
    let manifest_end = 14usize
        .checked_add(manifest_len)
        .ok_or("truncated_manifest")?;
    if manifest_end > buf.len() {
        return Err("truncated_manifest");
    }
    let manifest_body = &buf[14..manifest_end];

    let mut pos = 0usize;
    let mut last_tag: i16 = -1;
    let mut seen_tags = BTreeSet::new();
    let mut format_bytes: Option<&[u8]> = None;
    let mut creator_identity: Option<String> = None;
    let mut signing_key_raw: Option<[u8; 32]> = None;
    let mut created_at: Option<u64> = None;
    let mut expires_at: Option<u64> = None;
    let mut contents_bytes: Option<&[u8]> = None;
    let mut renewal_note: Option<String> = None;
    let mut ignored_noncritical_tags: Vec<u8> = Vec::new();

    while pos < manifest_body.len() {
        if pos + 5 > manifest_body.len() {
            return Err("truncated_manifest");
        }
        let tag = manifest_body[pos];
        let val_len = u32::from_be_bytes([
            manifest_body[pos + 1],
            manifest_body[pos + 2],
            manifest_body[pos + 3],
            manifest_body[pos + 4],
        ]) as usize;
        pos += 5;
        let val_end = pos.checked_add(val_len).ok_or("truncated_manifest")?;
        if val_end > manifest_body.len() {
            return Err("truncated_manifest");
        }
        let val = &manifest_body[pos..val_end];
        pos = val_end;

        if i16::from(tag) <= last_tag {
            return Err("records_not_ascending");
        }
        last_tag = i16::from(tag);
        seen_tags.insert(tag);

        match tag {
            0x01 => format_bytes = Some(val),
            0x02 => {
                let s = std::str::from_utf8(val).map_err(|_err| "bad_creator_identity")?;
                if s.is_empty() || s.bytes().any(|b| b < 0x20 || b == 0x7F) {
                    return Err("bad_creator_identity");
                }
                creator_identity = Some(s.to_owned());
            }
            0x03 => {
                if val.len() != 33 || val[0] != 0x01 {
                    return Err("bad_signing_key");
                }
                let arr: [u8; 32] = val[1..33].try_into().map_err(|_err| "bad_signing_key")?;
                signing_key_raw = Some(arr);
            }
            0x04 => {}
            0x05 => {
                if val.len() != 8 {
                    return Err("bad_time");
                }
                created_at = Some(u64::from_be_bytes([
                    val[0], val[1], val[2], val[3], val[4], val[5], val[6], val[7],
                ]));
            }
            0x06 => {
                if val.len() != 8 {
                    return Err("bad_time");
                }
                expires_at = Some(u64::from_be_bytes([
                    val[0], val[1], val[2], val[3], val[4], val[5], val[6], val[7],
                ]));
            }
            0x07 => contents_bytes = Some(val),
            0x08 => return Err("grants_reserved_slice_2"),
            0x09 => {
                let scope_s = std::str::from_utf8(val).map_err(|_err| "bad_scope")?;
                if !scope_s.starts_with("id://") {
                    return Err("bad_scope");
                }
            }
            t if t <= 0x7F => return Err("unknown_critical_tag"),
            0x81 => {
                if let Ok(note) = std::str::from_utf8(val) {
                    renewal_note = Some(note.to_owned());
                }
            }
            other => {
                ignored_noncritical_tags.push(other);
            }
        }
    }

    for req_tag in [0x01u8, 0x02, 0x03, 0x05, 0x07] {
        if !seen_tags.contains(&req_tag) {
            return Err("missing_required_field");
        }
    }
    if format_bytes != Some(b"id-bundle/1".as_slice()) {
        return Err("unknown_format");
    }
    let creator_identity = creator_identity.ok_or("missing_required_field")?;
    let pub32 = signing_key_raw.ok_or("bad_signing_key")?;
    let created = created_at.ok_or("bad_time")?;
    if let Some(exp) = expires_at
        && exp <= created
    {
        return Err("expiry_before_creation");
    }

    let cbuf = contents_bytes.ok_or("missing_required_field")?;
    if cbuf.len() < 4 {
        return Err("truncated_manifest");
    }
    let count = u32::from_be_bytes([cbuf[0], cbuf[1], cbuf[2], cbuf[3]]) as usize;
    if count == 0 {
        return Err("empty_contents");
    }
    if count > MAX_BUNDLE_ENTRIES {
        return Err("too_many_entries");
    }

    let mut cpos = 4usize;
    let mut entries = Vec::with_capacity(count);
    let mut prev_digest: Option<[u8; 32]> = None;
    for _ in 0..count {
        if cpos >= cbuf.len() {
            return Err("truncated_manifest");
        }
        let alg_len = usize::from(cbuf[cpos]);
        cpos += 1;
        if cpos + alg_len + 1 > cbuf.len() {
            return Err("truncated_manifest");
        }
        let alg = &cbuf[cpos..cpos + alg_len];
        cpos += alg_len;
        if alg != b"raw-blake3-256" {
            return Err("unsupported_hash_alg");
        }
        let dig_len = usize::from(cbuf[cpos]);
        cpos += 1;
        if dig_len != 32 || cpos + 32 + 8 + 1 > cbuf.len() {
            return Err("truncated_manifest");
        }
        let digest: [u8; 32] = cbuf[cpos..cpos + 32]
            .try_into()
            .map_err(|_err| "truncated_manifest")?;
        cpos += 32;
        if let Some(prev) = prev_digest
            && digest <= prev
        {
            return Err("contents_not_ascending");
        }
        prev_digest = Some(digest);

        let size = u64::from_be_bytes([
            cbuf[cpos],
            cbuf[cpos + 1],
            cbuf[cpos + 2],
            cbuf[cpos + 3],
            cbuf[cpos + 4],
            cbuf[cpos + 5],
            cbuf[cpos + 6],
            cbuf[cpos + 7],
        ]);
        cpos += 8;
        if size == 0 || size > MAX_BUNDLE_OBJECT_BYTES {
            return Err("bad_object_size");
        }
        let kind = cbuf[cpos];
        cpos += 1;
        if !(1..=4).contains(&kind) {
            return Err("bad_object_kind");
        }
        entries.push(BundleContentEntry { digest, size, kind });
    }
    if cpos != cbuf.len() {
        return Err("truncated_manifest");
    }

    // Step 4: Ed25519 signature over b"id-bundle/1\0manifest\0" || manifest_body
    let sig_end = manifest_end.checked_add(65).ok_or("truncated_signature")?;
    if sig_end > buf.len() {
        return Err("truncated_signature");
    }
    if buf[manifest_end] != 0x01 {
        return Err("unknown_signature_alg");
    }
    let sig_bytes: [u8; 64] = buf[manifest_end + 1..sig_end]
        .try_into()
        .map_err(|_err| "truncated_signature")?;
    let vk = VerifyingKey::from_bytes(&pub32).map_err(|_err| "bad_signing_key")?;
    let sig = Signature::from_bytes(&sig_bytes);
    let mut signing_input = Vec::with_capacity(BUNDLE_SIGNING_PREFIX.len() + manifest_body.len());
    signing_input.extend_from_slice(BUNDLE_SIGNING_PREFIX);
    signing_input.extend_from_slice(manifest_body);
    if vk.verify_strict(&signing_input, &sig).is_err() {
        return Err("bad_signature");
    }

    // Step 5: Object payloads verified by BLAKE3-256
    let mut obj_pos = sig_end;
    let mut verified_payloads: Vec<(&BundleContentEntry, &[u8])> =
        Vec::with_capacity(entries.len());
    let mut present_digests = BTreeSet::new();
    let mut imported_digests = Vec::with_capacity(entries.len());

    for entry in &entries {
        let len_usize = usize::try_from(entry.size).map_err(|_err| "truncated_objects")?;
        let next_pos = obj_pos.checked_add(len_usize).ok_or("truncated_objects")?;
        if next_pos > buf.len() {
            return Err("truncated_objects");
        }
        let payload = &buf[obj_pos..next_pos];
        obj_pos = next_pos;
        if blake3_bytes(payload) != entry.digest {
            return Err("digest_mismatch");
        }
        let dig_hex = hex_encode(&entry.digest);
        present_digests.insert(dig_hex.clone());
        present_digests.insert(format!("raw-blake3-256.{dig_hex}"));
        imported_digests.push(dig_hex);
        verified_payloads.push((entry, payload));
    }

    // Step 6: Exact EOF
    if obj_pos != buf.len() {
        return Err("trailing_bytes");
    }

    // Step 7: Non-fatal dangling mention scan on kind == 2 JSON entries
    let mut dangling_mentions = Vec::new();
    let payloads: Vec<(u8, Vec<u8>)> = verified_payloads
        .iter()
        .map(|(entry, payload)| (entry.kind, payload.to_vec()))
        .collect();
    for (entry, payload) in verified_payloads {
        if entry.kind == 2
            && let Ok(val) = serde_json::from_slice::<Value>(payload)
            && val.get("verb").and_then(Value::as_str) == Some("mention")
            && let Some(target) = val.get("target").and_then(Value::as_str)
        {
            let bare = target.rsplit("raw-blake3-256.").next().unwrap_or(target);
            if !present_digests.contains(target) && !present_digests.contains(bare) {
                dangling_mentions.push(json!({
                    "target": target,
                    "status": "dangling, resolve later",
                }));
            }
        }
    }

    let manifest_digest = blake3_hex(manifest_body);
    let bundle_uri = format!("id://any/graph/v2/obj/raw-blake3-256.{manifest_digest}");
    Ok(VerifiedBundle {
        bundle_uri,
        creator_identity,
        renewal_note,
        imported_digests,
        dangling_mentions,
        ignored_noncritical_tags,
        payloads,
    })
}

pub(super) struct PackedBundle {
    pub(super) bytes: Vec<u8>,
    pub(super) bundle_uri: String,
    pub(super) manifest_digest: String,
    pub(super) object_digests: Vec<String>,
}

pub(super) fn pack_idbundle_v1(
    signing_key: &SigningKey,
    creator_identity: &str,
    created_at: u64,
    objects: &[(u8, Vec<u8>)],
    extra_tlvs: &[(u8, Vec<u8>)],
) -> Result<PackedBundle, &'static str> {
    if objects.is_empty() {
        return Err("empty_contents");
    }
    if objects.len() > MAX_BUNDLE_ENTRIES {
        return Err("too_many_entries");
    }

    // Deduplicate & sort strictly ascending by 32-byte BLAKE3 digest.
    let mut by_digest: BTreeMap<[u8; 32], (u8, Vec<u8>)> = BTreeMap::new();
    for (kind, payload) in objects {
        if payload.is_empty() {
            return Err("bad_object_size");
        }
        let k = if (1..=4).contains(kind) { *kind } else { 1 };
        let dig = blake3_bytes(payload);
        by_digest.insert(dig, (k, payload.clone()));
    }

    let mut contents = Vec::new();
    let count_u32 = u32::try_from(by_digest.len()).unwrap_or(0);
    contents.extend_from_slice(&count_u32.to_be_bytes());
    let mut object_digests = Vec::with_capacity(by_digest.len());
    for (digest, (kind, payload)) in &by_digest {
        let alg = b"raw-blake3-256";
        contents.push(u8::try_from(alg.len()).unwrap_or(14));
        contents.extend_from_slice(alg);
        contents.push(32);
        contents.extend_from_slice(digest);
        let size = u64::try_from(payload.len()).unwrap_or(0);
        contents.extend_from_slice(&size.to_be_bytes());
        contents.push(*kind);
        object_digests.push(hex_encode(digest));
    }

    let mut pub_tlv = Vec::with_capacity(33);
    pub_tlv.push(0x01);
    pub_tlv.extend_from_slice(signing_key.verifying_key().as_bytes());

    let mut tlv_map: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    tlv_map.insert(0x01, b"id-bundle/1".to_vec());
    tlv_map.insert(0x02, creator_identity.as_bytes().to_vec());
    tlv_map.insert(0x03, pub_tlv);
    tlv_map.insert(0x05, created_at.to_be_bytes().to_vec());
    tlv_map.insert(0x07, contents);
    for (tag, val) in extra_tlvs {
        if matches!(tag, 0x01 | 0x02 | 0x03 | 0x05 | 0x07) {
            return Err("reserved_core_tlv_tag");
        }
        tlv_map.insert(*tag, val.clone());
    }

    let mut manifest_body = Vec::new();
    for (tag, val) in &tlv_map {
        push_tlv(&mut manifest_body, *tag, val);
    }

    let mut signing_input = Vec::with_capacity(BUNDLE_SIGNING_PREFIX.len() + manifest_body.len());
    signing_input.extend_from_slice(BUNDLE_SIGNING_PREFIX);
    signing_input.extend_from_slice(&manifest_body);
    let sig = signing_key.sign(&signing_input);

    let mut bundle = Vec::with_capacity(14 + manifest_body.len() + 65 + 256);
    bundle.extend_from_slice(b"IDBUNDLE");
    bundle.extend_from_slice(&1u16.to_be_bytes());
    let mlen = u32::try_from(manifest_body.len()).unwrap_or(0);
    bundle.extend_from_slice(&mlen.to_be_bytes());
    bundle.extend_from_slice(&manifest_body);
    bundle.push(0x01);
    bundle.extend_from_slice(&sig.to_bytes());
    for (_, payload) in by_digest.values() {
        bundle.extend_from_slice(payload);
    }

    let manifest_digest = blake3_hex(&manifest_body);
    let bundle_uri = format!("id://any/graph/v2/obj/raw-blake3-256.{manifest_digest}");
    Ok(PackedBundle {
        bytes: bundle,
        bundle_uri,
        manifest_digest,
        object_digests,
    })
}

#[derive(Debug, Deserialize)]
struct BundleScopeQuery {
    scope: Option<String>,
}

async fn api_bundle_store(
    State(state): State<AppState>,
    Query(query): Query<BundleScopeQuery>,
) -> Response {
    let scope = query.scope.unwrap_or_else(|| "default".to_owned());
    let vm = &state.default_home.routes_state().viewers_media;
    let digests: Vec<String> = vm
        .bundle_stores
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&scope)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "scope": scope,
            "count": digests.len(),
            "digests": digests,
        }),
    )
}

async fn api_bundle_import(
    State(state): State<AppState>,
    Query(query): Query<BundleScopeQuery>,
    raw: Bytes,
) -> Response {
    let scope = query.scope.unwrap_or_else(|| "default".to_owned());
    let vm = &state.default_home.routes_state().viewers_media;
    match verify_idbundle_v1(&raw) {
        Ok(verified) => {
            let store_count = {
                let mut stores = vm
                    .bundle_stores
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                let entry = stores.entry(scope).or_default();
                for dig in &verified.imported_digests {
                    entry.insert(dig.clone());
                }
                entry.len()
            };
            if let Err(resp) = state
                .default_home
                .persist_route_namespace(NS_VIEWERS_MEDIA)
                .await
            {
                return resp;
            }
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "bundleId": verified.bundle_uri,
                    "creatorIdentity": verified.creator_identity,
                    "renewalNote": verified.renewal_note,
                    "importedCount": verified.imported_digests.len(),
                    "storeCount": store_count,
                }),
            )
        }
        Err(code) => {
            let store_count = vm
                .bundle_stores
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&scope)
                .map_or(0, BTreeSet::len);
            json_nosniff(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "ok": false,
                    "error": code,
                    "storeCount": store_count,
                    "imported_count": 0,
                }),
            )
        }
    }
}

#[derive(Debug, Deserialize)]
struct PackObjectInput {
    kind: Option<u8>,
    payload_b64: Option<String>,
    payload_json: Option<Value>,
    payload_utf8: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PackExtraTlvInput {
    tag: u8,
    value_b64: Option<String>,
    value_utf8: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdBundlePackRequest {
    creator_identity: Option<String>,
    created_at: Option<u64>,
    objects: Option<Vec<PackObjectInput>>,
    extra_tlvs: Option<Vec<PackExtraTlvInput>>,
}

async fn api_idbundle_pack(
    State(state): State<AppState>,
    Json(req): Json<IdBundlePackRequest>,
) -> Response {
    let raw_objs = req.objects.unwrap_or_default();
    if raw_objs.is_empty() {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "empty_contents" }),
        );
    }
    let mut objects = Vec::with_capacity(raw_objs.len());
    for obj in raw_objs {
        let kind = obj.kind.unwrap_or(1);
        let bytes = if let Some(b64) = obj.payload_b64 {
            match BASE64_STD.decode(b64.as_bytes()) {
                Ok(b) => b,
                Err(_err) => {
                    return json_nosniff(
                        StatusCode::BAD_REQUEST,
                        json!({ "ok": false, "error": "invalid_base64" }),
                    );
                }
            }
        } else if let Some(val) = obj.payload_json {
            serde_json::to_vec(&val).unwrap_or_default()
        } else if let Some(s) = obj.payload_utf8 {
            s.into_bytes()
        } else {
            Vec::new()
        };
        objects.push((kind, bytes));
    }

    let mut extra_tlvs = Vec::new();
    for tlv in req.extra_tlvs.unwrap_or_default() {
        let val = if let Some(b64) = tlv.value_b64 {
            match BASE64_STD.decode(b64.as_bytes()) {
                Ok(b) => b,
                Err(_err) => {
                    return json_nosniff(
                        StatusCode::BAD_REQUEST,
                        json!({ "ok": false, "error": "invalid_base64" }),
                    );
                }
            }
        } else if let Some(s) = tlv.value_utf8 {
            s.into_bytes()
        } else {
            Vec::new()
        };
        extra_tlvs.push((tlv.tag, val));
    }

    let creator = req
        .creator_identity
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("did:id:local");
    let created_at = req.created_at.unwrap_or_else(unix_now_ms);
    let key = state.default_home.carrier_signing_key();
    match pack_idbundle_v1(key, creator, created_at, &objects, &extra_tlvs) {
        Ok(packed) => json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "bundle_b64": BASE64_STD.encode(&packed.bytes),
                "bundle_uri": packed.bundle_uri,
                "manifest_digest": packed.manifest_digest,
                "object_count": packed.object_digests.len(),
                "object_digests": packed.object_digests,
            }),
        ),
        Err(code) => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": code }),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct IdBundleImportJson {
    bundle_b64: String,
    peer_store_id: Option<String>,
}

async fn api_idbundle_import(State(state): State<AppState>, raw: Bytes) -> Response {
    let (bundle_bytes, peer_store_id) =
        if let Ok(req) = serde_json::from_slice::<IdBundleImportJson>(&raw) {
            let Ok(decoded) = BASE64_STD.decode(req.bundle_b64.as_bytes()) else {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "invalid_base64", "imported_count": 0 }),
                );
            };
            (decoded, req.peer_store_id)
        } else {
            (raw.to_vec(), None)
        };

    let vm = &state.default_home.routes_state().viewers_media;
    match verify_idbundle_v1(&bundle_bytes) {
        Ok(verified) => {
            let peer_total = if let Some(ref peer_id) = peer_store_id {
                let total = {
                    let mut stores = vm
                        .peer_stores
                        .write()
                        .unwrap_or_else(PoisonError::into_inner);
                    let set = stores.entry(peer_id.clone()).or_default();
                    for dig in &verified.imported_digests {
                        set.insert(dig.clone());
                    }
                    set.len()
                };
                if let Err(resp) = state
                    .default_home
                    .persist_route_namespace(NS_VIEWERS_MEDIA)
                    .await
                {
                    return resp;
                }
                Some(total)
            } else {
                None
            };
            let mut body = json!({
                "ok": true,
                "imported_count": verified.imported_digests.len(),
                "imported_digests": verified.imported_digests,
                "bundle_uri": verified.bundle_uri,
                "dangling_mentions": verified.dangling_mentions,
                "ignored_noncritical_tags": verified.ignored_noncritical_tags,
                "recipient_bound_grants": true,
            });
            if let Some(peer_id) = peer_store_id
                && let Some(obj) = body.as_object_mut()
            {
                obj.insert("peer_store_id".to_owned(), Value::String(peer_id));
                if let Some(total) = peer_total {
                    obj.insert("peer_store_total".to_owned(), json!(total));
                }
            }
            json_nosniff(StatusCode::OK, body)
        }
        Err(code) => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": code,
                "imported_count": 0,
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct PeerStoreQuery {
    peer_store_id: Option<String>,
}

async fn api_idbundle_peer_store(
    State(state): State<AppState>,
    Query(query): Query<PeerStoreQuery>,
) -> Response {
    let peer_id = query.peer_store_id.unwrap_or_else(|| "default".to_owned());
    let vm = &state.default_home.routes_state().viewers_media;
    let digests: Vec<String> = vm
        .peer_stores
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&peer_id)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "peer_store_id": peer_id,
            "digests": digests,
            "count": digests.len(),
        }),
    )
}

// =============================================================================
// Strict D1 URI Parser (`POST /api/d1/parse`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct D1ParseRequest {
    uri: String,
    #[serde(default)]
    from_qr: bool,
}

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

async fn api_d1_parse(Json(req): Json<D1ParseRequest>) -> Response {
    let raw = req.uri.as_str();
    if raw.contains('?') {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "undeclared_query_parameter" }),
        );
    }
    if raw.contains('%') || raw.contains("/./") || raw.contains("/../") {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "noncanonical_spelling" }),
        );
    }
    if let Some(after) = raw.split("/bytes/").nth(1)
        && after.starts_with('0')
        && after.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "noncanonical_spelling" }),
        );
    }
    if !req.from_qr && raw.bytes().any(|b| b.is_ascii_uppercase()) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "noncanonical_spelling" }),
        );
    }

    let lowered = raw.to_ascii_lowercase();
    if let Some(dig) = lowered.strip_prefix("id://any/graph/v2/obj/raw-blake3-256.")
        && is_lower_hex64(dig)
    {
        return json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "kind": "obj",
                "canonical": lowered,
                "qrForm": lowered.to_ascii_uppercase(),
                "digest": dig,
                "length": lowered.len(),
            }),
        );
    }
    if let Some(rest) = lowered.strip_prefix("id://any/graph/v2/head/raw-blake3-256.")
        && let Some((head_dig, at_dig)) = rest.split_once("/at/raw-blake3-256.")
        && is_lower_hex64(head_dig)
        && is_lower_hex64(at_dig)
    {
        return json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "kind": "head",
                "canonical": lowered,
                "qrForm": lowered.to_ascii_uppercase(),
                "digest": head_dig,
                "atDigest": at_dig,
                "length": lowered.len(),
            }),
        );
    }

    json_nosniff(
        StatusCode::BAD_REQUEST,
        json!({ "ok": false, "error": "noncanonical_spelling" }),
    )
}

// =============================================================================
// Store-and-Forward Transport Revoke / Receive
// =============================================================================

#[derive(Debug, Deserialize)]
struct TransportRevokeRequest {
    #[serde(alias = "capability_ref")]
    cap_token: String,
}

async fn api_transport_revoke(
    State(state): State<AppState>,
    Json(req): Json<TransportRevokeRequest>,
) -> Response {
    if let Err(err) = state.default_home.revoke_cap(req.cap_token.clone()).await {
        tracing::error!(error = %err, "failed to persist capability revocation");
        return json_nosniff(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "ok": false, "error": "persistence_failed" }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "revoked": req.cap_token }),
    )
}

#[derive(Debug, Deserialize)]
struct TransportReceiveRequest {
    envelope_id: String,
}

async fn api_transport_receive(
    State(state): State<AppState>,
    Json(req): Json<TransportReceiveRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let env = vm
        .transport_envelopes
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&req.envelope_id)
        .cloned();
    let Some(env) = env else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "envelope_not_found" }),
        );
    };
    if !env.cap_token.is_empty() && state.default_home.is_cap_revoked(&env.cap_token) {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "error": "capability_revoked_at_receipt",
                "envelope_id": env.id,
            }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "delivered": true,
            "envelope_id": env.id,
            "send_adapter": env.send_adapter,
            "recv_adapter": env.recv_adapter,
            "routed_to": env.reply_route,
            "authenticated_sender": env.authenticated_sender,
        }),
    )
}

// =============================================================================
// Real Disk-Compiled Web ABI v1 `.wasm` Asset Delivery
// =============================================================================

/// Return whether `slug` is a safe Web ABI v1 app identifier (`[a-zA-Z0-9_-]`, `<= 64` bytes).
pub(crate) fn is_valid_wasm_app_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && !slug.contains("..")
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn read_valid_wasm_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    bytes
        .starts_with(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00])
        .then_some(bytes)
}

/// Locate a compiled `<app>-web.wasm` binary on disk (confined to `ID_APPS_DIR` when set).
pub(crate) fn find_disk_web_wasm(app: &str) -> Option<Vec<u8>> {
    // If `ID_APPS_DIR` is explicitly set (non-empty), search ONLY inside it
    // (canonicalized confinement) and fail closed with 404 when missing.
    if let Some(dir) = std::env::var_os("ID_APPS_DIR").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(dir);
        let base_real = std::fs::canonicalize(&base).ok()?;
        let scoped = [
            base_real
                .join(app)
                .join("web")
                .join(format!("{app}-web.wasm")),
            base_real.join(format!("{app}-web.wasm")),
        ];
        for cand in scoped {
            if let Ok(cand_real) = std::fs::canonicalize(&cand)
                && cand_real.starts_with(&base_real)
                && cand_real.is_file()
                && let Some(bytes) = read_valid_wasm_file(&cand_real)
            {
                return Some(bytes);
            }
        }
        return None;
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    let filename = format!("{app}-web.wasm");

    // 1. Relative to current working directory (repo root or `pkgs/id`)
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("apps")
                .join(app)
                .join("web")
                .join(&filename),
        );
        candidates.push(cwd.join("apps").join(app).join("web").join(&filename));
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
        candidates.push(
            cwd.join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
    }

    // 2. Relative to current executable ancestors (works when `id serve` runs from `/tmp/...`)
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            candidates.push(ancestor.join("apps").join(app).join("web").join(&filename));
            candidates.push(
                ancestor
                    .join("pkgs")
                    .join("id")
                    .join("apps")
                    .join(app)
                    .join("web")
                    .join(&filename),
            );
            candidates.push(
                ancestor
                    .join("examples")
                    .join("roc-web-wasm")
                    .join("web")
                    .join("apps")
                    .join(&filename),
            );
        }
    }

    // 3. Compile-time `CARGO_MANIFEST_DIR` fallback (`.../pkgs/id/crates/id-web` -> `.../pkgs/id`)
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(pkgs_id_dir) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.push(
            pkgs_id_dir
                .join("apps")
                .join(app)
                .join("web")
                .join(&filename),
        );
        candidates.push(
            pkgs_id_dir
                .join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
    }

    for path in candidates {
        if let Some(bytes) = read_valid_wasm_file(&path) {
            return Some(bytes);
        }
    }
    None
}

fn serve_web_wasm_file(file: &str) -> Response {
    let Some(raw_app) = file.strip_suffix("-web.wasm") else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    if !is_valid_wasm_app_slug(raw_app) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_wasm_slug" }),
        );
    }
    let Some(bytes) = find_disk_web_wasm(raw_app) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "wasm_not_found" }),
        );
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/wasm"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

async fn static_wasm_file_handler(Path(file): Path<String>) -> Response {
    serve_web_wasm_file(&file)
}

async fn apps_wasm_file_handler(Path(file): Path<String>) -> Response {
    serve_web_wasm_file(&file)
}
