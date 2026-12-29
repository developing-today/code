//! ABI scope: host-side Rust CLI command (`id graph query-ir`); defines no
//! C/WASM FFI exports or Roc platform shims. Guest-to-host ABI contracts live
//! in `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`.
//!
//! CLI handler for `id graph query-ir` backed by `id_store::graph_query_ir`.
//!
//! Reads a JSON [`GraphQuerySpec`] (`kind: "scan"` or `kind: "join"`) from
//! `--query <PATH>` or stdin, opens the persistent `redb` [`GraphIndex`],
//! enforces an explicit fail-closed [`GraphReadPolicy`], runs [`GraphQueryIR`]
//! or [`GraphJoinIR`] with optional deterministic sort, bounded
//! intermediate-row cap, and base64 cursor pagination, and prints
//! deterministic JSON to stdout.

use std::collections::BTreeSet;
use std::io::{self, Read as _};
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use id_core::graph::cursor::Cursor;
use id_core::graph::query::{
    DisclosureProfile, GraphReadPolicy, Profile, Query as CoreQuery, Row as CoreRow,
    TermPattern as CoreTermPattern, TriplePattern as CoreTriplePattern, Variable,
};
use id_core::graph::term::{ObjectRef, Term};
use id_core::hex::hex_encode;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use id_store::graph_index::{GraphIndex, IndexedTriple, Pattern, ROW_CEILING};
use id_store::graph_query_ir::{
    GraphJoinIR, GraphQueryIR, HARD_MAX_INTERMEDIATE_ROWS, JoinSortSpec, QueryError, SortDirection,
};
use serde::{Deserialize, Serialize};

use crate::cli::graph::{GraphQueryIrArgs, GraphSortDir};

/// JSON query input accepted by `id graph query-ir`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GraphQuerySpec {
    /// Single fixed-graph pattern evaluated by [`GraphQueryIR::scan`].
    Scan {
        /// 64-hex-char logical graph ID.
        graph: String,
        /// Optional exact subject term.
        #[serde(default)]
        subject: Option<TermSpec>,
        /// Optional exact predicate term.
        #[serde(default)]
        predicate: Option<TermSpec>,
        /// Optional exact object term.
        #[serde(default)]
        object: Option<TermSpec>,
    },
    /// Multi-pattern conjunctive join evaluated by [`GraphJoinIR::execute`].
    Join {
        /// Conjunctive triple patterns (`1..=8`).
        patterns: Vec<JoinPatternSpec>,
        /// Bound variable names projected into each output row.
        projection: Vec<String>,
        /// Optional page size override (`1..=1000`).
        #[serde(default)]
        limit: Option<u32>,
        /// Optional base64-encoded continuation cursor from the prior page.
        #[serde(default)]
        cursor: Option<String>,
        /// Optional deterministic sort specification.
        #[serde(default)]
        sort: Option<SortSpec>,
        /// Optional bounded intermediate-row cap (`1..=HARD_MAX_INTERMEDIATE_ROWS`).
        #[serde(default)]
        max_intermediate_rows: Option<usize>,
    },
}

/// One triple pattern inside a [`GraphQuerySpec::Join`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinPatternSpec {
    /// Optional 64-hex-char logical graph ID.
    #[serde(default)]
    pub graph: Option<String>,
    /// Optional subject variable or exact term (`null`/omitted = wildcard).
    #[serde(default)]
    pub subject: Option<TermPatternSpec>,
    /// Optional predicate variable or exact term (`null`/omitted = wildcard).
    #[serde(default)]
    pub predicate: Option<TermPatternSpec>,
    /// Optional object variable or exact term (`null`/omitted = wildcard).
    #[serde(default)]
    pub object: Option<TermPatternSpec>,
}

/// One term pattern position inside a [`JoinPatternSpec`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TermPatternSpec {
    /// Variable binding or join key.
    Var(String),
    /// Exact canonical term match.
    Exact(TermSpec),
}

/// JSON encoding of an [`id_core::graph::term::Term`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TermSpec {
    /// Typed opaque bytes (UTF-8 `text` or raw `hex`, never both).
    Typed(TypedTermSpec),
    /// Content reference (`profile` defaults to `"raw-blake3-256"`).
    Content(RefTermSpec),
    /// Signed-envelope reference (`profile` defaults to `"raw-blake3-256"`).
    Envelope(RefTermSpec),
}

/// Payload for [`TermSpec::Typed`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypedTermSpec {
    /// Application-assigned type tag.
    pub type_tag: u64,
    /// UTF-8 string bytes (mutually exclusive with `hex`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Lowercase/uppercase hex-encoded raw bytes (mutually exclusive with `text`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hex: Option<String>,
}

/// Payload for [`TermSpec::Content`] or [`TermSpec::Envelope`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefTermSpec {
    /// Hash profile token (defaults to `"raw-blake3-256"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// 64-hex-char 32-byte digest.
    pub digest: String,
}

/// Optional deterministic sort specification inside a [`GraphQuerySpec::Join`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SortSpec {
    /// Bound variable name to sort by.
    pub variable: String,
    /// Sort direction (`asc` or `desc`).
    #[serde(default = "default_sort_direction")]
    pub direction: SortDirection,
}

const fn default_sort_direction() -> SortDirection {
    SortDirection::Asc
}

