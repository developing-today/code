//! `fleet search` — the Atlas search domain (fleet step 5,
//! developing-today/code#5433; design note §2/§6: search joins
//! last, after the #5350 step-6 cutover, and joins *unchanged*).
//!
//! The domain is the atlas-search **client surface** over the live
//! service contract:
//!
//!   * `search <query>` — hybrid FTS+vector search with the
//!     classification filters, mirroring `atlas-search search`'s
//!     flags one-for-one where they translate to the wire request.
//!   * `get-chunk <id>` — one chunk with provenance, mirroring
//!     `atlas-search get-chunk`.
//!
//! Routing follows the Atlas Q3 ruling, the same defaults the
//! deployed atlas-search clients carry:
//!
//!   * **sandbox seat → via-service by default**, with a LOUD
//!     standalone fallback. The via-service client is proxy-blind
//!     (#5597); the sandbox reaches the laptop's loopback service
//!     through the loopback forward on the shared laptop-ssh
//!     control connection — the deployed `atlas-search` wrapper's
//!     established pattern, mirrored in
//!     [`client::ensure_sandbox_forward`], not a second mechanism.
//!   * **laptop seat → standalone by default.** The seat signal is
//!     the service's own config file (`~/.local/state/atlas-search/
//!     service.json`, written by `atlas-search init`): only the
//!     serving host has one.
//!
//! Explicit routing always wins: `--via-service` / `--standalone`,
//! then `ATLAS_SEARCH_VIA=service`, then fleet.toml `[search] via`.
//!
//! "Standalone" for this domain means the kept standalone
//! `atlas-search` artifact on PATH (design §7's rollback
//! inventory): the fleet workspace deliberately carries no second
//! embedder/backend, so a standalone search delegates to that
//! binary with the caller's arguments in atlas-search's own shape,
//! inheriting its stdout byte-for-byte. Via-service searches run
//! the job protocol in-process (see [`client`]) and render through
//! the ported Python-compatible writers (see `pyjson`/`render`),
//! so both routes print what atlas-search prints.
//!
//! Ceilings are enforced **server-side**: the client sends the
//! requested ceiling and the host's client identity (atlas's
//! client.json chain — sandbox-scripts is `personal`, drew-cli is
//! `secret-bearing`) caps it. The fleet verb adds no ceiling logic
//! of its own.
//!
//! The service role is *not* this domain: it is `fleet serve search`
//! (see `crate::serve`, #5604), and the bin routes
//! `search serve` there before this client sees it. `init` and
//! `fetch-model` stay atlas-search verbs and are usage errors
//! naming that.
//!
//! Exit codes mirror atlas-search: 0 ok · 2 usage/validation ·
//! 1 service-job/backend failure surfaced without a fallback ·
//! 3 routing unavailable (no service and no standalone artifact).

use crate::{client, proto, pyjson, render};

use std::process::{Command, Stdio};

use fleet_config::Config;
use serde_json::Value as Json;

use proto::{FilterSpec, SearchMode, SearchRequest, Sensitivity, VectorBackend};

const EXIT_OK: i32 = 0;
const EXIT_FAILURE: i32 = 1;
const EXIT_USAGE: i32 = 2;
const EXIT_UNAVAILABLE: i32 = 3;

const DEFAULT_MODEL: &str = "Snowflake/snowflake-arctic-embed-m-v2.0";

