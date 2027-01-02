//! Static host provider catalog, argument schemas, bounds, and registry
//! assembly.
//!
//! Split out of `world_caps.rs` alongside `world_caps/client.rs` to keep
//! `world_caps.rs` well under the production-line limit while preserving every
//! public path under `crate::world_caps`.

use super::{
    ArgumentSchema, ArgumentType, CLIENT_CATALOG_ENTRIES, DefaultCeiling, MAX_ARGS_BYTES,
    MAX_BLOB_ENCODED_BYTES, MAX_BLOB_ID_BYTES, MAX_BLOBS, MAX_CHAT_HISTORY_LINES, MAX_EVENT_BYTES,
    MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_URL_BYTES, MAX_KV_ENTRIES, MAX_KV_KEY_BYTES,
    MAX_KV_VALUE_BYTES, MAX_LOC_WATCHES, MAX_PENDING_FORMS, MAX_PENDING_SCHEDULES,
    MAX_RECORDS_RESULT_PAGE_BYTES, MAX_SCHEDULE_HORIZON_MS, MAX_SCHEDULE_ID_BYTES,
    MAX_TICK_INTERVALS, ProviderArgument, ProviderBound, ProviderKind, ProviderManifest,
    ProviderSide, RequiredScope,
};
use crate::cap_class;
use crate::http_request::MAX_HTTP_REQUEST_RESPONSE_BYTES;
use crate::portal::MAX_PORTAL_MESSAGE_BYTES;
use crate::ws_connect::{
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
};

/// Existing catalog entries as full manifests. The macro generates the
/// compatibility [`CATALOG`] view from this one source of truth.
#[collapse_debuginfo(yes)]
macro_rules! define_provider_registry {
    ($(
        $name:literal => {
            version: $version:expr,
            kind: $kind:expr,
            argument_schema: $argument_schema:expr,
            bounds: $bounds:expr,
            required_scope: $required_scope:expr,
            default_ceiling: $default_ceiling:expr,
            class: $class:expr,
        },
    )+) => {
        /// All statically registered production providers, in stable catalog order.
        ///
        /// The registry assembles [`CATALOG_ENTRIES`] from this list so
        /// feature-gated, registry-only providers can join without touching
        /// the production entries.
        pub const PRODUCTION_CATALOG_ENTRIES: &[ProviderManifest] = &[
            $(ProviderManifest {
                name: $name,
                version: $version,
                kind: $kind,
                argument_schema: $argument_schema,
                bounds: $bounds,
                required_scope: $required_scope,
                default_ceiling: $default_ceiling,
                side: ProviderSide::Host,
                class: $class,
            }),+
        ];

        /// Compatibility view of the provider registry's ordered names.
        pub const CATALOG: &[&str] = &[$($name),+];
    };
}