#[derive(Debug, Serialize)]
struct ScanOutput {
    kind: &'static str,
    rows: Vec<ScanRowOutput>,
    next_cursor: Option<String>,
    complete: bool,
    cost: ScanCostOutput,
}

#[derive(Debug, Serialize)]
struct ScanRowOutput {
    graph: String,
    record: String,
    index: u32,
    subject: TermSpec,
    predicate: TermSpec,
    object: TermSpec,
}

#[derive(Debug, Serialize)]
struct ScanCostOutput {
    scanned_rows: u64,
    scanned_bytes: u64,
}

#[derive(Debug, Serialize)]
struct JoinOutput {
    kind: &'static str,
    projection: Vec<String>,
    rows: Vec<JoinRowOutput>,
    next_cursor: Option<String>,
    complete: bool,
    cost: JoinCostOutput,
    sort: Option<SortSpec>,
    max_intermediate_rows: usize,
}

#[derive(Debug, Serialize)]
struct JoinRowOutput {
    values: Vec<TermSpec>,
    matched: Vec<MatchedRefOutput>,
}

#[derive(Debug, Serialize)]
struct MatchedRefOutput {
    record: String,
    index: u32,
}

#[derive(Debug, Serialize)]
struct JoinCostOutput {
    scanned: u64,
    returned: u32,
}

struct CliReadPolicy {
    allow_all: bool,
    allowed: BTreeSet<[u8; DIGEST_BYTES]>,
    epoch: u64,
    disclosure: DisclosureProfile,
}

impl GraphReadPolicy for CliReadPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        self.allow_all || self.allowed.contains(graph.as_bytes())
    }

    fn authority_generation(&self) -> u64 {
        self.epoch
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        self.disclosure
    }
}

fn decode_hex_nibble(byte: u8, field: &str) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => bail!("{field} contains non-hex byte 0x{byte:02x}"),
    }
}