pub const SEARCH_USAGE: &str = "\
usage: fleet search <query> [options]
       fleet search search <query> [options]   (atlas-search's own shape)
       fleet search get-chunk <chunk-id> [--neighbors N] [--text]
       fleet search backup [--date YYYY-MM-DD] [--skip-dedupe] [DATE]

Hybrid FTS+vector search over the Atlas corpus, with classification
filters — the atlas-search client surface (step 5, #5433).

Search options (the subset of `atlas-search search` that
translates to the wire request or to routing):
  --k N                 final results (default 10)
  --pool N              per-branch candidates, 1..=400 (default 100)
  --shard_top_k N       per-shard vector limit, 1..=400 (default 100)
  --global_top_k N      global vector limit, 1..=400 (default 100)
  --rrf_k N             reciprocal-rank fusion constant, 1..=10000 (default 10)
  --mode MODE           hybrid | fts | vector (default hybrid)
  --kind CSV            classification kind filter
  --topic CSV           topic filter
  --project CSV         project filter
  --client CSV          client filter
  --since YYYY-MM-DD    sessions created on/after (inclusive)
  --until YYYY-MM-DD    sessions created on/before (inclusive)
  --max-sensitivity LV  public | internal | private | sensitive
                        (legacy aliases: shareable | personal | local-only |
                         secret-bearing; default internal)
                        (the server clamps it to this client's ceiling —
                         drew-cli sensitive, sandbox-scripts internal)
  --group-by-session    roll chunk hits up to sessions
  --expand N            include N neighboring chunks around each hit
                        (0..=100, atlas-search's cap)
  --with-message        include the parent message text
  --no-cache            bypass the service cache reads (the fresh
                        result still lands in the cache)
  --realtime            serve only a fresh service cache entry; a
                        stale one is never served, even inside the
                        staleness window (not part of the cache key)
  --context LV          disclosure context of the destination:
                        fleet-internal (default) | hosted-per-user |
                        public-surface | local-owner. Use
                        public-surface for anything bound for GitHub:
                        it returns only public results
  --no-wait             do not block: print the service job handle
                        and return (the one-shot default waits)
  --hydrate N           hydrate the top N results to full content
                        (max 1000, atlas-search's cap)
  --raw-rows[=branches] ungrouped rows: bare for flat fused rows,
                        =branches for pre-fusion branch rows
  --text                human-readable output instead of JSON
  --model NAME          embedding model (default
                        Snowflake/snowflake-arctic-embed-m-v2.0)
  --embedder NAME       auto | fastembed | st (default auto)
  --trunc N             truncate vectors to N dims (0 = full)
  --vector-backend B    scan | index-fill | index-fixed (default scan)
  --via-service         prefer the atlas service (job protocol)
  --standalone          run standalone (the atlas-search artifact)
  --service-url URL     service base URL (env ATLAS_SEARCH_URL;
                        default http://127.0.0.1:18760)

Routing defaults (Atlas Q3): the sandbox seat prefers the service,
with a loud standalone fallback; the laptop seat (the serving host)
defaults to standalone. get-chunk is job-scoped in the protocol, so
it always runs standalone, with a loud note when via-service is in
effect — atlas-search's own shape for that verb.

get-chunk:
  fleet search get-chunk <chunk-id> [--neighbors N] [--text]
  Fetch one chunk with its provenance (session, client,
  sensitivity). --neighbors N includes N chunks either side in
  the same message; --text renders human-readable instead of
  JSON. Every other argument is forwarded verbatim to
  atlas-search get-chunk, whose own options (--context,
  --backend, --db, --vecdb, --via-service, --service-url)
  therefore work through this verb. `fleet search
  get-chunk --help` prints the verb's usage.

Provisioning (via-service): the client presents a per-seat
bearer token — ATLAS_SEARCH_TOKEN, else the JSON file at
~/.config/atlas-search/client.json (a JSON object with one
token string field, mode 0600). Identities are named in the
service config and the
server clamps --max-sensitivity to the identity's ceiling
(drew-cli secret-bearing; sandbox-scripts personal). A seat
with no client.json cannot use the service route and falls
back to standalone; see pkgs/fleet/docs/verbs.md, section
`search` — Atlas, for how a seat is provisioned.

Examples:
  fleet search 'queue broker lease' --k 5 --text
  fleet search search 'onnx build failure' --mode fts --since 2026-11-01
  fleet search get-chunk 112081 --neighbors 2 --text";

const GET_CHUNK_USAGE: &str = "\
usage: fleet search get-chunk <chunk-id> [--neighbors N] [--text]
       (any other atlas-search get-chunk option also works — below)

Fetch one chunk from the Atlas corpus with its provenance — the
chunk a `fleet search` hit named, with the session, client, and
sensitivity it came from.

  --neighbors N   include N chunks either side in the same message
  --text          human-readable output instead of JSON

The verb itself parses nothing else: every other argument is
forwarded verbatim to the standalone atlas-search artifact, so
atlas-search get-chunk's own options work through this verb
unchanged:

  --context LV    disclosure context of the destination surface
  --backend B     backend selection
  --db PATH       corpus database path
  --vecdb PATH    vector database path
  --via-service   accepted; the verb still runs standalone (below)
  --service-url U service base URL

A mistyped option is therefore answered by atlas-search, in its
own wording, not fleet's.

get-chunk is job-scoped in the search protocol, so it always runs
through the standalone atlas-search artifact, with a loud note
when via-service is in effect — atlas-search's own shape for
this verb.";

/// Which route a search takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    ViaService,
    Standalone,
}

/// Parsed `search` verb arguments (the subset of atlas-search's
/// SearchArgs that translates to the wire request or to routing;
/// standalone-only engine knobs like --backend/--db are not part
/// of this surface — the design's "no more").
#[derive(Debug, Clone)]
struct SearchArgs {
    query: String,
    k: i64,
    pool: i64,
    shard_top_k: i64,
    global_top_k: i64,
    rrf_k: i64,
    mode: String,
    kind: Option<String>,
    topic: Option<String>,
    project: Option<String>,
    client_filter: Option<String>,
    since: Option<String>,
    until: Option<String>,
    max_sensitivity: String,
    group_by_session: bool,
    expand: i64,
    with_message: bool,
    no_cache: bool,
    realtime: bool,
    context: Option<String>,
    no_wait: bool,
    hydrate: i64,
    raw_rows: Option<String>,
    text: bool,
    model: String,
    embedder: String,
    trunc: i64,
    vector_backend: String,
    via_flag: bool,
    standalone_flag: bool,
    service_url: Option<String>,
}

impl Default for SearchArgs {
    fn default() -> Self {
        let request = SearchRequest::default();
        SearchArgs {
            query: String::new(),
            k: 10,
            pool: 100,
            shard_top_k: request.shard_top_k as i64,
            global_top_k: request.global_top_k as i64,
            rrf_k: request.rrf_k as i64,
            mode: "hybrid".to_string(),
            kind: None,
            topic: None,
            project: None,
            client_filter: None,
            since: None,
            until: None,
            max_sensitivity: "internal".to_string(),
            group_by_session: false,
            expand: 0,
            with_message: false,
            no_cache: false,
            realtime: false,
            context: None,
            no_wait: false,
            hydrate: 0,
            raw_rows: None,
            text: false,
            model: DEFAULT_MODEL.to_string(),
            embedder: "auto".to_string(),
            trunc: 0,
            vector_backend: "scan".to_string(),
            via_flag: false,
            standalone_flag: false,
            service_url: None,
        }
    }
}

/// (exit code, message) — the caller prints `fleet search: <message>`.
type CliError = (i32, String);

fn usage_err(message: impl Into<String>) -> CliError {
    (EXIT_USAGE, message.into())
}

/// Validate one count flag against the service's request contract
/// (atlas-search's `count`, mirroring the server's
/// `validate_request`): `--k` at least 1, `--pool` between 1 and
/// 400, `--expand` between 0 and 100 (atlas-core's
/// MAX_EXPAND_NEIGHBORS — the fleet workspace carries no atlas
/// dependency, so the value is named here), `--hydrate` at most
/// 1000 (atlas-proto's request-validation cap), and the remaining
/// zero-is-valid counts merely non-negative. Out-of-range values
/// are a fatal (exit 2), never a silent clamp to 0 (#5407 — the
/// rule and the messages are atlas's).
fn count(flag: &str, v: i64, min: i64, max: Option<i64>) -> Result<usize, CliError> {
    if v >= min && max.is_none_or(|m| v <= m) {
        return Ok(usize::try_from(v).expect("range-checked count converts"));
    }
    let msg = match (min, max) {
        (_, Some(m)) => format!("{flag} must be between {min} and {m} (design section 2)"),
        (1, None) => format!("{flag} must be at least 1"),
        _ => format!("{flag} must not be negative"),
    };
    Err((EXIT_USAGE, msg))
}

fn split_csv(value: Option<&str>) -> Vec<String> {
    // atlas-core's split_csv: comma-split, trimmed, empties dropped.
    match value {
        None => Vec::new(),
        Some(v) => v
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    }
}

/// Take the value for a `--flag value` pair, or fail as usage.
fn take_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, CliError> {
    *i += 1;
    args.get(*i)
        .cloned()
        .ok_or_else(|| usage_err(format!("{flag} needs a value")))
}

fn parse_i64(flag: &str, value: &str) -> Result<i64, CliError> {
    value
        .parse::<i64>()
        .map_err(|_| usage_err(format!("{flag}: invalid integer {value:?}")))
}

/// The value for one flag occurrence: the inline `--flag=value`
/// value when present, else the following token.
fn flag_value(
    args: &[String],
    i: &mut usize,
    flag: &str,
    inline: Option<String>,
) -> Result<String, CliError> {
    match inline {
        Some(v) => Ok(v),
        None => take_value(args, i, flag),
    }
}

/// Switches take no value: `--text=true` is a usage error, the
/// same shape the fleet-wide verb parser gives it.
fn no_inline(flag: &str, inline: &Option<String>) -> Result<(), CliError> {
    match inline {
        Some(_) => Err(usage_err(format!("{flag} takes no value"))),
        None => Ok(()),
    }
}

/// The disclosure contexts (#12404) `--context` accepts, spelled as
/// atlas-core's `DisclosureContext::name()` spells them. The client
/// surface does not link atlas-core, so the list is pinned here and
/// checked against atlas-search's own `--context` values by test.
const DISCLOSURE_CONTEXTS: [&str; 4] = [
    "fleet-internal",
    "hosted-per-user",
    "public-surface",
    "local-owner",
];

/// Parse the search arguments (everything after the optional
/// `search` subcommand token). Exactly one positional: the query.
/// Both spellings of a value flag are accepted — `--flag value`
/// and `--flag=value` — the serve role's parser (and clap, so the
/// standalone binaries) split on `=` the same way (#13281).
fn parse_search_args(args: &[String]) -> Result<SearchArgs, CliError> {
    let mut out = SearchArgs::default();
    let mut query: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let raw = &args[i];
        let (arg, inline): (&str, Option<String>) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (raw.as_str(), None),
        };
        match arg {
            "--k" => {
                let v = flag_value(args, &mut i, "--k", inline)?;
                out.k = parse_i64("--k", &v)?;
            }
            "--pool" => {
                let v = flag_value(args, &mut i, "--pool", inline)?;
                out.pool = parse_i64("--pool", &v)?;
            }
            "--shard_top_k" | "--global_top_k" | "--rrf_k" => {
                let v = flag_value(args, &mut i, arg, inline)?;
                let value = parse_i64(arg, &v)?;
                match arg {
                    "--shard_top_k" => out.shard_top_k = value,
                    "--global_top_k" => out.global_top_k = value,
                    _ => out.rrf_k = value,
                }
            }
            "--mode" => out.mode = flag_value(args, &mut i, "--mode", inline)?,
            "--kind" => out.kind = Some(flag_value(args, &mut i, "--kind", inline)?),
            "--topic" => out.topic = Some(flag_value(args, &mut i, "--topic", inline)?),
            "--project" => out.project = Some(flag_value(args, &mut i, "--project", inline)?),
            "--client" => out.client_filter = Some(flag_value(args, &mut i, "--client", inline)?),
            "--since" => out.since = Some(flag_value(args, &mut i, "--since", inline)?),
            "--until" => out.until = Some(flag_value(args, &mut i, "--until", inline)?),
            "--max-sensitivity" => {
                out.max_sensitivity = flag_value(args, &mut i, "--max-sensitivity", inline)?
            }
            "--group-by-session" => {
                no_inline("--group-by-session", &inline)?;
                out.group_by_session = true;
            }
            "--expand" => {
                let v = flag_value(args, &mut i, "--expand", inline)?;
                out.expand = parse_i64("--expand", &v)?;
            }
            "--with-message" => {
                no_inline("--with-message", &inline)?;
                out.with_message = true;
            }
            "--no-cache" => {
                no_inline("--no-cache", &inline)?;
                out.no_cache = true;
            }
            "--realtime" => {
                no_inline("--realtime", &inline)?;
                out.realtime = true;
            }
            "--context" => out.context = Some(flag_value(args, &mut i, "--context", inline)?),
            "--no-wait" => {
                no_inline("--no-wait", &inline)?;
                out.no_wait = true;
            }
            "--hydrate" => {
                let v = flag_value(args, &mut i, "--hydrate", inline)?;
                out.hydrate = parse_i64("--hydrate", &v)?;
            }
            "--raw-rows" => {
                out.raw_rows = Some(inline.unwrap_or_else(|| "ungrouped".to_string()));
            }
            "--text" => {
                no_inline("--text", &inline)?;
                out.text = true;
            }
            "--model" => out.model = flag_value(args, &mut i, "--model", inline)?,
            "--embedder" => out.embedder = flag_value(args, &mut i, "--embedder", inline)?,
            "--trunc" => {
                let v = flag_value(args, &mut i, "--trunc", inline)?;
                out.trunc = parse_i64("--trunc", &v)?;
            }
            "--vector-backend" => {
                out.vector_backend = flag_value(args, &mut i, "--vector-backend", inline)?
            }
            "--via-service" => {
                no_inline("--via-service", &inline)?;
                out.via_flag = true;
            }
            "--standalone" => {
                no_inline("--standalone", &inline)?;
                out.standalone_flag = true;
            }
            "--service-url" => {
                out.service_url = Some(flag_value(args, &mut i, "--service-url", inline)?)
            }
            "--help" | "-h" => return Err((EXIT_OK, "__help__".to_string())),
            other if other.starts_with('-') => {
                return Err(usage_err(format!("unknown option {raw:?}")));
            }
            other => {
                if query.is_some() {
                    return Err(usage_err(format!(
                        "unexpected extra argument {other:?} (the query is one positional)"
                    )));
                }
                query = Some(other.to_string());
            }
        }
        i += 1;
    }
    out.query = query.ok_or_else(|| usage_err("a query is required"))?;
    if out.via_flag && out.standalone_flag {
        return Err(usage_err(
            "--via-service and --standalone are mutually exclusive",
        ));
    }
    if let Some(context) = out.context.as_deref() {
        if !DISCLOSURE_CONTEXTS.contains(&context) {
            return Err(usage_err(format!(
                "invalid --context {context:?}: expected one of {}",
                DISCLOSURE_CONTEXTS.join(", ")
            )));
        }
    }
    Ok(out)
}

/// Routing resolution, in precedence order: explicit flags, the
/// atlas env, fleet.toml `[search] via`, then the Q3 host default
/// (serving host → standalone; any other seat → via-service).
fn resolve_route(parsed: &SearchArgs, config: &Config) -> Route {
    if parsed.via_flag {
        return Route::ViaService;
    }
    if parsed.standalone_flag {
        return Route::Standalone;
    }
    if client::via_env() {
        return Route::ViaService;
    }
    match config.search_via().as_deref() {
        Some("service") => return Route::ViaService,
        Some("standalone") => return Route::Standalone,
        _ => {}
    }
    if client::serving_host_marker().exists() {
        Route::Standalone
    } else {
        Route::ViaService
    }
}

/// Translate the parsed surface into the wire request — the same
/// translation atlas-search's `proto_search_request` performs,
/// including its counts validation first (#5407).
fn proto_request(parsed: &SearchArgs) -> Result<SearchRequest, CliError> {
    let k = count("--k", parsed.k, 1, None)?;
    let pool = count("--pool", parsed.pool, 1, Some(400))?;
    // Mirror SearchParametersV1::validate; parity tests use that type as oracle.
    let shard_top_k = count("--shard_top_k", parsed.shard_top_k, 1, Some(400))?;
    let global_top_k = count("--global_top_k", parsed.global_top_k, 1, Some(400))?;
    let rrf_k = count("--rrf_k", parsed.rrf_k, 1, Some(10_000))?;
    let expand = count("--expand", parsed.expand, 0, Some(100))?;
    let hydrate = count("--hydrate", parsed.hydrate, 0, Some(1000))?;
    let raw_mode = match parsed.raw_rows.as_deref() {
        None => crate::proto::RawMode::Off,
        Some("ungrouped") => crate::proto::RawMode::Ungrouped,
        Some("branches") => crate::proto::RawMode::Branches,
        Some(other) => {
            return Err(usage_err(format!(
                "--raw-rows expects no value (ungrouped) or =branches, got {other:?}"
            )));
        }
    };
    let trunc = count("--trunc", parsed.trunc, 0, None)?;
    let mode = SearchMode::from_name(&parsed.mode)
        .ok_or_else(|| usage_err(format!("--mode: unknown mode {:?}", parsed.mode)))?;
    let vector_backend = VectorBackend::from_name(&parsed.vector_backend).ok_or_else(|| {
        usage_err(format!(
            "--vector-backend: unknown backend {:?}",
            parsed.vector_backend
        ))
    })?;
    let ceiling = Sensitivity::from_cli_name(&parsed.max_sensitivity).ok_or_else(|| {
        usage_err(format!(
            "--max-sensitivity: unknown sensitivity {:?}",
            parsed.max_sensitivity
        ))
    })?;
    match parsed.embedder.as_str() {
        "auto" | "fastembed" | "st" => {}
        other => {
            return Err(usage_err(format!("--embedder: unknown embedder {other:?}")));
        }
    }
    Ok(SearchRequest {
        query: parsed.query.clone(),
        mode,
        filters: FilterSpec {
            kind: split_csv(parsed.kind.as_deref()),
            topic: split_csv(parsed.topic.as_deref()),
            project: split_csv(parsed.project.as_deref()),
            client: split_csv(parsed.client_filter.as_deref()),
            since: parsed.since.clone(),
            until: parsed.until.clone(),
            dimensions: Default::default(),
        },
        // Unknown ceiling names reject here before a via-service
        // request is submitted. Standalone routing delegates the same
        // names to atlas-search's validator.
        ceiling,
        corpora: Vec::new(),
        k,
        pool,
        shard_top_k,
        global_top_k,
        rrf_k,
        group_by_session: parsed.group_by_session,
        expand,
        with_message: parsed.with_message,
        no_cache: parsed.no_cache,
        realtime: parsed.realtime,
        // The one-shot implies --wait (design s3.3); --no-wait
        // is the opt-out.
        wait: !parsed.no_wait,
        hydrate,
        raw_mode,
        model: parsed.model.clone(),
        embedder: parsed.embedder.clone(),
        trunc,
        vector_backend,
        page_limit: None,
        context: parsed.context.clone(),
        launchpad_user: None,
    })
}

fn print_output(out: &Json, text: bool) {
    if text {
        println!("{}", render::render_text(out));
    } else {
        println!("{}", pyjson::dumps_pretty(out));
    }
}

/// The shipped fallback contract, atlas-search's wording with the
/// fleet prefix: warn loudly on stderr...
fn via_fallback_warning(detail: &str) {
    eprintln!("fleet search: warning: --via-service: {detail}; falling back to standalone");
}

/// Run the standalone atlas-search artifact with the given
/// atlas-shaped argv, inheriting stdio, and propagate its exit
/// code. Absent artifact → exit 3 (routing unavailable), never a
/// silent success.
fn delegate(argv: &[String]) -> i32 {
    let mut cmd = Command::new("atlas-search");
    cmd.args(argv)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    // The delegation is a *standalone* run: never let an ambient
    // ATLAS_SEARCH_VIA from the caller's environment silently
    // re-route it (the sandbox wrapper makes its own via decision
    // from its health probe, as it does for direct callers).
    cmd.env_remove("ATLAS_SEARCH_VIA");
    match cmd.status() {
        Ok(status) => status.code().unwrap_or(EXIT_FAILURE),
        Err(e) => {
            eprintln!(
                "fleet search: the standalone atlas-search artifact is not available on PATH ({e}); \
                 standalone searches and get-chunk need it (it is the search domain's kept standalone, design section 7)"
            );
            EXIT_UNAVAILABLE
        }
    }
}

/// The standalone argv for a search invocation: the caller's raw
/// args with the `search` subcommand made explicit and the
/// fleet-only routing flags removed (atlas-search has no
/// --standalone; its --via-service must not ride along either,
/// since this run exists precisely because via was declined or
/// already failed).
fn standalone_search_argv(raw: &[String]) -> Vec<String> {
    let mut out = vec!["search".to_string()];
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--via-service" | "--standalone" => {}
            "--service-url" => {
                i += 1; // also drop its value
            }
            other => out.push(other.to_string()),
        }
        i += 1;
    }
    out
}

