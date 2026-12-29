//! Tier keyword stores (`atlas-core-<tier>-keyword`, #34290): the
//! keyword branch's home after the monolith.
//!
//! Why a separate store family: the scan shards and the tier
//! content stores run on TursoDB in MVCC mode, and MVCC rejects
//! virtual tables outright ("Virtual tables are not supported in
//! MVCC mode"), so no `chunks_fts` can ever live in them — that is
//! the #5669/#5755 FTS gap that kept the keyword branch on the
//! monolith. The keyword stores are plain journal-mode databases
//! holding a monolith-shaped copy of the corpus — `chunks`,
//! message link rows, `sessions`, `session_labels` — plus the
//! monolith's own `chunks_fts` over the chunks, so the monolith's
//! FTS statement ([`fts_stmt`]) evaluates the branch, session
//! filters and sensitivity ceiling included, inside each store
//! verbatim.
//!
//! The ceiling discipline is the content stores' own, reused
//! unchanged: discovery is the service's maximum (a store above
//! the ceiling or without a credential is never connected, only
//! recorded as a [`Rejection`](super::Rejection)), and each query
//! re-gates the connected stores by the caller's own ceiling.

use std::sync::Arc;

use super::{
    Rejection, SHARD_PREFIX, ShardConnector, ShardEndpoint, ShardLister, ShardTransport, Tier,
    TierCeiling,
};
use crate::error::{Error, Result};
use crate::filters::{Filters, TURSO_SHAPE, fts_stmt};
use crate::types::{BranchHit, Stmt};

/// The keyword store database name for a tier:
/// `atlas-core-<tier>-keyword`.
pub fn keyword_store_name(tier: Tier) -> String {
    format!("{SHARD_PREFIX}{}-keyword", tier.name())
}

/// `atlas-core-<tier>-keyword` -> tier. Content stores, scan
/// shards and anything else do not parse: they are not keyword
/// stores.
pub fn parse_keyword_store_name(name: &str) -> Option<Tier> {
    let rest = name.strip_prefix(SHARD_PREFIX)?;
    Tier::parse(rest.strip_suffix("-keyword")?)
}

/// One connected tier keyword store.
#[derive(Clone)]
pub struct KeywordStore {
    pub name: String,
    pub tier: Tier,
    pub endpoint: ShardEndpoint,
    transport: Arc<dyn ShardTransport>,
}

impl KeywordStore {
    fn run(&self, stmt: &Stmt) -> Result<Vec<crate::types::Row>> {
        self.transport
            .pipeline(std::slice::from_ref(stmt))
            .map_err(|e| Error::backend(format!("keyword store {}: {e}", self.name)))?
            .into_iter()
            .next()
            .ok_or_else(|| Error::backend(format!("keyword store {}: no result set", self.name)))
    }
}

/// The connected tier keyword stores, in ascending tier order.
pub struct KeywordStores {
    stores: Vec<KeywordStore>,
    /// The highest tier this set was discovered under (the
    /// service's maximum). Stores above it were never connected.
    discovery_ceiling: TierCeiling,
    /// Candidates that did not join the set, with the reason —
    /// the explicit-degradation record.
    pub rejections: Vec<Rejection>,
}

impl KeywordStores {
    pub fn stores(&self) -> &[KeywordStore] {
        &self.stores
    }

    pub fn discovery_ceiling(&self) -> TierCeiling {
        self.discovery_ceiling
    }

    /// The stores admitted by a per-query `ceiling`, in ascending
    /// tier order (the set's own order).
    fn admitted(&self, ceiling: TierCeiling) -> impl Iterator<Item = &KeywordStore> {
        self.stores.iter().filter(move |s| ceiling.admits(s.tier))
    }

    /// Whether any store admitted by `ceiling` can serve the
    /// keyword branch.
    pub fn any(&self, ceiling: TierCeiling) -> bool {
        self.admitted(ceiling).next().is_some()
    }

    /// Names of the stores admitted by `ceiling`, for the
    /// backend's serving notes.
    pub fn store_names(&self, ceiling: TierCeiling) -> Vec<String> {
        self.admitted(ceiling).map(|s| s.name.clone()).collect()
    }

