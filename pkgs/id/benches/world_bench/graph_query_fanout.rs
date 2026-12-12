//! The `graph_query_fanout` workload: cliff 2 of the six-cliff
//! programme (#18847, IDEA-0516; plan in
//! `book/research/research-scale-hosting.md`, "Cliff 2").
//!
//! Apps read the graph through `id_core::graph::query::run`: a
//! conjunction of triple patterns over a fixed `Snapshot`, run under a
//! read policy and an operator `Profile` whose step budget refuses a
//! query instead of returning a partial result. This workload measures
//! what one query costs as the graph grows, and where the step budget
//! starts refusing.
//!
//! Fixture: N assertions in one logical graph over N/8 nodes. Node `i`
//! is the subject of assertions `8i..8i+8`, so every node has out-degree
//! 8, two edges under each of four predicates. Objects are skewed toward
//! node 0 (index `⌊nodes·u³⌋` for a uniform `u`), so node 0 is the hot
//! object every busy graph has: a share of all edges near `nodes^(-1/3)`
//! points at it, about 9% at 10,000 assertions and 2% at 1,000,000.
//! The fixture and its snapshot are built ahead of the timed phase.
//!
//! Shapes, each from a deterministic sample of start nodes:
//!
//! - `point`: `(x, _, ?o)`, a node's own edges.
//! - `neighbourhood_2`: `(x, _, ?m), (?m, _, ?n)`, two hops on any
//!   predicate.
//! - `path`: `(x, p0, ?a), (?a, p1, ?b), (?b, p2, ?c)`, a three-step
//!   path on fixed predicates.
//! - `hot_backlinks`: `(?s, _, node0)`, every edge into the hot object
//!   (first page only; the engine evaluates the whole result either way).
//!
//! Each shape runs under two profiles: `initial` (`Profile::INITIAL`,
//! the deployment profile, whose step budget can refuse) and
//! `unbounded` (the same ceilings with no step budget, to get the
//! latency curve past the budget). Unbounded runs stop at
//! `ID_BENCH_GQ_UNBOUNDED_MAX` assertions (default 100,000) because the
//! engine is a nested scan: past that, one query is seconds.
//!
//! Oracle: at the smallest size, every query's full result (paged to
//! the end) is compared with a brute-force evaluation over the fixture,
//! as sorted multisets of projected terms. One `profile
//! graph_query_fanout` line per size, shape and profile records the
//! latency percentiles, the engine's own step counts, the rows, the
//! refusals and the oracle count.
//!
//! The chapter's second axis, 100 standing subscriptions on the hot
//! object, has no surface to run against: there are no live queries on
//! `main`. Every line says `subscriptions=unsupported` rather than
//! modelling one.
//!
//! Sizes: `ID_BENCH_GQ_ASSERTIONS` (comma-separated, default
//! `10000,100000,1000000`) and `ID_BENCH_GQ_QUERIES` (queries per size,
//! shape and profile, default 40). `--quick` runs 2,000 assertions and
//! 8 queries.

use super::{Instant, Result, ensure, mw_env, percentile};

use id_core::graph::query::{
    GraphReadPolicy, Profile, Query, QueryError, Snapshot, StoredAssertion, TermPattern,
    TriplePattern, Variable, run,
};
use id_core::graph::term::{Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

/// Out-degree of every node.
const GQ_DEGREE: u64 = 8;
/// Distinct predicates; each node has `GQ_DEGREE / GQ_PREDICATES` edges
/// under each.
const GQ_PREDICATES: u64 = 4;
/// The fixture's one logical graph.
const GQ_GRAPH: LogicalGraphId = LogicalGraphId::new([0x47; 32]);
/// The node every busy graph has.
const GQ_HOT: u64 = 0;

/// Reads the fixture's one graph and nothing else.
struct OneGraph;

impl GraphReadPolicy for OneGraph {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        *graph == GQ_GRAPH
    }
}