fn cmd_search(config: &Config, raw: &[String]) -> i32 {
    // atlas-search's own subcommand token, when present, is
    // consumed; `fleet search <query>` is the same surface with
    // the token implied.
    let body: &[String] = if raw.first().map(|s| s.as_str()) == Some("search") {
        &raw[1..]
    } else {
        raw
    };
    let parsed = match parse_search_args(body) {
        Ok(p) => p,
        Err((EXIT_OK, _)) => {
            println!("{SEARCH_USAGE}");
            return EXIT_OK;
        }
        Err((code, msg)) => {
            eprintln!("fleet search: {msg}");
            return code;
        }
    };
    match resolve_route(&parsed, config) {
        Route::Standalone => delegate(&standalone_search_argv(body)),
        Route::ViaService => {
            // Count validation comes first (#5407): before any
            // service attempt, so an out-of-range count fails
            // identically whether or not a service is running.
            let request = match proto_request(&parsed) {
                Ok(r) => r,
                Err((code, msg)) => {
                    eprintln!("fleet search: {msg}");
                    return code;
                }
            };
            let base = parsed
                .service_url
                .clone()
                .or_else(|| config.search_url())
                .map(|u| u.trim_end_matches('/').to_string())
                .unwrap_or_else(|| client::base_url(None));
            // The sandbox seat's reachability step (the wrapper
            // pattern); a no-op where the service is directly
            // reachable or no wrapper tooling exists.
            client::ensure_sandbox_forward(&base);
            match client::search(&base, &request) {
                Ok(out) => {
                    print_output(&out, parsed.text);
                    EXIT_OK
                }
                Err(detail) => {
                    via_fallback_warning(&detail);
                    delegate(&standalone_search_argv(body))
                }
            }
        }
    }
}

