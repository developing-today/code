//! Cross-collection graph queries on origin-pinned Iroh routes.
//! The host serves exactly one local authorization scope. No network reply
//! can add another trusted identity or alter the caller's routing policy.
mod compile;
mod evidence;
mod network;
mod policy;
mod proof;

use anyhow::{Context, Result, ensure};
use ed25519_dalek::SigningKey;
use futures_util::{StreamExt, stream};
use id_cli::cli::graph::{FederateArgs, QueryHostArgs};
use id_core::portable_graph::canonical;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::{Instant, timeout, timeout_at};

use super::{GraphStore, transport};
use policy::{Candidate, Mode, Policy};
use proof::{Answer, Request};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    issued: u64,
    expires: u64,
    query: Vec<Value>,
    path: Vec<String>,
    mode: Mode,
    direct: bool,
    callback: Option<iroh::EndpointAddr>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Results {
    rows: Vec<Vec<Value>>,
    evidence: Value,
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

async fn signer() -> Result<SigningKey> {
    let key = id_store::store::load_or_create_keypair(id_core::KEY_FILE).await?;
    let secret = zeroize::Zeroizing::new(key.to_bytes());
    Ok(SigningKey::from_bytes(&secret))
}

fn capped(query: &Value, rows: &[Value]) -> bool {
    rows.len() as u64 >= query["limit"].as_u64().unwrap_or(100)
}

// Called only after the network layer verifies the answer against this
// specific request and the terminal key. Validate every projection before
// importing anything or adding candidates to any join.
fn consume(
    store: &mut GraphStore,
    queries: &[Value],
    candidate: &Candidate,
    mode: Mode,
    answer: Answer,
) -> Result<(Vec<Vec<Value>>, usize)> {
    let Results { rows, evidence } = serde_json::from_value(answer.payload)?;
    ensure!(
        rows.len() == candidate.indexes.len(),
        "wrong number of remote fragments"
    );
    for (&index, part) in candidate.indexes.iter().zip(&rows) {
        compile::validate_rows(&queries[index], part)?;
    }
    let imported = if mode == Mode::Ids {
        ensure!(evidence.is_null(), "unexpected graph evidence");
        0
    } else {
        ensure!(rows.len() == 1, "can only replicate complete results");
        evidence::import(
            &queries[0],
            store,
            &rows[0],
            mode == Mode::Content,
            &evidence,
        )?
    };
    Ok((rows, imported))
}

/// Search the selected local store and query the configured peers. A partial
/// report preserves good answers if a route is offline, refused or truncated.
pub async fn run(store: &mut GraphStore, query: &Value, opts: &FederateArgs) -> Result<Value> {
    let policy = Policy::read(&opts.policy)?;
    ensure!(
        !opts.direct || policy.allow_direct,
        "direct return not enabled in local policy"
    );
    ensure!(
        (1..=8).contains(&opts.fanout) && (1..=120).contains(&opts.timeout),
        "invalid federation limits"
    );
    ensure!(
        !opts.split || opts.replicate.is_none(),
        "split queries cannot replicate"
    );
    let mode: Mode = serde_json::from_value(json!(opts.replicate.as_deref().unwrap_or("ids")))?;
    let key = signer().await?;
    let origin = id_core::hex::hex_encode(&key.verifying_key().to_bytes());
    let queries = if opts.split {
        compile::fragments(query)?
    } else {
        vec![query.clone()]
    };
    let mut ranked = policy.rank(store, &origin, &queries)?;
    let fanout = usize::from(opts.fanout);
    let skipped = ranked.len().saturating_sub(fanout);
    if opts.explain {
        let routes = ranked.iter().map(|r| &r.description).collect::<Vec<_>>();
        return Ok(
            json!({"origin":origin,"queries":queries,"ranked":routes,"selected":routes.len().min(fanout),
            "skipped":skipped,"mode":mode,"direct":opts.direct}),
        );
    }
    ensure!(
        !ranked.is_empty(),
        "no eligible route for these relations and trust settings"
    );
    ranked.truncate(fanout);
    // Treat a local budget overrun like an unavailable remote fragment.
    // Validation and permission failures above remain hard errors.
    let mut local_errors = Vec::new();
    let mut rows = Vec::<Vec<Value>>::new();
    for (i, q) in queries.iter().enumerate() {
        match store.query(q) {
            Ok(value) => rows.push(serde_json::from_value(value)?),
            Err(err) => {
                local_errors.push(json!({"fragment":i,"error":err.to_string()}));
                rows.push(Vec::new());
            }
        }
    }
    let mut partial = !local_errors.is_empty()
        || skipped > 0
        || queries.iter().zip(&rows).any(|(q, r)| capped(q, r));
    let local: Vec<_> = rows.iter().map(Vec::len).collect();
    let mut sources = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(opts.timeout);
    let endpoint = timeout_at(
        deadline,
        transport::bind(opts.direct.then_some(network::ALPN), opts.relay),
    )
    .await??;
    ensure!(
        endpoint.id().to_string() == origin,
        "origin identity changed"
    );
    let mut routes = Vec::new();
    for candidate in ranked {
        let direct = opts.direct && candidate.path.len() > 1;
        let callback = if direct {
            Some(transport::address(&endpoint, opts.relay)?)
        } else {
            None
        };
        let parts = candidate
            .indexes
            .iter()
            .map(|&i| queries[i].clone())
            .collect();
        let issued = now()?;
        let plan = Plan {
            issued,
            expires: issued + opts.timeout + 5,
            query: parts,
            path: candidate.path.clone(),
            mode,
            direct,
            callback,
        };
        let request = Request::sign(&key, serde_json::to_value(plan)?, rand::random())?;
        routes.push((candidate, request));
    }
    // Chained queries run concurrently. One direct callback listener serves
    // one destination at a time so replies cannot be consumed by other calls.
    let count = routes.len();
    let mut pending = stream::iter(routes.into_iter().enumerate())
        .map(|(i, (candidate, request))| {
            let endpoint = &endpoint;
            let policy = &policy;
            async move {
                let end = if opts.direct {
                    Instant::now()
                        + deadline.saturating_duration_since(Instant::now()) / (count - i) as u32
                } else {
                    deadline
                };
                let reply = timeout_at(end, network::ask(endpoint, policy, &request, opts.relay))
                    .await
                    .context("route timed out")
                    .and_then(|answer| answer);
                (candidate, request.id(), reply)
            }
        })
        .buffered(if opts.direct { 1 } else { count });
    while let Some((candidate, id, result)) = pending.next().await {
        let mut source = candidate.description.clone();
        source["request"] = json!(id);
        match result.and_then(|answer| consume(store, &queries, &candidate, mode, answer)) {
            Ok((sets, imported)) => {
                let hit = sets.iter().any(|part| !part.is_empty());
                source["verified"] = json!(true);
                source["imported"] = json!(imported);
                source["counts"] = json!(sets.iter().map(Vec::len).collect::<Vec<_>>());
                let mut limited = false;
                for (&idx, mut data) in candidate.indexes.iter().zip(sets) {
                    limited |= capped(&queries[idx], &data);
                    rows[idx].append(&mut data);
                }
                partial |= limited;
                source["limited"] = json!(limited);
                candidate.record(store, true, hit)?;
            }
            Err(error) => {
                partial = true;
                source["verified"] = json!(false);
                source["error"] = json!(error.to_string());
                candidate.record(store, false, false)?;
            }
        }
        sources.push(source);
    }
    drop(pending);
    endpoint.close().await;
    let limit = usize::try_from(query["limit"].as_u64().unwrap_or(100))?;
    let result = if opts.split {
        let joined = compile::join(query, &rows)?;
        partial |= joined.as_array().is_some_and(|r| r.len() >= limit);
        joined
    } else {
        let mut unique = BTreeMap::new();
        for row in rows.remove(0) {
            unique.insert(canonical(&row)?, row);
        }
        partial |= unique.len() > limit;
        Value::Array(unique.into_values().take(limit).collect())
    };
    Ok(
        json!({"origin":origin,"local_counts":local,"local_errors":local_errors,"rows":result,"partial":partial,"sources":sources,"skipped":skipped}),
    )
}

/// Serve bounded queries until the request budget or the wall clock expires.
/// A rejected request consumes a slot but cannot terminate the listener.
pub async fn host(store: &GraphStore, opts: &QueryHostArgs) -> Result<Value> {
    let policy = Policy::read(&opts.policy)?;
    ensure!(
        !policy.origins.is_empty() && !policy.callers.is_empty(),
        "expected approved callers and origins"
    );
    ensure!(
        (1..=4096).contains(&opts.requests) && (1..=86400).contains(&opts.timeout),
        "invalid host limits"
    );
    let key = signer().await?;
    let endpoint = transport::bind(Some(network::ALPN), opts.relay).await?;
    ensure!(
        endpoint.id().as_bytes() == &key.verifying_key().to_bytes(),
        "host identity changed"
    );
    network::publish(&endpoint, &opts.ticket, opts.relay)?;
    let mut server = network::Host {
        endpoint: &endpoint,
        signer: &key,
        policy: &policy,
        store,
        seen: BTreeSet::new(),
        relay: opts.relay,
    };
    let mut attempted = 0;
    let mut served = 0;
    let lifetime = async {
        while attempted < opts.requests {
            let Some(incoming) = endpoint.accept().await else {
                break;
            };
            attempted += 1;
            let task = async {
                let conn = timeout(Duration::from_secs(5), async { incoming.await }).await??;
                server.handle(conn).await
            };
            match timeout(Duration::from_secs(125), task).await {
                Ok(Ok(())) => served += 1,
                Ok(Err(e)) => tracing::debug!(error=%e,"refused graph request"),
                Err(_) => tracing::debug!("graph request timed out"),
            }
        }
    };
    let _ = timeout(Duration::from_secs(opts.timeout), lifetime).await;
    endpoint.close().await;
    Ok(json!({"host":endpoint.id().to_string(),"attempted":attempted,"served":served}))
}