fn gq_node(index: u64) -> Term {
    Term::typed(1, index.to_be_bytes().to_vec())
}

fn gq_predicate(index: u64) -> Term {
    Term::typed(2, vec![u8::try_from(index).unwrap_or(u8::MAX)])
}

/// A uniform value in `[0, 1)` from `index` (splitmix64), stable across
/// runs.
#[allow(clippy::cast_precision_loss)]
fn gq_uniform(index: u64) -> f64 {
    let mut z = index.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1_u64 << 53) as f64
}

/// The fixture's edges as `(subject, predicate, object)` node indices.
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
fn gq_edges(assertions: u64) -> Vec<(u64, u64, u64)> {
    let nodes = (assertions / GQ_DEGREE).max(1);
    (0..assertions)
        .map(|edge| {
            let subject = edge / GQ_DEGREE;
            let predicate = edge % GQ_PREDICATES;
            let u = gq_uniform(edge);
            let object = ((nodes as f64) * u * u * u) as u64;
            (subject, predicate, object.min(nodes - 1))
        })
        .collect()
}

fn gq_snapshot(edges: &[(u64, u64, u64)]) -> Snapshot {
    let assertions = edges
        .iter()
        .enumerate()
        .map(|(at, (subject, predicate, object))| {
            let mut digest = [0u8; 32];
            digest[..8].copy_from_slice(&(at as u64).to_be_bytes());
            StoredAssertion {
                record: EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    digest,
                )),
                index: 0,
                graph: GQ_GRAPH,
                triple: Triple::new(
                    gq_node(*subject),
                    gq_predicate(*predicate),
                    gq_node(*object),
                ),
                source_record: None,
            }
        })
        .collect();
    Snapshot::new(assertions)
}

fn gq_var(name: &str) -> Result<Variable> {
    Variable::new(name).map_err(|error| anyhow::anyhow!("variable {name}: {error:?}"))
}

const fn gq_pattern(
    subject: TermPattern,
    predicate: Option<TermPattern>,
    object: TermPattern,
) -> TriplePattern {
    TriplePattern {
        graph: Some(GQ_GRAPH),
        subject: Some(subject),
        predicate,
        object: Some(object),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Point,
    Neighbourhood2,
    Path,
    HotBacklinks,
}

impl Shape {
    const ALL: [Self; 4] = [
        Self::Point,
        Self::Neighbourhood2,
        Self::Path,
        Self::HotBacklinks,
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Point => "point",
            Self::Neighbourhood2 => "neighbourhood_2",
            Self::Path => "path",
            Self::HotBacklinks => "hot_backlinks",
        }
    }

    /// The query from start node `start`, at page size `limit`.
    fn query(self, start: u64, limit: u32) -> Result<Query> {
        let exact = |node| TermPattern::Exact(gq_node(node));
        let fixed = |predicate| Some(TermPattern::Exact(gq_predicate(predicate)));
        let var = |name| gq_var(name).map(TermPattern::Var);
        let (patterns, projection) = match self {
            Self::Point => (
                vec![gq_pattern(exact(start), None, var("o")?)],
                vec![gq_var("o")?],
            ),
            Self::Neighbourhood2 => (
                vec![
                    gq_pattern(exact(start), None, var("m")?),
                    gq_pattern(var("m")?, None, var("n")?),
                ],
                vec![gq_var("n")?],
            ),
            Self::Path => (
                vec![
                    gq_pattern(exact(start), fixed(0), var("a")?),
                    gq_pattern(var("a")?, fixed(1), var("b")?),
                    gq_pattern(var("b")?, fixed(2), var("c")?),
                ],
                vec![gq_var("c")?],
            ),
            Self::HotBacklinks => (
                vec![gq_pattern(var("s")?, None, exact(GQ_HOT))],
                vec![gq_var("s")?],
            ),
        };
        Ok(Query {
            patterns,
            projection,
            limit: Some(limit),
            cursor: None,
        })
    }

    /// The projected node indices, by brute force over the edges.
    fn brute_force(self, start: u64, edges: &[(u64, u64, u64)]) -> Vec<u64> {
        let from = |node: u64, predicate: Option<u64>| {
            edges
                .iter()
                .filter(move |(s, p, _)| *s == node && predicate.is_none_or(|want| *p == want))
                .map(|(_, _, o)| *o)
        };
        let mut found: Vec<u64> = match self {
            Self::Point => from(start, None).collect(),
            Self::Neighbourhood2 => from(start, None)
                .flat_map(|middle| from(middle, None).collect::<Vec<_>>())
                .collect(),
            Self::Path => from(start, Some(0))
                .flat_map(|a| from(a, Some(1)).collect::<Vec<_>>())
                .flat_map(|b| from(b, Some(2)).collect::<Vec<_>>())
                .collect(),
            Self::HotBacklinks => edges
                .iter()
                .filter(|(_, _, o)| *o == GQ_HOT)
                .map(|(s, _, _)| *s)
                .collect(),
        };
        found.sort_unstable();
        found
    }
}