/// Whether a `get-chunk` invocation asks for the verb's own help
/// (`--help`/`-h` anywhere in its arguments; raw includes the
/// `get-chunk` token).
fn get_chunk_wants_help(raw: &[String]) -> bool {
    raw.iter().any(|a| a == "--help" || a == "-h")
}

fn cmd_get_chunk(config: &Config, raw: &[String]) -> i32 {
    // The verb answers its own help (#12782): a help flag is never
    // delegated to the standalone artifact as a chunk argument.
    if get_chunk_wants_help(raw) {
        println!("{GET_CHUNK_USAGE}");
        return EXIT_OK;
    }
    // raw includes the `get-chunk` token. The verb always serves
    // standalone (job-scoped in the protocol — atlas-search's own
    // shape); when via-service was *requested* (flag, env, or
    // config — the seat default does not request it), say so
    // loudly first, with the probed detail, mirroring
    // atlas-search's note.
    let via_requested = raw.iter().any(|a| a == "--via-service")
        || client::via_env()
        || config.search_via().as_deref() == Some("service");
    if via_requested {
        let base = client::base_url(None);
        via_fallback_warning(&client::get_chunk_fallback_detail(&base));
    }
    let mut argv: Vec<String> = vec!["get-chunk".to_string()];
    argv.extend(raw[1..].iter().cloned());
    delegate(&argv)
}