/// Argument schema for providers that take no arguments.
const NO_ARGUMENTS: &[ProviderArgument] = &[];
/// Argument schema for `chat.say`: one required `text` string.
const CHAT_SAY_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "text",
    value_type: ArgumentType::String,
    required: true,
}];
/// Argument schema for `chat.history`: an optional `count`.
const CHAT_HISTORY_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "count",
    value_type: ArgumentType::UnsignedInteger,
    required: false,
}];
/// Argument schema for `records.read`: optional `prefix` and `after`.
const RECORDS_READ_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "prefix",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "after",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Argument schema for `schedule.at`: a required `id` and `at`, plus the
/// optional recurrence pair `interval_ms` / `count` (#1355): a recurring
/// schedule names both, a one-shot schedule names neither.
const SCHEDULE_AT_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "id",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "at",
        value_type: ArgumentType::UnsignedInteger,
        required: true,
    },
    ProviderArgument {
        name: "interval_ms",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
    ProviderArgument {
        name: "count",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
    ProviderArgument {
        name: "world",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Argument schema for `schedule.cancel`: one required `id` string.
const SCHEDULE_CANCEL_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "id",
    value_type: ArgumentType::String,
    required: true,
}];

/// Bounds shared by simple request providers: the argument byte cap.
const COMMON_REQUEST_BOUNDS: &[ProviderBound] = &[ProviderBound::ArgsBytes(MAX_ARGS_BYTES)];
/// Bounds shared by request providers returning bounded event-sized payloads.
const COMMON_RESPONSE_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::ResponseBytes(MAX_EVENT_BYTES),
];
/// Bounds for `chat.say`: argument bytes plus the world chat byte limit.
const CHAT_SAY_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::WorldLimit("chat_bytes"),
];
/// Bounds for `chat.history`: argument bytes plus the history line cap.
const CHAT_HISTORY_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::Items(MAX_CHAT_HISTORY_LINES),
];
/// Bounds for `records.read`: argument bytes plus the page byte cap.
pub(super) const RECORDS_READ_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::ResponseBytes(MAX_RECORDS_RESULT_PAGE_BYTES),
];
/// Argument schema for `kv.get` and `kv.delete`: one required `key`.
const KV_KEY_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "key",
    value_type: ArgumentType::String,
    required: true,
}];
/// Argument schema for `kv.set`: a required `key` and `value`. Values
/// are arbitrary JSON; the schema's `Object` kind names the
/// structured-payload slot, and the executor accepts any JSON value
/// while bounding its serialized size ([`MAX_KV_VALUE_BYTES`]).
const KV_SET_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "key",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "value",
        value_type: ArgumentType::Object,
        required: true,
    },
];
/// Bounds for `kv.get`: argument bytes, the key cap, and the value cap
/// the single returned value must fit.
const KV_GET_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
    ProviderBound::ResponseBytes(MAX_KV_VALUE_BYTES),
];
/// Bounds for `kv.set`: argument bytes, the key cap, and the entry cap.
const KV_SET_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
    ProviderBound::Items(MAX_KV_ENTRIES),
];
/// Bounds for `kv.delete`: argument bytes plus the key cap.
const KV_DELETE_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_KV_KEY_BYTES),
];
/// Argument schema for `blob.get` and `blob.delete`: one required
/// `hash`, the blob's content address.
const BLOB_HASH_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "hash",
    value_type: ArgumentType::String,
    required: true,
}];
/// Argument schema for `blob.put`: a required `data`, the content as
/// a base64 string. The executor decodes it and bounds the decoded
/// size ([`super::MAX_BLOB_BYTES`]).
const BLOB_PUT_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "data",
    value_type: ArgumentType::String,
    required: true,
}];
/// Bounds for `blob.put`: argument bytes and the blob-count cap. The
/// content cap is on the decoded bytes, which the argument byte cap
/// already over-bounds (base64 is longer than the content).
const BLOB_PUT_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::Items(MAX_BLOBS),
];
/// Bounds for `blob.get`: argument bytes, the address cap, and the
/// encoded-content cap the single returned blob must fit.
const BLOB_GET_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
    ProviderBound::ResponseBytes(MAX_BLOB_ENCODED_BYTES),
];
/// Bounds for `blob.delete`: argument bytes plus the address cap.
const BLOB_DELETE_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_BLOB_ID_BYTES),
];
/// Argument schema for `http.fetch`: one required `url`. A fetch
/// names no method and sends no body — GET only — so the URL is
/// the whole request.
const HTTP_FETCH_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "url",
    value_type: ArgumentType::String,
    required: true,
}];
/// Bounds for `http.fetch`: argument bytes, the URL cap as the
/// identifier bound, and the response body cap.
const HTTP_FETCH_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
    ProviderBound::ResponseBytes(MAX_HTTP_FETCH_RESPONSE_BYTES),
];
/// Argument schema for `notify`: one required `text` — the
/// `chat.say` argument. A notification is one bounded line; a
/// title or level is not part of the v1 shape.
const NOTIFY_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "text",
    value_type: ArgumentType::String,
    required: true,
}];
/// Bounds for `notify`: argument bytes plus the world chat byte
/// limit — the bound the host applies to its own user-visible
/// lines, declared exactly as `chat.say` declares it.
const NOTIFY_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::WorldLimit("chat_bytes"),
];
/// Bounds for `schedule.at`: argument bytes, id bytes, pending cap, and horizon.
const SCHEDULE_AT_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
    ProviderBound::Items(MAX_PENDING_SCHEDULES),
    ProviderBound::HorizonMillis(MAX_SCHEDULE_HORIZON_MS),
];
/// Bounds for `schedule.cancel`: argument bytes plus the id byte cap.
const SCHEDULE_CANCEL_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_SCHEDULE_ID_BYTES),
];
/// Bounds for tick providers: the interval cap plus the world tick floor.
const TICK_BOUNDS: &[ProviderBound] = &[
    ProviderBound::Items(MAX_TICK_INTERVALS),
    ProviderBound::WorldLimit("min_tick_ms"),
];
/// Argument schema for `loc.position`: an optional precision ceiling in
/// whole metres. A fix less precise than the ceiling is refused with
/// `outside_ceiling` / `precision_ceiling`, never silently degraded.
const LOC_POSITION_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "max_accuracy_m",
    value_type: ArgumentType::UnsignedInteger,
    required: false,
}];
/// Argument schema for `device.info`: an optional manifest version
/// the program understands. An unsupported version is refused rather
/// than silently interpreted (#2338).
const DEVICE_INFO_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "v",
    value_type: ArgumentType::UnsignedInteger,
    required: false,
}];
/// `form.present` registers a validated form for the host's trusted presenter.
const FORM_PRESENT_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "form_id",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "form",
        value_type: ArgumentType::Object,
        required: true,
    },
];
/// `form.cancel` cancels one pending presentation.
const FORM_CANCEL_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "form_id",
    value_type: ArgumentType::String,
    required: true,
}];
/// Bounds for `loc.position`: the argument byte cap.
const LOC_POSITION_BOUNDS: &[ProviderBound] = &[ProviderBound::ArgsBytes(MAX_ARGS_BYTES)];
/// Bounds for `loc.watch`: the concurrent-watch cap. The interval
/// floor ([`super::MIN_LOC_WATCH_INTERVAL_MS`]) is enforced by
/// [`super::parse_loc_watch_interval_ms`].
const LOC_WATCH_BOUNDS: &[ProviderBound] = &[ProviderBound::Items(MAX_LOC_WATCHES)];
/// `speech.capture` frames use the same event-sized ceiling as `media.stream`.
pub(super) const SPEECH_CAPTURE_BOUNDS: &[ProviderBound] =
    &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)];