/// Every row of `query`, paged to the end, as sorted node indices.
fn gq_all_rows(
    mut query: Query,
    snapshot: &Snapshot,
    profile: &Profile,
) -> Result<Vec<u64>, QueryError> {
    let mut found = Vec::new();
    loop {
        let page = run(&query, snapshot, &OneGraph, profile)?;
        for row in &page.rows {
            if let Some(Term::Typed { bytes, .. }) = row.values.first()
                && let Ok(bytes) = <[u8; 8]>::try_from(bytes.as_slice())
            {
                found.push(u64::from_be_bytes(bytes));
            }
        }
        match page.next_cursor {
            Some(cursor) => query.cursor = Some(cursor),
            None => break,
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The requested sizes. Each must be a whole number of nodes, so every
/// node has the full out-degree the fixture documents.
fn gq_sizes(quick: bool) -> Result<Vec<u64>> {
    if quick {
        return Ok(vec![2_000]);
    }
    let raw = std::env::var("ID_BENCH_GQ_ASSERTIONS")
        .unwrap_or_else(|_| "10000,100000,1000000".to_owned());
    raw.split(',')
        .map(|token| {
            let size = token.trim().parse::<u64>().map_err(|error| {
                anyhow::anyhow!(
                    "graph_query_fanout: ID_BENCH_GQ_ASSERTIONS has '{token}', not a count ({error})"
                )
            })?;
            ensure!(
                size >= GQ_DEGREE && size % GQ_DEGREE == 0,
                "graph_query_fanout: {size} assertions is not a positive multiple of the out-degree {GQ_DEGREE}"
            );
            Ok(size)
        })
        .collect()
}

/// The middle value of `samples` (sorted in place).
fn gq_median(samples: &mut [u64]) -> u64 {
    samples.sort_unstable();
    samples.get(samples.len() / 2).copied().unwrap_or(0)
}

pub fn bench_graph_query_fanout(quick: bool) -> Result<()> {
    let queries = if quick {
        8
    } else {
        mw_env("ID_BENCH_GQ_QUERIES", 40).max(1)
    } as u64;
    let unbounded_max = mw_env("ID_BENCH_GQ_UNBOUNDED_MAX", 100_000) as u64;
    let sizes = gq_sizes(quick)?;
    let smallest = sizes.iter().copied().min().unwrap_or(0);
    // The oracle runs under the unbounded profile at the smallest size,
    // so that size must be inside the unbounded cap.
    ensure!(
        smallest <= unbounded_max,
        "graph_query_fanout: the smallest size ({smallest}) is over ID_BENCH_GQ_UNBOUNDED_MAX ({unbounded_max}), so no query would be checked against the oracle"
    );
    let unbounded = Profile {
        max_steps: u64::MAX,
        ..Profile::INITIAL
    };
    for assertions in sizes {
        let fixture_start = Instant::now();
        let edges = gq_edges(assertions);
        let snapshot = gq_snapshot(&edges);
        let fixture_ms = fixture_start.elapsed().as_millis();
        let nodes = assertions / GQ_DEGREE;
        let hot_in_degree = edges.iter().filter(|(_, _, o)| *o == GQ_HOT).count();
        for shape in Shape::ALL {
            for (profile_name, profile) in [("initial", Profile::INITIAL), ("unbounded", unbounded)]
            {
                if profile_name == "unbounded" && assertions > unbounded_max {
                    continue;
                }
                let check_oracle = assertions == smallest && profile_name == "unbounded";
                let mut latencies = Vec::with_capacity(usize::try_from(queries).unwrap_or(0));
                let mut steps = Vec::with_capacity(usize::try_from(queries).unwrap_or(0));
                let mut rows = Vec::with_capacity(usize::try_from(queries).unwrap_or(0));
                let mut refused = 0u64;
                let mut refused_at_steps = 0u64;
                let mut oracle_ok = 0u64;
                for sample in 0..queries {
                    // Start nodes spread over the whole node range.
                    let start = (sample * nodes / queries).min(nodes - 1);
                    let query = shape.query(start, profile.page_default)?;
                    let began = Instant::now();
                    let outcome = run(&query, &snapshot, &OneGraph, &profile);
                    let elapsed = began.elapsed();
                    match outcome {
                        Ok(page) => {
                            latencies.push(elapsed);
                            steps.push(page.cost.scanned);
                            rows.push(u64::from(page.cost.returned));
                        }
                        Err(QueryError::BudgetExceeded { scanned }) => {
                            refused += 1;
                            refused_at_steps = refused_at_steps.max(scanned);
                        }
                        Err(error) => {
                            anyhow::bail!(
                                "graph_query_fanout: {} at {assertions} assertions refused other than by budget: {error:?}",
                                shape.name()
                            );
                        }
                    }
                    if check_oracle {
                        let got = gq_all_rows(query, &snapshot, &profile)
                            .map_err(|error| anyhow::anyhow!("oracle run: {error:?}"))?;
                        if got == shape.brute_force(start, &edges) {
                            oracle_ok += 1;
                        }
                    }
                }
                let steps_max = steps.iter().copied().max().unwrap_or(0);
                let rows_max = rows.iter().copied().max().unwrap_or(0);
                let (p50, p90, p99) = if latencies.is_empty() {
                    (0.0, 0.0, 0.0)
                } else {
                    (
                        percentile(&latencies, 0.50),
                        percentile(&latencies, 0.90),
                        percentile(&latencies, 0.99),
                    )
                };
                println!(
                    "profile graph_query_fanout assertions={} nodes={} hot_in_degree={} shape={} profile={} max_steps={} queries={} fixture_ms={} p50_ms={:.3} p90_ms={:.3} p99_ms={:.3} steps_p50={} steps_max={} page_rows_p50={} page_rows_max={} refused={} refused_at_steps={} oracle_ok={} oracle_checked={} subscriptions=unsupported requested={} attained={}",
                    assertions,
                    nodes,
                    hot_in_degree,
                    shape.name(),
                    profile_name,
                    if profile.max_steps == u64::MAX {
                        "none".to_owned()
                    } else {
                        profile.max_steps.to_string()
                    },
                    queries,
                    fixture_ms,
                    p50,
                    p90,
                    p99,
                    gq_median(&mut steps),
                    steps_max,
                    gq_median(&mut rows),
                    rows_max,
                    refused,
                    refused_at_steps,
                    oracle_ok,
                    if check_oracle { queries } else { 0 },
                    queries,
                    latencies.len(),
                );
                if check_oracle {
                    ensure!(
                        oracle_ok == queries,
                        "graph_query_fanout: {} of {queries} {} queries matched the brute-force result at {assertions} assertions",
                        oracle_ok,
                        shape.name()
                    );
                }
            }
        }
    }
    Ok(())
}