fn decode_hex_bytes(input: &str, field: &str) -> Result<Vec<u8>> {
    let trimmed = input.trim();
    if !trimmed.len().is_multiple_of(2) {
        bail!(
            "{field} must have an even number of hex characters, got {}",
            trimmed.len()
        );
    }
    let bytes = trimmed.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for idx in (0..bytes.len()).step_by(2) {
        let hi = decode_hex_nibble(bytes[idx], field)?;
        let lo = decode_hex_nibble(bytes[idx + 1], field)?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn parse_hex_32(input: &str, field: &str) -> Result<[u8; DIGEST_BYTES]> {
    let trimmed = input.trim();
    if trimmed.len() != DIGEST_BYTES * 2 {
        bail!(
            "{field} must be exactly 64 hex characters, got {}",
            trimmed.len()
        );
    }
    let bytes = decode_hex_bytes(trimmed, field)?;
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| anyhow::anyhow!("{field} must decode to exactly 32 bytes"))
}

fn parse_profile(token: Option<&str>) -> Result<HashProfile> {
    match token {
        None => Ok(HashProfile::RawBlake3_256),
        Some(t) => {
            HashProfile::from_token(t).with_context(|| format!("unknown hash profile `{t}`"))
        }
    }
}

fn term_from_spec(spec: &TermSpec) -> Result<Term> {
    match spec {
        TermSpec::Typed(typed) => {
            let bytes = match (&typed.text, &typed.hex) {
                (Some(text), None) => text.as_bytes().to_vec(),
                (None, Some(hex)) => decode_hex_bytes(hex, "term.hex")?,
                (Some(_), Some(_)) => bail!("typed term must set either `text` or `hex`, not both"),
                (None, None) => bail!("typed term must set either `text` or `hex`"),
            };
            Ok(Term::Typed {
                type_tag: typed.type_tag,
                bytes,
            })
        }
        TermSpec::Content(r) => {
            let profile = parse_profile(r.profile.as_deref())?;
            let digest = parse_hex_32(&r.digest, "content.digest")?;
            Ok(Term::Object(ObjectRef::Content(ContentId::new(
                profile, digest,
            ))))
        }
        TermSpec::Envelope(r) => {
            let profile = parse_profile(r.profile.as_deref())?;
            let digest = parse_hex_32(&r.digest, "envelope.digest")?;
            Ok(Term::Object(ObjectRef::Envelope(
                EnvelopeId::from_content_id(ContentId::new(profile, digest)),
            )))
        }
    }
}

fn term_to_spec(term: &Term) -> TermSpec {
    match term {
        Term::Typed { type_tag, bytes } => match std::str::from_utf8(bytes) {
            Ok(text) => TermSpec::Typed(TypedTermSpec {
                type_tag: *type_tag,
                text: Some(text.to_owned()),
                hex: None,
            }),
            Err(_) => TermSpec::Typed(TypedTermSpec {
                type_tag: *type_tag,
                text: None,
                hex: Some(hex_encode(bytes)),
            }),
        },
        Term::Object(ObjectRef::Content(cid)) => TermSpec::Content(RefTermSpec {
            profile: Some(cid.profile().token().to_owned()),
            digest: hex_encode(cid.digest()),
        }),
        Term::Object(ObjectRef::Envelope(eid)) => {
            let cid = eid.content_id();
            TermSpec::Envelope(RefTermSpec {
                profile: Some(cid.profile().token().to_owned()),
                digest: hex_encode(cid.digest()),
            })
        }
    }
}

fn decode_cursor_b64(encoded: &str) -> Result<Vec<u8>> {
    BASE64_STANDARD
        .decode(encoded.trim())
        .context("cursor must be valid standard base64")
}

fn encode_cursor_b64(bytes: &[u8]) -> String {
    BASE64_STANDARD.encode(bytes)
}

fn build_policy(args: &GraphQueryIrArgs) -> Result<CliReadPolicy> {
    if !args.allow_all_graphs && args.allow_graphs.is_empty() {
        bail!("specify at least one --allow-graph <64-hex> or pass --allow-all-graphs");
    }
    let mut allowed = BTreeSet::new();
    for raw in &args.allow_graphs {
        allowed.insert(parse_hex_32(raw, "allow-graph")?);
    }
    let disclosure = if args.low_disclosure {
        DisclosureProfile::LowDisclosure
    } else {
        DisclosureProfile::DiscloseUnauthorized
    };
    Ok(CliReadPolicy {
        allow_all: args.allow_all_graphs,
        allowed,
        epoch: args.policy_epoch,
        disclosure,
    })
}

fn read_spec_text(path: Option<&Path>) -> Result<String> {
    match path {
        Some(p) => std::fs::read_to_string(p)
            .with_context(|| format!("failed to read query spec {}", p.display())),
        None => {
            let mut buf = String::new();
            io::stdin()
                .read_to_string(&mut buf)
                .context("failed to read query spec from stdin")?;
            Ok(buf)
        }
    }
}

fn convert_join_row(row: CoreRow) -> JoinRowOutput {
    JoinRowOutput {
        values: row.values.iter().map(term_to_spec).collect(),
        matched: row
            .matched
            .into_iter()
            .map(|m| MatchedRefOutput {
                record: hex_encode(m.record.content_id().digest()),
                index: m.index,
            })
            .collect(),
    }
}

fn convert_scan_row(triple: IndexedTriple) -> Result<ScanRowOutput> {
    let subject = Term::from_bytes(&triple.subject)
        .map_err(|err| anyhow::anyhow!("bad subject term in index: {err}"))?;
    let predicate = Term::from_bytes(&triple.predicate)
        .map_err(|err| anyhow::anyhow!("bad predicate term in index: {err}"))?;
    let object = Term::from_bytes(&triple.object)
        .map_err(|err| anyhow::anyhow!("bad object term in index: {err}"))?;
    Ok(ScanRowOutput {
        graph: hex_encode(&triple.graph),
        record: hex_encode(&triple.key.record),
        index: triple.key.index,
        subject: term_to_spec(&subject),
        predicate: term_to_spec(&predicate),
        object: term_to_spec(&object),
    })
}

/// Execute `id graph query-ir` and print the JSON output line to stdout.
pub fn cmd_graph_query(args: &GraphQueryIrArgs) -> Result<()> {
    let spec_json = read_spec_text(args.query.as_deref())?;
    let rendered = run_graph_query(args, &spec_json)?;
    println!("{rendered}");
    Ok(())
}

/// Parse `spec_json`, open `args.index`, execute the IR query, and return deterministic JSON.
pub fn run_graph_query(args: &GraphQueryIrArgs, spec_json: &str) -> Result<String> {
    let policy = build_policy(args)?;
    if args.sort_dir.is_some() && args.sort_by.is_none() {
        bail!("--sort-dir requires --sort-by");
    }
    let spec: GraphQuerySpec =
        serde_json::from_str(spec_json).context("failed to parse graph query IR JSON")?;
    let profile = Profile {
        page_default: Profile::INITIAL.page_default,
        row_ceiling: Profile::INITIAL.row_ceiling,
        max_steps: args.max_steps,
    };

    match spec {
        GraphQuerySpec::Scan {
            graph,
            subject,
            predicate,
            object,
        } => {
            if args.sort_by.is_some() {
                bail!("--sort-by is only supported for kind=\"join\" queries");
            }
            if args.max_intermediate_rows.is_some() {
                bail!("--max-intermediate-rows is only supported for kind=\"join\" queries");
            }
            let limit_u32 = args.limit.unwrap_or(profile.page_default);
            let limit = usize::try_from(limit_u32).context("limit does not fit in usize")?;
            if limit == 0 || limit > ROW_CEILING {
                bail!("limit must be in 1..={ROW_CEILING}, got {limit}");
            }
            let pattern = Pattern {
                graph: parse_hex_32(&graph, "graph")?,
                subject: subject
                    .as_ref()
                    .map(|t| term_from_spec(t)?.to_bytes().map_err(anyhow::Error::new))
                    .transpose()?,
                predicate: predicate
                    .as_ref()
                    .map(|t| term_from_spec(t)?.to_bytes().map_err(anyhow::Error::new))
                    .transpose()?,
                object: object
                    .as_ref()
                    .map(|t| term_from_spec(t)?.to_bytes().map_err(anyhow::Error::new))
                    .transpose()?,
            };
            let cursor_bytes = args.cursor.as_deref().map(decode_cursor_b64).transpose()?;
            let graph_id = LogicalGraphId::new(pattern.graph);
            if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
                && !policy.may_read(&graph_id)
            {
                bail!("{}", QueryError::UnauthorizedGraph);
            }
            let index = GraphIndex::open(&args.index)
                .with_context(|| format!("failed to open graph index {}", args.index.display()))?;
            let page = GraphQueryIR::new(pattern)
                .scan(&index, &policy, cursor_bytes.as_deref(), limit)
                .map_err(|err| anyhow::anyhow!("{err}"))?;
            let rows = page
                .rows
                .into_iter()
                .map(convert_scan_row)
                .collect::<Result<Vec<_>>>()?;
            let next_cursor = page.next_cursor.as_deref().map(encode_cursor_b64);
            let complete = next_cursor.is_none();
            let output = ScanOutput {
                kind: "scan",
                rows,
                next_cursor,
                complete,
                cost: ScanCostOutput {
                    scanned_rows: page.cost.scanned_rows,
                    scanned_bytes: page.cost.scanned_bytes,
                },
            };
            serde_json::to_string(&output).context("failed to serialize scan output")
        }
        GraphQuerySpec::Join {
            patterns,
            projection,
            limit,
            cursor,
            sort,
            max_intermediate_rows,
        } => {
            let core_patterns = patterns
                .iter()
                .map(|p| {
                    let graph = p
                        .graph
                        .as_deref()
                        .map(|g| {
                            Ok::<_, anyhow::Error>(LogicalGraphId::new(parse_hex_32(
                                g,
                                "pattern.graph",
                            )?))
                        })
                        .transpose()?;
                    let conv = |pos: &Option<TermPatternSpec>| -> Result<Option<CoreTermPattern>> {
                        match pos {
                            None => Ok(None),
                            Some(TermPatternSpec::Var(name)) => Ok(Some(CoreTermPattern::Var(
                                Variable::new(name).map_err(|err| anyhow::anyhow!("{err}"))?,
                            ))),
                            Some(TermPatternSpec::Exact(t)) => {
                                let term = term_from_spec(t)?;
                                term.to_bytes().map_err(anyhow::Error::new)?;
                                Ok(Some(CoreTermPattern::Exact(term)))
                            }
                        }
                    };
                    Ok(CoreTriplePattern {
                        graph,
                        subject: conv(&p.subject)?,
                        predicate: conv(&p.predicate)?,
                        object: conv(&p.object)?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            let proj_names = projection.clone();
            let proj_vars = projection
                .iter()
                .map(|name| Variable::new(name).map_err(|err| anyhow::anyhow!("{err}")))
                .collect::<Result<Vec<_>>>()?;
            let effective_cursor = match args.cursor.as_deref().or(cursor.as_deref()) {
                Some(raw) => Some(Cursor::from_bytes(decode_cursor_b64(raw)?)),
                None => None,
            };
            let core_query = CoreQuery {
                patterns: core_patterns,
                projection: proj_vars,
                limit: args.limit.or(limit),
                cursor: effective_cursor,
            };
            let mut ir = GraphJoinIR::new(core_query).map_err(|err| anyhow::anyhow!("{err}"))?;

            let effective_max_inter = args.max_intermediate_rows.or(max_intermediate_rows);
            if let Some(cap) = effective_max_inter {
                if cap == 0 || cap > HARD_MAX_INTERMEDIATE_ROWS {
                    bail!(
                        "max_intermediate_rows must be in 1..={HARD_MAX_INTERMEDIATE_ROWS}, got {cap}"
                    );
                }
                ir = ir
                    .with_max_intermediate_rows(cap)
                    .map_err(|err| anyhow::anyhow!("{err}"))?;
            }

            let effective_sort = match &args.sort_by {
                Some(var) => {
                    let direction = match args.sort_dir {
                        Some(GraphSortDir::Asc) => SortDirection::Asc,
                        Some(GraphSortDir::Desc) => SortDirection::Desc,
                        None => sort.as_ref().map_or(SortDirection::Asc, |s| s.direction),
                    };
                    Some(SortSpec {
                        variable: var.clone(),
                        direction,
                    })
                }
                None => sort,
            };
            if let Some(ref s) = effective_sort {
                ir = ir
                    .with_sort(JoinSortSpec::new(&s.variable, s.direction))
                    .map_err(|err| anyhow::anyhow!("{err}"))?;
            }

            let max_inter_out = ir.max_intermediate_rows();
            let max_limit = profile
                .row_ceiling
                .min(u32::try_from(ROW_CEILING).unwrap_or(u32::MAX));
            let effective_limit = ir.query().limit.unwrap_or(profile.page_default);
            if effective_limit == 0 || effective_limit > max_limit {
                bail!("limit must be in 1..={max_limit}, got {effective_limit}");
            }
            if policy.disclosure_profile() == DisclosureProfile::DiscloseUnauthorized
                && ir
                    .query()
                    .patterns
                    .iter()
                    .filter_map(|p| p.graph)
                    .any(|g| !policy.may_read(&g))
            {
                bail!("{}", QueryError::UnauthorizedGraph);
            }
            let index = GraphIndex::open(&args.index)
                .with_context(|| format!("failed to open graph index {}", args.index.display()))?;
            let page = ir
                .execute(&index, &policy, &profile)
                .map_err(|err| anyhow::anyhow!("{err}"))?;
            let next_cursor = page
                .next_cursor
                .as_ref()
                .map(|c| encode_cursor_b64(c.as_bytes()));
            let output = JoinOutput {
                kind: "join",
                projection: proj_names,
                rows: page.rows.into_iter().map(convert_join_row).collect(),
                next_cursor,
                complete: page.complete,
                cost: JoinCostOutput {
                    scanned: page.cost.scanned,
                    returned: page.cost.returned,
                },
                sort: effective_sort,
                max_intermediate_rows: max_inter_out,
            };
            serde_json::to_string(&output).context("failed to serialize join output")
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use clap::Parser as _;
    use id_core::graph::term::Term;
    use id_core::hex::hex_encode;
    use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple};
    use id_store::graph_query_ir::DEFAULT_MAX_INTERMEDIATE_ROWS;
    use serde_json::Value;

    use crate::cli::{
        Cli, Command, graph::GraphCommand, graph::GraphQueryIrArgs, graph::GraphSortDir,
    };

    use super::run_graph_query;
    use crate::commands::graph_journal::GraphJournalAction;

    fn term_bytes(s: &str) -> Vec<u8> {
        Term::typed(1, s.as_bytes().to_vec()).to_bytes().unwrap()
    }

    fn seed_index(dir: &tempfile::TempDir, graph: [u8; 32]) -> std::path::PathBuf {
        let path = dir.path().join("graph.redb");
        let index = GraphIndex::open(&path).unwrap();
        let data = [
            (1u8, "n3", "20"),
            (2u8, "n1", "20"),
            (3u8, "n2", "30"),
            (4u8, "n4", "10"),
        ];
        let mut triples = Vec::new();
        for (rec, node, score) in data {
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: [rec; 32],
                    index: 0,
                },
                graph,
                subject: term_bytes(node),
                predicate: term_bytes("score"),
                object: term_bytes(score),
            });
            triples.push(IndexedTriple {
                key: AssertionKey {
                    record: [rec; 32],
                    index: 1,
                },
                graph,
                subject: term_bytes(node),
                predicate: term_bytes("kind"),
                object: term_bytes("item"),
            });
        }
        index.rebuild(triples).unwrap();
        drop(index);
        path
    }

    fn base_args(index: std::path::PathBuf, graph: [u8; 32]) -> GraphQueryIrArgs {
        GraphQueryIrArgs {
            index,
            query: None,
            allow_graphs: vec![hex_encode(&graph)],
            allow_all_graphs: false,
            policy_epoch: 1,
            limit: None,
            cursor: None,
            sort_by: None,
            sort_dir: None,
            max_intermediate_rows: None,
            max_steps: 100_000,
            low_disclosure: false,
        }
    }

    /// Oracle: clap parses `id graph query-ir` flags accurately, distinguishes
    /// absent `--sort-dir` from explicit `--sort-dir`, rejects `--sort-dir`
    /// without `--sort-by`, and keeps existing `GraphCommand` variants intact.
    #[test]
    #[expect(clippy::panic)]
    fn cli_parses_graph_query_ir_subcommand_and_flags() {
        let g = hex_encode(&[0xAB; 32]);
        let g_expected = g.clone();
        std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn(move || {
                let cli = Cli::try_parse_from([
                    "id",
                    "graph",
                    "query-ir",
                    "--index",
                    "/tmp/test.redb",
                    "--allow-graph",
                    &g,
                    "--limit",
                    "5",
                    "--sort-by",
                    "score",
                    "--sort-dir",
                    "desc",
                    "--max-intermediate-rows",
                    "42",
                    "--low-disclosure",
                ])
                .unwrap();
                match cli.command {
                    Some(Command::Graph(gargs)) => match gargs.command {
                        GraphCommand::QueryIr(ir) => {
                            assert_eq!(ir.limit, Some(5));
                            assert_eq!(ir.sort_by.as_deref(), Some("score"));
                            assert_eq!(ir.sort_dir, Some(GraphSortDir::Desc));
                            assert_eq!(ir.max_intermediate_rows, Some(42));
                            assert!(ir.low_disclosure);
                            assert_eq!(ir.allow_graphs, vec![g_expected]);
                        }
                        other => panic!("expected QueryIr, got {other:?}"),
                    },
                    other => panic!("expected Graph command, got {other:?}"),
                }

                // Omitting --sort-dir yields None so JSON sort.direction is preserved.
                let no_dir = Cli::try_parse_from([
                    "id",
                    "graph",
                    "query-ir",
                    "--index",
                    "/tmp/test.redb",
                    "--allow-graph",
                    &g,
                    "--sort-by",
                    "score",
                ])
                .unwrap();
                assert!(matches!(
                    no_dir.command,
                    Some(Command::Graph(gargs))
                        if matches!(gargs.command, GraphCommand::QueryIr(ref ir) if ir.sort_dir.is_none())
                ));

                // Passing --sort-dir without --sort-by is a CLI usage error.
                assert!(
                    Cli::try_parse_from([
                        "id",
                        "graph",
                        "query-ir",
                        "--index",
                        "/tmp/test.redb",
                        "--allow-graph",
                        &g,
                        "--sort-dir",
                        "desc",
                    ])
                    .is_err()
                );

                // Journal maintenance is reachable as `id graph journal`.
                let journal_cli = Cli::try_parse_from([
                    "id",
                    "graph",
                    "journal",
                    "status",
                    "--store-path",
                    "/tmp/journal.redb",
                    "--journal-id",
                    &g,
                    "--json",
                ])
                .unwrap();
                match journal_cli.command {
                    Some(Command::Graph(gargs)) => match gargs.command {
                        GraphCommand::Journal {
                            action:
                                GraphJournalAction::Status {
                                    store_path,
                                    journal_id,
                                    trust,
                                    json,
                                },
                        } => {
                            assert_eq!(store_path, std::path::PathBuf::from("/tmp/journal.redb"));
                            assert_eq!(journal_id, g);
                            assert_eq!(trust, "quorum");
                            assert!(json);
                        }
                        other => panic!("expected Journal status, got {other:?}"),
                    },
                    other => panic!("expected Graph command, got {other:?}"),
                }

                // Existing GraphCommand variants remain intact.
                let eval_cli = Cli::try_parse_from(["id", "graph", "eval"]).unwrap();
                assert!(matches!(
                    eval_cli.command,
                    Some(Command::Graph(gargs)) if matches!(gargs.command, GraphCommand::Eval)
                ));
            })
            .unwrap()
            .join()
            .unwrap();
    }

    /// Oracle: invalid JSON, missing allow-graph policy, and Scan with join-only
    /// flags all fail closed with explicit errors.
    #[test]
    fn run_graph_query_rejects_invalid_inputs_and_missing_policy() {
        let dir = tempfile::tempdir().unwrap();
        let g = [0x11; 32];
        let index = seed_index(&dir, g);

        let mut no_pol = base_args(index.clone(), g);
        no_pol.allow_graphs.clear();
        let scan_json = serde_json::json!({
            "kind": "scan",
            "graph": hex_encode(&g),
            "predicate": { "typed": { "type_tag": 1, "text": "score" } }
        })
        .to_string();
        assert!(run_graph_query(&no_pol, &scan_json).is_err());

        let args = base_args(index.clone(), g);
        assert!(run_graph_query(&args, "{not-json").is_err());
        assert!(run_graph_query(&args, r#"{"kind":"unknown"}"#).is_err());

        let mut bad_scan = base_args(index, g);
        bad_scan.sort_by = Some("score".to_owned());
        assert!(run_graph_query(&bad_scan, &scan_json).is_err());
    }

    /// Oracle: rejected `scan` and `join` invocations never create a `.redb` file
    /// on disk because validation runs before `GraphIndex::open`.
    #[test]
    fn run_graph_query_validation_rejects_before_opening_index() {
        let dir = tempfile::tempdir().unwrap();
        let g = [0x44; 32];
        let nonexistent = dir.path().join("should_not_exist.redb");
        let scan_json = serde_json::json!({
            "kind": "scan",
            "graph": hex_encode(&g),
            "predicate": { "typed": { "type_tag": 1, "text": "score" } }
        })
        .to_string();
        let join_json = serde_json::json!({
            "kind": "join",
            "patterns": [
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": "score" } } },
                    "object": { "var": "score" }
                }
            ],
            "projection": ["s", "score"]
        })
        .to_string();

        // Scan: --limit 0, --sort-by, --sort-dir without --sort-by, --max-intermediate-rows, malformed JSON, bad cursor.
        let mut a_limit0 = base_args(nonexistent.clone(), g);
        a_limit0.limit = Some(0);
        assert!(run_graph_query(&a_limit0, &scan_json).is_err());

        let mut a_sort_by = base_args(nonexistent.clone(), g);
        a_sort_by.sort_by = Some("score".to_owned());
        assert!(run_graph_query(&a_sort_by, &scan_json).is_err());

        let mut a_sort_dir = base_args(nonexistent.clone(), g);
        a_sort_dir.sort_dir = Some(GraphSortDir::Desc);
        assert!(run_graph_query(&a_sort_dir, &scan_json).is_err());

        let mut a_max_inter = base_args(nonexistent.clone(), g);
        a_max_inter.max_intermediate_rows = Some(10);
        assert!(run_graph_query(&a_max_inter, &scan_json).is_err());

        let a_bad_json = base_args(nonexistent.clone(), g);
        assert!(run_graph_query(&a_bad_json, "{not-json").is_err());

        let mut a_bad_cursor = base_args(nonexistent.clone(), g);
        a_bad_cursor.cursor = Some("!!!not-base64!!!".to_owned());
        assert!(run_graph_query(&a_bad_cursor, &scan_json).is_err());

        // Join: --sort-dir without --sort-by, --max-intermediate-rows 0, unbound --sort-by.
        assert!(run_graph_query(&a_sort_dir, &join_json).is_err());

        let mut j_cap0 = base_args(nonexistent.clone(), g);
        j_cap0.max_intermediate_rows = Some(0);
        assert!(run_graph_query(&j_cap0, &join_json).is_err());

        let mut j_unbound = base_args(nonexistent.clone(), g);
        j_unbound.sort_by = Some("missing".to_owned());
        assert!(run_graph_query(&j_unbound, &join_json).is_err());

        // Join: --limit 0, JSON "limit": 0, --limit 999999.
        let mut j_limit0 = base_args(nonexistent.clone(), g);
        j_limit0.limit = Some(0);
        let err = run_graph_query(&j_limit0, &join_json).unwrap_err();
        assert!(err.to_string().contains("limit"), "got: {err}");

        let join_limit0_json = serde_json::json!({
            "kind": "join",
            "patterns": [
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": "score" } } },
                    "object": { "var": "score" }
                }
            ],
            "projection": ["s", "score"],
            "limit": 0
        })
        .to_string();
        let err =
            run_graph_query(&base_args(nonexistent.clone(), g), &join_limit0_json).unwrap_err();
        assert!(err.to_string().contains("limit"), "got: {err}");

        let mut j_limit_high = base_args(nonexistent.clone(), g);
        j_limit_high.limit = Some(999_999);
        let err = run_graph_query(&j_limit_high, &join_json).unwrap_err();
        assert!(err.to_string().contains("limit"), "got: {err}");

        // Join: Exact typed term exceeding MAX_TERM_BYTES (70_000 bytes).
        let huge_text = "a".repeat(70_000);
        let join_huge_term_json = serde_json::json!({
            "kind": "join",
            "patterns": [
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": huge_text } } },
                    "object": { "var": "o" }
                }
            ],
            "projection": ["s", "o"]
        })
        .to_string();
        let err =
            run_graph_query(&base_args(nonexistent.clone(), g), &join_huge_term_json).unwrap_err();
        assert!(err.to_string().contains("70000 bytes"), "got: {err}");

        // Join and Scan: unauthorized graph under DiscloseUnauthorized.
        let other_g = [0x99; 32];
        let unauth_args = base_args(nonexistent.clone(), other_g);
        let err = run_graph_query(&unauth_args, &join_json).unwrap_err();
        assert!(err.to_string().contains("unreadable graph"), "got: {err}");

        let err = run_graph_query(&unauth_args, &scan_json).unwrap_err();
        assert!(err.to_string().contains("unreadable graph"), "got: {err}");

        assert!(
            !nonexistent.exists(),
            "rejected query invocations must not create {}",
            nonexistent.display()
        );

        // Authorized join still succeeds with no false rejections.
        let seeded = seed_index(&dir, g);
        let auth_out: Value = serde_json::from_str(
            &run_graph_query(&base_args(seeded.clone(), g), &join_json).unwrap(),
        )
        .unwrap();
        assert_eq!(auth_out["kind"], "join");
        assert_eq!(auth_out["rows"].as_array().unwrap().len(), 4);

        // LowDisclosure must not falsely reject an unauthorized graph pre-open.
        let mut low_disc = base_args(seeded, other_g);
        low_disc.low_disclosure = true;
        let low_out: Value =
            serde_json::from_str(&run_graph_query(&low_disc, &join_json).unwrap()).unwrap();
        assert_eq!(low_out["kind"], "join");
        assert!(low_out["rows"].as_array().unwrap().is_empty());
        assert_eq!(low_out["complete"], true);
    }

    /// Oracle: `kind: "scan"` paginates all 4 `score` rows with `limit=2` via
    /// base64 `KeysetCursorV2`.
    #[test]
    fn run_graph_query_scan_paginates_deterministically() {
        let dir = tempfile::tempdir().unwrap();
        let g = [0x22; 32];
        let index = seed_index(&dir, g);
        let spec = serde_json::json!({
            "kind": "scan",
            "graph": hex_encode(&g),
            "predicate": { "typed": { "type_tag": 1, "text": "score" } }
        })
        .to_string();

        let mut subjects = Vec::new();
        let mut cursor = None;
        let mut pages = 0;
        loop {
            let mut args = base_args(index.clone(), g);
            args.limit = Some(2);
            args.cursor = cursor;
            let out: Value = serde_json::from_str(&run_graph_query(&args, &spec).unwrap()).unwrap();
            assert_eq!(out["kind"], "scan");
            pages += 1;
            for row in out["rows"].as_array().unwrap() {
                subjects.push(row["subject"]["typed"]["text"].as_str().unwrap().to_owned());
            }
            match out["next_cursor"].as_str() {
                Some(c) => cursor = Some(c.to_owned()),
                None => {
                    assert_eq!(out["complete"], true);
                    break;
                }
            }
        }
        // Pattern fixes only `predicate`, so planner selects POS order:
        // ("score", "10", "n4"), ("score", "20", "n1"), ("score", "20", "n3"), ("score", "30", "n2").
        assert_eq!(pages, 2);
        assert_eq!(subjects, vec!["n4", "n1", "n3", "n2"]);
    }

    /// Oracle: `kind: "join"` enforces bounded intermediate-row cap and produces
    /// deterministic sorted pages (desc by `score`, tie-break ascending by `s`).
    #[test]
    fn run_graph_query_join_sort_determinism_pagination_and_cap() {
        let dir = tempfile::tempdir().unwrap();
        let g = [0x33; 32];
        let index = seed_index(&dir, g);
        let spec = serde_json::json!({
            "kind": "join",
            "patterns": [
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": "score" } } },
                    "object": { "var": "score" }
                },
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": "kind" } } },
                    "object": { "exact": { "typed": { "type_tag": 1, "text": "item" } } }
                }
            ],
            "projection": ["s", "score"]
        })
        .to_string();

        // Bounded cap failure (4 join rows, cap=3)
        let mut cap_args = base_args(index.clone(), g);
        cap_args.sort_by = Some("score".to_owned());
        cap_args.sort_dir = Some(GraphSortDir::Desc);
        cap_args.max_intermediate_rows = Some(3);
        let err = run_graph_query(&cap_args, &spec).unwrap_err();
        assert!(err.to_string().contains("intermediate rows"), "got: {err}");

        // Sorted pagination with limit=2
        let mut rows_out = Vec::new();
        let mut cursor = None;
        loop {
            let mut args = base_args(index.clone(), g);
            args.limit = Some(2);
            args.cursor = cursor;
            args.sort_by = Some("score".to_owned());
            args.sort_dir = Some(GraphSortDir::Desc);
            let out: Value = serde_json::from_str(&run_graph_query(&args, &spec).unwrap()).unwrap();
            assert_eq!(out["kind"], "join");
            assert_eq!(out["max_intermediate_rows"], DEFAULT_MAX_INTERMEDIATE_ROWS);
            assert_eq!(out["sort"]["variable"], "score");
            assert_eq!(out["sort"]["direction"], "desc");
            for row in out["rows"].as_array().unwrap() {
                let s = row["values"][0]["typed"]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                let sc = row["values"][1]["typed"]["text"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                rows_out.push((s, sc));
            }
            match out["next_cursor"].as_str() {
                Some(c) => cursor = Some(c.to_owned()),
                None => {
                    assert_eq!(out["complete"], true);
                    break;
                }
            }
        }
        assert_eq!(
            rows_out,
            vec![
                ("n2".to_owned(), "30".to_owned()),
                ("n1".to_owned(), "20".to_owned()),
                ("n3".to_owned(), "20".to_owned()),
                ("n4".to_owned(), "10".to_owned()),
            ]
        );
    }

    /// Oracle: on `kind: "join"`, `--sort-dir` without `--sort-by` errors even
    /// when JSON specifies `sort`; `--sort-by` without `--sort-dir` preserves
    /// JSON `sort.direction` (and defaults to `asc` when JSON has no `sort`);
    /// explicit `--sort-dir asc` overrides JSON `desc`.
    #[test]
    fn run_graph_query_sort_dir_semantics_on_join() {
        let dir = tempfile::tempdir().unwrap();
        let g = [0x55; 32];
        let index = seed_index(&dir, g);
        let spec_with_desc = serde_json::json!({
            "kind": "join",
            "patterns": [
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": "score" } } },
                    "object": { "var": "score" }
                }
            ],
            "projection": ["s", "score"],
            "sort": { "variable": "score", "direction": "desc" }
        })
        .to_string();
        let spec_no_sort = serde_json::json!({
            "kind": "join",
            "patterns": [
                {
                    "graph": hex_encode(&g),
                    "subject": { "var": "s" },
                    "predicate": { "exact": { "typed": { "type_tag": 1, "text": "score" } } },
                    "object": { "var": "score" }
                }
            ],
            "projection": ["s", "score"]
        })
        .to_string();

        // --sort-dir without --sort-by fails even when JSON specifies sort.
        let mut dir_only = base_args(index.clone(), g);
        dir_only.sort_dir = Some(GraphSortDir::Asc);
        assert!(run_graph_query(&dir_only, &spec_with_desc).is_err());

        // --sort-by without --sort-dir preserves JSON direction "desc".
        let mut preserve = base_args(index.clone(), g);
        preserve.sort_by = Some("score".to_owned());
        let out_preserve: Value =
            serde_json::from_str(&run_graph_query(&preserve, &spec_with_desc).unwrap()).unwrap();
        assert_eq!(out_preserve["sort"]["variable"], "score");
        assert_eq!(out_preserve["sort"]["direction"], "desc");
        let subj_desc: Vec<&str> = out_preserve["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["values"][0]["typed"]["text"].as_str().unwrap())
            .collect();
        assert_eq!(subj_desc, vec!["n2", "n1", "n3", "n4"]);

        // Explicit --sort-dir asc overrides JSON direction "desc".
        let mut override_asc = base_args(index.clone(), g);
        override_asc.sort_by = Some("score".to_owned());
        override_asc.sort_dir = Some(GraphSortDir::Asc);
        let out_asc: Value =
            serde_json::from_str(&run_graph_query(&override_asc, &spec_with_desc).unwrap())
                .unwrap();
        assert_eq!(out_asc["sort"]["variable"], "score");
        assert_eq!(out_asc["sort"]["direction"], "asc");
        let subj_asc: Vec<&str> = out_asc["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["values"][0]["typed"]["text"].as_str().unwrap())
            .collect();
        assert_eq!(subj_asc, vec!["n4", "n1", "n3", "n2"]);

        // --sort-by without --sort-dir and without JSON sort defaults to "asc".
        let mut default_asc = base_args(index, g);
        default_asc.sort_by = Some("score".to_owned());
        let out_default: Value =
            serde_json::from_str(&run_graph_query(&default_asc, &spec_no_sort).unwrap()).unwrap();
        assert_eq!(out_default["sort"]["variable"], "score");
        assert_eq!(out_default["sort"]["direction"], "asc");
    }
}