/// `speech.synthesize` accepts text; voice selection is a runtime concern.
const SPEECH_SYNTHESIZE_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "text",
    value_type: ArgumentType::String,
    required: true,
}];
/// Forms share the request argument bound and have a bounded pending set.
const FORM_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::Items(MAX_PENDING_FORMS),
];
/// Argument schema for `embed.slot` and `layout.integrate`: slot + target app.
const SLOT_APP_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "slot_id",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "app_id",
        value_type: ArgumentType::String,
        required: true,
    },
];
/// Argument schema for `http.request` (#21545): the URL, and an
/// optional method, safe-header object and UTF-8 body. The full
/// contract is [`crate::http_request::validate_http_request`].
const HTTP_REQUEST_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "url",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "method",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "headers",
        value_type: ArgumentType::Object,
        required: false,
    },
    ProviderArgument {
        name: "body",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Bounds for `http.request`: argument bytes, the URL cap as the
/// identifier bound, and the response body cap.
const HTTP_REQUEST_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
    ProviderBound::ResponseBytes(MAX_HTTP_REQUEST_RESPONSE_BYTES),
];
/// Argument schema for `ws.connect` (#21547): the URL, and optional
/// subprotocols, message cap and idle timeout. The full contract is
/// [`crate::ws_connect::validate_ws_connect`].
const WS_CONNECT_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "url",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "protocols",
        value_type: ArgumentType::Array,
        required: false,
    },
    ProviderArgument {
        name: "max_message_bytes",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
    ProviderArgument {
        name: "idle_timeout_ms",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
];
/// Bounds for `ws.connect`: argument bytes, the URL cap, the
/// per-message cap, and the per-world socket limit.
const WS_CONNECT_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
    ProviderBound::ResponseBytes(MAX_WS_CLIENT_MESSAGE_BYTES as usize),
    ProviderBound::Items(MAX_OUTBOUND_SOCKETS_PER_WORLD),
];
/// Argument schema for `ws.send`: the socket, and exactly one of a text
/// or a base64 binary message. The full contract is
/// [`crate::ws_connect::validate_ws_send`].
const WS_SEND_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "socket",
        value_type: ArgumentType::UnsignedInteger,
        required: true,
    },
    ProviderArgument {
        name: "text",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "data",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Bounds for `ws.send`: argument bytes (room for a largest message
/// in base64 plus its JSON) and the per-message cap.
const WS_SEND_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(2 * MAX_WS_CLIENT_MESSAGE_BYTES as usize),
    ProviderBound::ResponseBytes(MAX_WS_CLIENT_MESSAGE_BYTES as usize),
];
/// Argument schema for `ws.close` and `net.close`: the socket.
const SOCKET_CLOSE_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "socket",
    value_type: ArgumentType::UnsignedInteger,
    required: true,
}];
/// Bounds for `ws.close` and `net.close`: argument bytes only.
const SOCKET_CLOSE_BOUNDS: &[ProviderBound] = &[ProviderBound::ArgsBytes(MAX_ARGS_BYTES)];
/// Argument schema for `net.connect`: host, port, and optional protocol.
const NET_CONNECT_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "host",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "port",
        value_type: ArgumentType::UnsignedInteger,
        required: true,
    },
    ProviderArgument {
        name: "protocol",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Argument schema for `net.send`: the socket and base64 bytes. The
/// full contract is [`crate::ws_connect::validate_net_send`].
const NET_SEND_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "socket",
        value_type: ArgumentType::UnsignedInteger,
        required: true,
    },
    ProviderArgument {
        name: "data",
        value_type: ArgumentType::String,
        required: true,
    },
];
/// Bounds for `net.send`: argument bytes (room for a largest write in
/// base64 plus its JSON) and the per-write cap.
const NET_SEND_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(2 * MAX_NET_SEND_BYTES),
    ProviderBound::ResponseBytes(MAX_NET_SEND_BYTES),
];
/// Argument schema for `exec.python`: Python source string plus optional JSON input.
const EXEC_PYTHON_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "code",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "input",
        value_type: ArgumentType::Object,
        required: false,
    },
];
/// Argument schema for `ipc.call`: target app, method, and optional payload.
const IPC_CALL_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "target",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "method",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "payload",
        value_type: ArgumentType::Object,
        required: false,
    },
];
/// Bounds for `ipc.subscribe`: event-sized response bound.
const IPC_SUBSCRIBE_BOUNDS: &[ProviderBound] = &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)];
/// Argument schema for `portal.send`: peer world and payload string.
const PORTAL_SEND_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "peer",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "payload",
        value_type: ArgumentType::String,
        required: true,
    },
];
/// Bounds for `portal.send`: argument cap plus portal message byte cap.
const PORTAL_SEND_BOUNDS: &[ProviderBound] = &[
    ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
    ProviderBound::ResponseBytes(MAX_PORTAL_MESSAGE_BYTES),
];
/// Argument schema for `stream.post`: kind, body, and optional title.
const STREAM_POST_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "kind",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "body",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "title",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Argument schema for `clipboard.write`: required text payload.
const CLIPBOARD_WRITE_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "text",
    value_type: ArgumentType::String,
    required: true,
}];
/// Argument schema for `fs.sandbox.read`: required sandbox-relative path.
const FS_SANDBOX_PATH_ARGUMENTS: &[ProviderArgument] = &[ProviderArgument {
    name: "path",
    value_type: ArgumentType::String,
    required: true,
}];
/// Argument schema for `fs.sandbox.write`: required sandbox path and data.
const FS_SANDBOX_WRITE_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "path",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "data",
        value_type: ArgumentType::String,
        required: true,
    },
];
/// Argument schema for `graph.get`: optional `id`, `cursor`, and `limit`.
const GRAPH_GET_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "id",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "cursor",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "limit",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
];
/// Argument schema for `graph.query`: required `ir` object, optional `after` and `limit`.
const GRAPH_QUERY_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "ir",
        value_type: ArgumentType::Object,
        required: true,
    },
    ProviderArgument {
        name: "after",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "limit",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
];
/// Argument schema for `hints.suggest`: required `prefix`, optional `kind` and `limit`.
const HINTS_SUGGEST_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "prefix",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "kind",
        value_type: ArgumentType::String,
        required: false,
    },
    ProviderArgument {
        name: "limit",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
];
/// Argument schema for `activity.recent`: optional `limit`, `since_ms`, and `app`.
const ACTIVITY_RECENT_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "limit",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
    ProviderArgument {
        name: "since_ms",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
    ProviderArgument {
        name: "app",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Argument schema for `search.atlas`: required `query`, optional `limit` and `unit`.
const SEARCH_ATLAS_ARGUMENTS: &[ProviderArgument] = &[
    ProviderArgument {
        name: "query",
        value_type: ArgumentType::String,
        required: true,
    },
    ProviderArgument {
        name: "limit",
        value_type: ArgumentType::UnsignedInteger,
        required: false,
    },
    ProviderArgument {
        name: "unit",
        value_type: ArgumentType::String,
        required: false,
    },
];
/// Bounds shared by app record/stream subscription providers (`boards`, `chat`,
/// `feed`, `issues`, `media`, `notes`): event-sized response bound.
const RECORD_SUBSCRIBE_BOUNDS: &[ProviderBound] = &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)];