    /// The keyword (FTS) branch pool, served from the tier keyword
    /// stores (#34290 — blocker B1 of the monolith-retirement
    /// preflight: the branch used to run on the monolith's
    /// `chunks_fts`). Each admitted store runs the monolith's own
    /// `fts_stmt` (identical joins, filters and ceiling) over its
    /// own chunks, and the per-store rankings merge by **rank
    /// interleave**: fusion consumes FTS hits by rank (RRF), never
    /// by bm25 score, so cross-store score comparison would be
    /// meaningless.
    ///
    /// Oracle (pool membership): any chunk in the union's global
    /// top-`pool` by this merge is in its own store's top-`pool`,
    /// so asking each store for `pool` rows loses nothing the
    /// merged pool could have contained.
    pub fn fts_pool(
        &self,
        filters: &Filters,
        match_expr: &str,
        pool: usize,
        ceiling: TierCeiling,
    ) -> Result<Vec<BranchHit>> {
        let mut per_store: Vec<Vec<i64>> = Vec::new();
        for store in self.admitted(ceiling) {
            let rows = store.run(&fts_stmt(TURSO_SHAPE, filters, match_expr, pool))?;
            per_store.push(rows.iter().filter_map(|r| r.get_i64("cid")).collect());
        }
        let mut out: Vec<BranchHit> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut rank = 0;
        while out.len() < pool {
            let mut advanced = false;
            for ids in &per_store {
                if let Some(id) = ids.get(rank) {
                    advanced = true;
                    if seen.insert(*id) {
                        out.push(BranchHit {
                            chunk_id: *id,
                            dist: None,
                        });
                        if out.len() == pool {
                            break;
                        }
                    }
                }
            }
            if !advanced {
                break;
            }
            rank += 1;
        }
        Ok(out)
    }
}

/// Resolve the tier keyword stores: list candidates, drop
/// everything that is not a keyword store, and *without
/// connecting* reject stores above the ceiling or without a
/// credential; connect the rest and probe each for a readable
/// `chunks` table and a present `chunks_fts` index, recording
/// failures as rejections. A keyword store without the index is
/// useless to the branch, so — unlike a content store — it does
/// not join the set at all.
pub fn discover_keyword_stores(
    lister: &dyn ShardLister,
    connector: &dyn ShardConnector,
    ceiling: TierCeiling,
) -> Result<KeywordStores> {
    if !connector.can_open(ceiling.0) {
        return Err(Error::fatal(format!(
            "keyword-store discovery: ceiling `{}` needs a {}-tier credential ({}); none is available",
            ceiling.0,
            ceiling.0,
            ceiling.0.token_env()
        )));
    }
    let mut rejections = Vec::new();
    let mut stores = Vec::new();
    for ep in lister.list()? {
        let Some(tier) = parse_keyword_store_name(&ep.name) else {
            continue;
        };
        if !ceiling.admits(tier) {
            rejections.push(Rejection {
                name: ep.name,
                reason: format!("tier {tier} is above the ceiling {}", ceiling.0),
            });
            continue;
        }
        if !connector.can_open(tier) {
            rejections.push(Rejection {
                name: ep.name,
                reason: format!("no {tier}-tier credential ({})", tier.token_env()),
            });
            continue;
        }
        match connector.connect(&ep, tier) {
            Ok(t) => {
                let probe = t.pipeline(&[
                    Stmt::new("SELECT COUNT(*) AS n FROM chunks", vec![]),
                    Stmt::new(
                        "SELECT COUNT(*) AS n FROM sqlite_master \
                         WHERE type = 'table' AND name = 'chunks_fts'",
                        vec![],
                    ),
                ]);
                match probe {
                    Ok(sets) => {
                        let mut sets = sets.into_iter();
                        let _chunks = sets.next();
                        let fts = sets
                            .next()
                            .and_then(|rows| rows.into_iter().next())
                            .and_then(|r| r.get_i64("n"))
                            .unwrap_or(0)
                            > 0;
                        if fts {
                            stores.push(KeywordStore {
                                name: ep.name.clone(),
                                tier,
                                endpoint: ep,
                                transport: t,
                            });
                        } else {
                            rejections.push(Rejection {
                                name: ep.name,
                                reason: "keyword store carries no chunks_fts index".to_string(),
                            });
                        }
                    }
                    Err(e) => rejections.push(Rejection {
                        name: ep.name,
                        reason: format!("keyword store unreadable: {e}"),
                    }),
                }
            }
            Err(e) => rejections.push(Rejection {
                name: ep.name,
                reason: format!("keyword store connection failed: {e}"),
            }),
        }
    }
    stores.sort_by_key(|s| s.tier.level());
    Ok(KeywordStores {
        stores,
        discovery_ceiling: ceiling,
        rejections,
    })
}