/// The domain entry point: `fleet search ...` (and the
/// `atlas-search` argv0 route, whose args arrive in atlas-search's
/// own shape).
pub fn run(config: &Config, args: &[String]) -> i32 {
    match args.first().map(|s| s.as_str()) {
        None => {
            eprintln!("{SEARCH_USAGE}");
            EXIT_USAGE
        }
        Some("get-chunk") => cmd_get_chunk(config, args),
        Some("backup") => crate::backup::run_cmd(args),
        Some("serve") => {
            // Unreachable through the fleet binary, which routes
            // `search serve` to the serve role before this client
            // surface runs (and `fleet help search` lists the verb
            // because that route exists) — name the routed shape,
            // not a rejection of the verb itself (#13281).
            eprintln!(
                "fleet search: 'serve' is the service role, not a client verb — \
                 `fleet search serve` is routed to `fleet serve search`; \
                 run that for the Atlas service"
            );
            EXIT_USAGE
        }
        Some("init") | Some("fetch-model") => {
            eprintln!(
                "fleet search: '{0}' is an atlas-search service verb, not part of the fleet \
                 search client surface — `init` and `fetch-model` stay on the \
                 standalone atlas-search artifact",
                args[0]
            );
            EXIT_USAGE
        }
        Some("--version") | Some("-V") => {
            // The version shortcut takes no trailing arguments: like
            // the queue domain (#5603), a trailing argument is a usage
            // error naming it, not silently discarded success — a real
            // verb after the flag () was
            // swallowed whole with exit 0 (#5607).
            if let Some(extra) = args.get(1) {
                eprintln!("fleet search: unexpected argument {extra} for {}", args[0]);
                eprintln!("{SEARCH_USAGE}");
                return EXIT_USAGE;
            }
            println!("fleet search {}", env!("CARGO_PKG_VERSION"));
            EXIT_OK
        }
        _ => cmd_search(config, args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn version_shortcut_rejects_trailing_arguments() {
        // #5607:  printed the version and exited
        // 0, swallowing a real verb. Bare flags stay accepted.
        let config = Config::default();
        for flag in ["--version", "-V"] {
            assert_eq!(
                run(&config, &args(&[flag, "--bogus"])),
                EXIT_USAGE,
                "{flag} must reject a trailing argument"
            );
            assert_eq!(
                run(&config, &args(&[flag, "get-chunk"])),
                EXIT_USAGE,
                "{flag} must reject a trailing verb"
            );
            assert_eq!(
                run(&config, &args(&[flag])),
                EXIT_OK,
                "bare {flag} stays accepted"
            );
        }
    }

    #[test]
    fn count_validation_mirrors_the_service_contract() {
        // The oracle is atlas-search's own count test (#5407).
        assert_eq!(count("--k", 1, 1, None), Ok(1));
        assert_eq!(count("--k", 10, 1, None), Ok(10));
        assert_eq!(
            count("--k", 0, 1, None).unwrap_err(),
            (2, "--k must be at least 1".to_string())
        );
        assert!(count("--k", -1, 1, None).is_err());
        assert_eq!(count("--pool", 400, 1, Some(400)), Ok(400));
        assert_eq!(
            count("--pool", 401, 1, Some(400)).unwrap_err(),
            (
                2,
                "--pool must be between 1 and 400 (design section 2)".to_string()
            )
        );
        assert!(count("--pool", 0, 1, Some(400)).is_err());
        for flag in ["--expand", "--trunc"] {
            assert_eq!(count(flag, 0, 0, None), Ok(0), "{flag}");
            assert_eq!(
                count(flag, -1, 0, None).unwrap_err(),
                (2, format!("{flag} must not be negative")),
                "{flag}"
            );
        }
    }

    #[test]
    fn retrieval_knobs_reach_the_wire_with_atlas_names() {
        // Oracle: atlas-proto's flattened SearchParametersV1 wire contract.
        for flags in [
            args(&[
                "q",
                "--shard_top_k",
                "17",
                "--global_top_k",
                "23",
                "--rrf_k",
                "61",
            ]),
            args(&["q", "--shard_top_k=17", "--global_top_k=23", "--rrf_k=61"]),
        ] {
            let parsed = parse_search_args(&flags).unwrap();
            let wire = serde_json::to_value(proto_request(&parsed).unwrap()).unwrap();
            let atlas: atlas_proto::SearchRequest = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(wire["shard_top_k"], 17);
            assert_eq!(wire["global_top_k"], 23);
            assert_eq!(wire["rrf_k"], 61);
            assert_eq!(atlas.parameters.shard_top_k, 17);
            assert_eq!(atlas.parameters.global_top_k, 23);
            assert_eq!(atlas.parameters.rrf_k, 61);
            assert_eq!(standalone_search_argv(&flags)[1..], flags);
        }
    }

    #[test]
    fn retrieval_knob_defaults_match_old_requests_and_atlas() {
        // Oracle: omitted fields in old clients retain Atlas's versioned defaults.
        let old: SearchRequest = serde_json::from_value(serde_json::json!({"query": "q"})).unwrap();
        let cli = proto_request(&parse_search_args(&args(&["q"])).unwrap()).unwrap();
        let atlas = atlas_proto::SearchParametersV1::default();
        for request in [old, cli] {
            let wire = serde_json::to_value(request).unwrap();
            assert_eq!(wire["shard_top_k"], atlas.shard_top_k);
            assert_eq!(wire["global_top_k"], atlas.global_top_k);
            assert_eq!(wire["rrf_k"], atlas.rrf_k);
        }
    }

    #[test]
    fn retrieval_knobs_refuse_invalid_values_before_network() {
        // Oracle: the shared Atlas bounds; cmd_search must return usage before
        // touching even a deliberately invalid service URL or spawning fallback.
        for (flag, values) in [
            ("--shard_top_k", vec!["0", "-1", "401", "abc"]),
            ("--global_top_k", vec!["0", "-1", "401", "abc"]),
            ("--rrf_k", vec!["0", "-1", "10001", "abc"]),
        ] {
            for value in values {
                let argv = args(&[
                    "q",
                    flag,
                    value,
                    "--via-service",
                    "--service-url",
                    "not-a-url",
                ]);
                let err = parse_search_args(&argv)
                    .and_then(|p| proto_request(&p))
                    .unwrap_err();
                assert_eq!(err.0, EXIT_USAGE, "{flag} {value}");
                assert_eq!(cmd_search(&Config::default(), &argv), EXIT_USAGE);
            }
            assert!(parse_search_args(&args(&["q", flag])).is_err());
        }
    }

    proptest::proptest! {
        #[test]
        fn retrieval_knob_validation_matches_atlas(
            shard_top_k in 0usize..=450,
            global_top_k in 0usize..=450,
            rrf_k in 0usize..=10_050,
        ) {
            // Oracle: the contract-of-record's validation and flattened wire shape.
            let oracle = atlas_proto::SearchParametersV1 {
                shard_top_k,
                global_top_k,
                rrf_k,
                ..Default::default()
            };
            let parsed = parse_search_args(&args(&[
                "q",
                &format!("--shard_top_k={shard_top_k}"),
                &format!("--global_top_k={global_top_k}"),
                &format!("--rrf_k={rrf_k}"),
            ])).unwrap();
            let actual = proto_request(&parsed);
            proptest::prop_assert_eq!(actual.is_ok(), oracle.validate(0).is_ok());
            if let Ok(request) = actual {
                let atlas: atlas_proto::SearchRequest = serde_json::from_value(
                    serde_json::to_value(request).unwrap()
                ).unwrap();
                proptest::prop_assert_eq!(atlas.parameters.shard_top_k, shard_top_k);
                proptest::prop_assert_eq!(atlas.parameters.global_top_k, global_top_k);
                proptest::prop_assert_eq!(atlas.parameters.rrf_k, rrf_k);
            }
        }
    }

    #[test]
    fn realtime_and_context_reach_the_request() {
        // #18936: both flags parse and land on the wire request.
        let p = parse_search_args(&args(&["q"])).unwrap();
        assert!(!p.realtime);
        assert_eq!(p.context, None);
        let req = proto_request(&p).unwrap();
        assert!(!req.realtime);
        assert_eq!(req.context, None);

        let p =
            parse_search_args(&args(&["q", "--realtime", "--context", "public-surface"])).unwrap();
        assert!(p.realtime);
        assert_eq!(p.context.as_deref(), Some("public-surface"));
        let req = proto_request(&p).unwrap();
        assert!(req.realtime);
        assert_eq!(req.context.as_deref(), Some("public-surface"));

        for context in DISCLOSURE_CONTEXTS {
            let p = parse_search_args(&args(&["q", &format!("--context={context}")])).unwrap();
            assert_eq!(p.context.as_deref(), Some(context));
        }
    }

    #[test]
    fn invalid_context_and_valued_realtime_are_usage_errors() {
        let err = parse_search_args(&args(&["q", "--context", "public"])).unwrap_err();
        assert_eq!(err.0, EXIT_USAGE);
        assert!(err.1.contains("invalid --context"), "{}", err.1);
        let err = parse_search_args(&args(&["q", "--realtime=yes"])).unwrap_err();
        assert_eq!(err, (EXIT_USAGE, "--realtime takes no value".to_string()));
        assert!(parse_search_args(&args(&["q", "--context"])).is_err());
    }

    #[test]
    fn fleet_search_cli_sensitivity_names_are_canonical_and_legacy_inputs_match() {
        // Oracle: #13506's four-rung golden map. Each canonical name and
        // retired CLI alias must produce the same effective enum rung.
        let golden = [
            ("public", "shareable", Sensitivity::Public),
            ("internal", "personal", Sensitivity::Internal),
            ("private", "local-only", Sensitivity::Private),
            ("sensitive", "secret-bearing", Sensitivity::Sensitive),
        ];

        let help = SEARCH_USAGE
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(help.contains("public | internal | private | sensitive"));
        assert!(
            help.contains("legacy aliases: shareable | personal | local-only | secret-bearing")
        );
        assert!(help.contains("default internal"));

        let defaults = parse_search_args(&args(&["q"])).unwrap();
        assert_eq!(defaults.max_sensitivity, "internal");
        assert_eq!(
            proto_request(&defaults).unwrap().ceiling,
            Sensitivity::Internal
        );

        for (canonical, legacy, expected) in golden {
            let canonical_args = args(&["q", "--max-sensitivity", canonical]);
            let legacy_args = args(&["q", "--max-sensitivity", legacy]);
            let canonical_request =
                proto_request(&parse_search_args(&canonical_args).unwrap()).unwrap();
            let legacy_request = proto_request(&parse_search_args(&legacy_args).unwrap()).unwrap();
            assert_eq!(canonical_request.ceiling, expected, "canonical {canonical}");
            assert_eq!(legacy_request.ceiling, expected, "legacy {legacy}");
        }

        let unknown = parse_search_args(&args(&["q", "--max-sensitivity", "bogus"])).unwrap();
        assert!(
            proto_request(&unknown).is_err(),
            "unknown CLI ceilings reject before service use"
        );

        // Stored-label interpretation remains on its historical spellings.
        assert_eq!(
            Sensitivity::from_name("personal"),
            Some(Sensitivity::Internal)
        );
        assert_eq!(Sensitivity::from_name("internal"), None);
    }

    #[test]
    fn parse_defaults_match_atlas_search() {
        let p = parse_search_args(&args(&["rust error handling"])).unwrap();
        assert_eq!(p.query, "rust error handling");
        assert_eq!(p.k, 10);
        assert_eq!(p.pool, 100);
        assert_eq!(p.mode, "hybrid");
        assert_eq!(p.max_sensitivity, "internal");
        let req = proto_request(&p).unwrap();
        assert_eq!(req.k, 10);
        assert_eq!(req.pool, 100);
        assert_eq!(req.ceiling, Sensitivity::Internal);
        assert_eq!(req.mode, proto::SearchMode::Hybrid);
        assert_eq!(req.vector_backend, proto::VectorBackend::Scan);
    }

    #[test]
    fn parse_filters_and_flags_translate() {
        let p = parse_search_args(&args(&[
            "q",
            "--kind",
            "note, decision",
            "--since",
            "2026-01-01",
            "--max-sensitivity",
            "secret-bearing",
            "--group-by-session",
            "--mode",
            "fts",
            "--k",
            "25",
        ]))
        .unwrap();
        let req = proto_request(&p).unwrap();
        assert_eq!(
            req.filters.kind,
            vec!["note".to_string(), "decision".to_string()]
        );
        assert_eq!(req.filters.since.as_deref(), Some("2026-01-01"));
        assert_eq!(req.ceiling, Sensitivity::Sensitive);
        assert!(req.group_by_session);
        assert_eq!(req.mode, proto::SearchMode::Fts);
        assert_eq!(req.k, 25);
    }

    #[test]
    fn parse_rejects_conflicts_and_extras() {
        assert!(parse_search_args(&args(&["q", "--via-service", "--standalone"])).is_err());
        assert!(parse_search_args(&args(&["q", "extra"])).is_err());
        assert!(parse_search_args(&args(&["--k"])).is_err());
        assert!(parse_search_args(&args(&[])).is_err());
        assert!(parse_search_args(&args(&["q", "--bogus"])).is_err());
        assert!(
            proto_request(&parse_search_args(&args(&["q", "--pool", "401"])).unwrap()).is_err()
        );
    }

    #[test]
    fn parse_accepts_equals_spelling_like_the_serve_parser() {
        // #13281: the serve role's parser (and clap) accept
        // `--flag=value`; the client parser now splits the same
        // way, so both spellings parse identically.
        let spaced = parse_search_args(&args(&["q", "--k", "5", "--mode", "fts"])).unwrap();
        let joined = parse_search_args(&args(&["q", "--k=5", "--mode=fts"])).unwrap();
        assert_eq!(joined.k, spaced.k);
        assert_eq!(joined.mode, spaced.mode);
        assert_eq!(
            parse_search_args(&args(&["q", "--raw-rows=branches"]))
                .unwrap()
                .raw_rows
                .as_deref(),
            Some("branches")
        );
        // A value on a switch is a usage error, and an unknown
        // joined option names the whole token.
        assert!(parse_search_args(&args(&["q", "--text=true"])).is_err());
        let err = parse_search_args(&args(&["q", "--bogus=3"])).unwrap_err();
        assert_eq!(err.1, "unknown option \"--bogus=3\"");
    }

    #[test]
    fn proto_request_applies_atlas_expand_and_hydrate_caps() {
        // #13281: atlas-search caps --expand at 100 (atlas-core's
        // MAX_EXPAND_NEIGHBORS) and --hydrate at 1000 (atlas-proto's
        // request validation); the fleet request builder checked
        // only >= 0.
        let at_caps =
            parse_search_args(&args(&["q", "--expand", "100", "--hydrate", "1000"])).unwrap();
        assert!(proto_request(&at_caps).is_ok());
        let over_expand = parse_search_args(&args(&["q", "--expand", "101"])).unwrap();
        assert_eq!(
            proto_request(&over_expand).unwrap_err(),
            (
                2,
                "--expand must be between 0 and 100 (design section 2)".to_string()
            )
        );
        let over_hydrate = parse_search_args(&args(&["q", "--hydrate", "1001"])).unwrap();
        assert_eq!(
            proto_request(&over_hydrate).unwrap_err(),
            (
                2,
                "--hydrate must be between 0 and 1000 (design section 2)".to_string()
            )
        );
    }

    #[test]
    fn service_verbs_answer_from_the_client_surface() {
        // #13281: `fleet search serve` starts the service (the bin
        // routes it to `fleet serve search` before this surface
        // runs); the branch here only answers direct callers and
        // stays a usage exit. init/fetch-model stay rejected.
        let config = Config::default();
        assert_eq!(run(&config, &args(&["serve"])), EXIT_USAGE);
        assert_eq!(run(&config, &args(&["init"])), EXIT_USAGE);
        assert_eq!(run(&config, &args(&["fetch-model"])), EXIT_USAGE);
    }

    #[test]
    fn standalone_argv_strips_routing_flags_and_names_the_verb() {
        let raw = args(&[
            "q",
            "--via-service",
            "--service-url",
            "http://x:1",
            "--k",
            "5",
        ]);
        assert_eq!(
            standalone_search_argv(&raw),
            args(&["search", "q", "--k", "5"])
        );
        let plain = args(&["hello world", "--text"]);
        assert_eq!(
            standalone_search_argv(&plain),
            args(&["search", "hello world", "--text"])
        );
    }

    #[test]
    fn split_csv_matches_atlas_core() {
        assert_eq!(split_csv(None), Vec::<String>::new());
        assert_eq!(split_csv(Some("")), Vec::<String>::new());
        assert_eq!(
            split_csv(Some("a, b ,,c")),
            vec!["a".to_string(), "b".to_string(), "c".to_string()]
        );
    }

    #[test]
    fn get_chunk_help_flag_is_recognized() {
        // #12782: `get-chunk --help` must be answered by the fleet
        // client with the verb's own usage, never delegated to the
        // standalone artifact as if it were a chunk argument.
        assert!(get_chunk_wants_help(&args(&["get-chunk", "--help"])));
        assert!(get_chunk_wants_help(&args(&["get-chunk", "-h"])));
        assert!(get_chunk_wants_help(&args(&[
            "get-chunk",
            "112081",
            "--help"
        ])));
        assert!(!get_chunk_wants_help(&args(&["get-chunk", "112081"])));
        assert!(!get_chunk_wants_help(&args(&[
            "get-chunk",
            "112081",
            "--neighbors",
            "2"
        ])));
    }
}