define_provider_registry! {
    "time.now" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "time.tick" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("time.tick:<positive-milliseconds>"),
        bounds: TICK_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "random.u64" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "players" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("players"),
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_PRESENCE,
    },
    "players.list" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_PRESENCE,
    },
    "chat.say" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(CHAT_SAY_ARGUMENTS),
        bounds: CHAT_SAY_BOUNDS,
        required_scope: RequiredScope::Chat,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_CHAT_WRITE,
    },
    "chat.history" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(CHAT_HISTORY_ARGUMENTS),
        bounds: CHAT_HISTORY_BOUNDS,
        required_scope: RequiredScope::ChatRead,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_CHAT_READ,
    },
    "records.read" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(RECORDS_READ_ARGUMENTS),
        bounds: RECORDS_READ_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    // The F12.5 `kv` store (#1062): a bounded, durable, per-world
    // key-value store. Inward-facing like `records.read` and
    // `schedule.*`, so it joins default ceilings; every use still
    // passes the grant/ceiling decision and its audit entry.
    "kv.get" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(KV_KEY_ARGUMENTS),
        bounds: KV_GET_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "kv.set" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(KV_SET_ARGUMENTS),
        bounds: KV_SET_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    "kv.delete" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(KV_KEY_ARGUMENTS),
        bounds: KV_DELETE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    // The F12.5 `blob` store (#1062): a bounded, durable, per-world
    // set of content-addressed blobs. Inward-facing like `kv.*` and
    // `records.read`, so it joins default ceilings; every use still
    // passes the grant/ceiling decision and its audit entry.
    "blob.put" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(BLOB_PUT_ARGUMENTS),
        bounds: BLOB_PUT_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    "blob.get" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(BLOB_HASH_ARGUMENTS),
        bounds: BLOB_GET_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "blob.delete" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(BLOB_HASH_ARGUMENTS),
        bounds: BLOB_DELETE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    // The F12.5 `http.fetch` provider (#1062): an outbound GET
    // against an admin allowlist. Outward-facing, unlike `kv.*`
    // and `blob.*`, so it is off by default — excluded from every
    // default ceiling, and the executor refuses any host outside
    // the admin allowlist before connecting. Every use still
    // passes the grant/ceiling decision and its audit entry.
    "http.fetch" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(HTTP_FETCH_ARGUMENTS),
        bounds: HTTP_FETCH_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // The F12.5 `notify` provider (#1062): a user-visible outbound
    // notification, committed to the world's event stream as a
    // `Notification` event. Outward-facing like `http.fetch` — its
    // effect lands on users who asked it nothing — so it is off by
    // default, excluded from every default ceiling, and the
    // executor rate-limits it per world. Its target is fixed (the
    // world's own users), so there is no allowlist gate. Every use
    // still passes the grant/ceiling decision and its audit entry.
    "notify" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NOTIFY_ARGUMENTS),
        bounds: NOTIFY_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_NOTIFY,
    },
    "schedule.at" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SCHEDULE_AT_ARGUMENTS),
        bounds: SCHEDULE_AT_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_SCHEDULE,
    },
    "schedule.cancel" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SCHEDULE_CANCEL_ARGUMENTS),
        bounds: SCHEDULE_CANCEL_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_WORLD_SCHEDULE,
    },
    "world.info" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "device.info" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(DEVICE_INFO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "form.present" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(FORM_PRESENT_ARGUMENTS),
        bounds: FORM_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_DEVICE_FORM,
    },
    "form.result" => {
        version: 1,
        kind: ProviderKind::Event,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[ProviderBound::ResponseBytes(MAX_EVENT_BYTES)],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_DEVICE_FORM,
    },
    "form.cancel" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(FORM_CANCEL_ARGUMENTS),
        bounds: FORM_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_DEVICE_FORM,
    },
    // Sensor caps (#2341): excluded from default ceilings, so a world
    // reaches them only through an explicit ceiling entry and an
    // explicit grant, and each use passes the consent seam.
    "loc.position" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(LOC_POSITION_ARGUMENTS),
        bounds: LOC_POSITION_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_LOCATION,
    },
    "loc.watch" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("loc.watch:<positive-milliseconds>"),
        bounds: LOC_WATCH_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_LOCATION,
    },
    // Microphone capabilities require an explicit ceiling/grant and a
    // per-use consent decision. Capture frames share the media event ceiling.
    "speech.transcribe" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_MICROPHONE,
    },
    "speech.capture" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("speech.capture"),
        bounds: SPEECH_CAPTURE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_MICROPHONE_CAPTURE,
    },
    "speech.synthesize" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SPEECH_SYNTHESIZE_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_DEVICE_SPEAKER,
    },
    // The presentation surface consumes authorized shell audio frames.
    // This module is not a new capability-call endpoint or PCM decoder.
    "AudioOut" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SPEAKER,
    },
    "Key" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "Screen" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_DEVICE_SCREEN,
    },
    "RocJson" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "RocGrid" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "RocCap" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "RocText" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    // Multi-platform pure Roc library modules: pure, messageless, default-included.
    "Term" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "Ui" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "Line" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "LayoutPure" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "Qr" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "Pdf" => {
        version: 1,
        kind: ProviderKind::PlatformModule,
        argument_schema: ArgumentSchema::NotApplicable,
        bounds: &[],
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    // Tier 0 layout & opaque embed containment: pure, messageless, default-included.
    "layout.self" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "embed.slot" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SLOT_APP_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    // Tier 1-3 layout introspection ladder: impure ambient reads, excluded from default ceiling.
    // Tier 3 (`layout.inspect.background`) is additionally a sensor-like cap excluded from `*`.
    "layout.inspect.page" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_LAYOUT_PAGE,
    },
    "layout.inspect.pages" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_LAYOUT_PAGES,
    },
    "layout.inspect.background" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_LAYOUT_BACKGROUND,
    },
    // Outward-facing, execution, cross-app, stream, clipboard, and sandbox FS capabilities:
    // all excluded from default ceilings so registration never widens existing worlds.
    "net.connect" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NET_CONNECT_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // `net.send` (#21547): write base64 bytes to a socket that
    // `net.connect` opened.
    "net.send" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NET_SEND_ARGUMENTS),
        bounds: NET_SEND_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // `net.close` (#21547): close a socket that `net.connect` opened.
    "net.close" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SOCKET_CLOSE_ARGUMENTS),
        bounds: SOCKET_CLOSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // `http.request` (v2, #21545): methods, safe headers and a body
    // against the `http.fetch` allowlist. Off by default like
    // `http.fetch`; staged with no executor until the async one lands.
    "http.request" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(HTTP_REQUEST_ARGUMENTS),
        bounds: HTTP_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // `ws.connect` (#21547): an outbound WebSocket against the same
    // allowlist. Off by default. The result names a socket that
    // `ws.send` and `ws.close` take; inbound messages arrive as events.
    "ws.connect" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(WS_CONNECT_ARGUMENTS),
        bounds: WS_CONNECT_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // `ws.send` (#21547): one text or binary message on a socket that
    // `ws.connect` opened.
    "ws.send" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(WS_SEND_ARGUMENTS),
        bounds: WS_SEND_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    // `ws.close` (#21547): close a socket that `ws.connect` opened.
    "ws.close" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SOCKET_CLOSE_ARGUMENTS),
        bounds: SOCKET_CLOSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    "exec.python" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(EXEC_PYTHON_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_EXEC_PYTHON,
    },
    "ipc.call" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(IPC_CALL_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_APP_IPC,
    },
    "ipc.subscribe" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("ipc.subscribe"),
        bounds: IPC_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_APP_IPC,
    },
    "layout.integrate" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SLOT_APP_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_LAYOUT_INTEGRATE,
    },
    "portal.send" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(PORTAL_SEND_ARGUMENTS),
        bounds: PORTAL_SEND_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_PORTAL,
    },
    "stream.post" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(STREAM_POST_ARGUMENTS),
        bounds: CHAT_SAY_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_STREAM_WRITE,
    },
    "clipboard.read" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_CLIPBOARD_READ,
    },
    "clipboard.write" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(CLIPBOARD_WRITE_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_CLIPBOARD_WRITE,
    },
    "fs.sandbox.read" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(FS_SANDBOX_PATH_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_FS_SANDBOX,
    },
    "fs.sandbox.write" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(FS_SANDBOX_WRITE_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_FS_SANDBOX,
    },
    // Fantasy-console and retro-hardware host capabilities across all 18
    // declared platforms: all excluded from default ceilings so registration
    // never widens existing worlds; reusing existing cap_class ids keeps
    // CAP_CLASS_TABLE_VERSION stable.
    "display.framebuffer" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SCREEN,
    },
    "input.gamepad" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "input.keypad" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "input.pointer" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "input.keyboard" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "audio.tone" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SPEAKER,
    },
    "audio.beep" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SPEAKER,
    },
    "storage.disk" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    "program.cartridge" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "timer.delay" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "timer.sound" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "netplay.rollback" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NET_OUT,
    },
    "display.text-stream" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SCREEN,
    },
    "display.tile-text" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SCREEN,
    },
    "input.controller" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "input.keyboard-text" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_KEYBOARD,
    },
    "program.bundle" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.gba" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.rom" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.story" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.world" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "step.frame" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "step.instruction" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "step.turn" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "storage.memory-card" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    "storage.snapshot" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    "storage.sram" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_STORAGE,
    },
    "audio.pcm" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_DEVICE_SPEAKER,
    },
    "program.com" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.mz-exe" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.snes" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.genesis" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.psx" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "program.z64" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
    "graph.get" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(GRAPH_GET_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "graph.query" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(GRAPH_QUERY_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "hints.suggest" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(HINTS_SUGGEST_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "activity.recent" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(ACTIVITY_RECENT_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "search.atlas" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(SEARCH_ATLAS_ARGUMENTS),
        bounds: COMMON_RESPONSE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "boards" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("boards"),
        bounds: RECORD_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "chat" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("chat"),
        bounds: RECORD_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::ChatRead,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_CHAT_READ,
    },
    "feed" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("feed"),
        bounds: RECORD_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "issues" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("issues"),
        bounds: RECORD_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "media" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("media"),
        bounds: RECORD_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "notes" => {
        version: 1,
        kind: ProviderKind::Subscription,
        argument_schema: ArgumentSchema::Subscription("notes"),
        bounds: RECORD_SUBSCRIBE_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_WORLD_RECORDS,
    },
    "terminal.sandboxed" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Included,
        class: cap_class::CLASS_NONE,
    },
    "terminal.direct" => {
        version: 1,
        kind: ProviderKind::Request,
        argument_schema: ArgumentSchema::JsonObject(NO_ARGUMENTS),
        bounds: COMMON_REQUEST_BOUNDS,
        required_scope: RequiredScope::Join,
        default_ceiling: DefaultCeiling::Excluded,
        class: cap_class::CLASS_NONE,
    },
}

/// Name of the registry-only test provider (#1061 exit proof).
///
/// Only present with the `test-provider` feature, which production builds
/// never enable. It is a plain platform-module name so the compile gate can
/// recognize an `import` of it as a module import.
#[cfg(feature = "test-provider")]
pub const TEST_PROVIDER_NAME: &str = "RegistryProbe";

/// The registry-only test provider (#1061 exit proof).
///
/// It registers exactly like a production provider — one manifest entry — and
/// deliberately opts out of every default ceiling: adding a provider must
/// never widen a world's authority by itself (#838).
#[cfg(feature = "test-provider")]
const TEST_PROVIDER_MANIFEST: ProviderManifest = ProviderManifest {
    name: TEST_PROVIDER_NAME,
    version: 1,
    kind: ProviderKind::PlatformModule,
    argument_schema: ArgumentSchema::NotApplicable,
    bounds: &[],
    required_scope: RequiredScope::Join,
    default_ceiling: DefaultCeiling::Excluded,
    side: ProviderSide::Host,
    class: cap_class::CLASS_NONE,
};

/// Registry-only entries added on top of [`PRODUCTION_CATALOG_ENTRIES`].
#[cfg(feature = "test-provider")]
pub(super) const EXTRA_CATALOG_ENTRIES: &[ProviderManifest] = &[TEST_PROVIDER_MANIFEST];
/// Registry-only entries added on top of [`PRODUCTION_CATALOG_ENTRIES`].
#[cfg(not(feature = "test-provider"))]
pub(super) const EXTRA_CATALOG_ENTRIES: &[ProviderManifest] = &[];

/// Number of manifests in the assembled provider registry.
const CATALOG_ENTRY_COUNT: usize =
    PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len() + EXTRA_CATALOG_ENTRIES.len();

/// Assemble the production manifests, the production client-side
/// entries, and any feature-gated registry-only additions into one
/// array, in that order.
///
/// This is the only place the registry grows. Adding a provider means adding a
/// manifest — never editing dispatch or core files (#1061).
const fn assemble_catalog_entries() -> [ProviderManifest; CATALOG_ENTRY_COUNT] {
    let mut entries = [PRODUCTION_CATALOG_ENTRIES[0]; CATALOG_ENTRY_COUNT];
    let mut index = 0;
    while index < PRODUCTION_CATALOG_ENTRIES.len() {
        entries[index] = PRODUCTION_CATALOG_ENTRIES[index];
        index += 1;
    }
    let mut client = 0;
    while client < CLIENT_CATALOG_ENTRIES.len() {
        entries[PRODUCTION_CATALOG_ENTRIES.len() + client] = CLIENT_CATALOG_ENTRIES[client];
        client += 1;
    }
    let mut extra = 0;
    while extra < EXTRA_CATALOG_ENTRIES.len() {
        entries[PRODUCTION_CATALOG_ENTRIES.len() + CLIENT_CATALOG_ENTRIES.len() + extra] =
            EXTRA_CATALOG_ENTRIES[extra];
        extra += 1;
    }
    entries
}

/// The assembled registry storage, in stable catalog order.
static ASSEMBLED_CATALOG_ENTRIES: [ProviderManifest; CATALOG_ENTRY_COUNT] =
    assemble_catalog_entries();

/// All statically registered providers, in stable catalog order.
pub const CATALOG_ENTRIES: &[ProviderManifest] = &ASSEMBLED_CATALOG_ENTRIES;
