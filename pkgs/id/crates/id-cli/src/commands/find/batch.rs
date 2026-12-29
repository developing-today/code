//! One store or one authenticated connection for an entire query batch.

use std::collections::VecDeque;

use anyhow::{Context, Result, bail, ensure};
use futures_lite::{Stream, StreamExt};
use iroh_blobs::api::tags::TagInfo;

use super::SearchOptions;
use crate::{
    FindMatch, META_ALPN, MetaRequest, MetaResponse, TaggedMatch, create_local_client_endpoint,
    get_serve_info,
    meta_client::{MetaClient, MetaRequester, expect_ok},
    open_store,
    protocol::ranked::{FindWindow, MAX_FIND_ROWS, RankedFind},
};

enum Source {
    Local(id_store::store::StoreType),
    Peer { client: MetaClient, legacy: bool },
}

impl Source {
    async fn open(node: Option<String>, no_relay: bool) -> Result<Self> {
        let client = if let Some(node) = node {
            MetaClient::connect_node(node.parse()?, no_relay).await?
        } else if let Some(info) = get_serve_info().await {
            // A running server may serve an entirely different, ephemeral store.
            let (endpoint, addr) = create_local_client_endpoint(&info).await?;
            let conn = id_core::connectivity::connect(&endpoint, addr, META_ALPN).await?;
            MetaClient::Remote { endpoint, conn }
        } else {
            // Preserve offline blob-only access. Opening a full LocalNode would
            // create unrelated keys and import legacy metadata during a read.
            return Ok(Self::Local(open_store(false).await?));
        };
        Ok(Self::Peer {
            client,
            legacy: false,
        })
    }

    async fn close(self) -> Result<()> {
        match self {
            Self::Local(store) => store.shutdown().await,
            Self::Peer { client, .. } => client.close().await,
        }
    }

    async fn find(
        &mut self,
        query: &str,
        prefer_name: bool,
        window: Option<FindWindow>,
        options: &SearchOptions,
    ) -> Result<(u64, Vec<FindMatch>)> {
        match self {
            Self::Local(store) => {
                collect_local_find_matches(
                    store
                        .as_store()
                        .tags()
                        .list()
                        .await
                        .map_err(anyhow::Error::from),
                    query,
                    prefer_name,
                    window,
                    &options.exclude,
                )
                .await
            }
            Self::Peer { client, legacy } => {
                remote(client, legacy, query, prefer_name, window, options).await
            }
        }
    }
}

pub(super) async fn collect_local_find_matches<E: Into<anyhow::Error>>(
    list: Result<impl Stream<Item = Result<TagInfo, E>> + Unpin>,
    query: &str,
    prefer_name: bool,
    window: Option<FindWindow>,
    exclude: &[String],
) -> Result<(u64, Vec<FindMatch>)> {
    let mut ranked = RankedFind::new(query, prefer_name, window, exclude)?;
    let mut list = list.context("failed to list local tags")?;
    while let Some(item) = list.next().await {
        ranked.push(
            item.map_err(Into::into)
                .context("failed to read local tag")?,
        )?;
    }
    Ok(ranked.finish())
}

pub(super) fn find_response(response: MetaResponse) -> Result<Vec<FindMatch>> {
    match expect_ok(response)? {
        MetaResponse::Find { matches } => Ok(matches),
        _ => bail!("unexpected response to Find"),
    }
}

async fn remote(
    client: &mut impl MetaRequester,
    legacy: &mut bool,
    query: &str,
    prefer_name: bool,
    window: Option<FindWindow>,
    options: &SearchOptions,
) -> Result<(u64, Vec<FindMatch>)> {
    // Exclusion patterns have always been private. Filtering a pre-limited
    // reply could drop valid matches beyond the window, so filter locally.
    if let Some(window) = window.filter(|_| !*legacy && options.exclude.is_empty()) {
        let response = client
            .request(MetaRequest::FindWindow {
                query: query.to_owned(),
                prefer_name,
                window,
            })
            .await?;
        match response {
            MetaResponse::FindWindow { total, matches } => {
                ensure!(
                    matches.len() as u64 == total.min(u64::from(window.rows())),
                    "invalid result length for FindWindow"
                );
                return Ok((total, matches));
            }
            // Pre-extension /iroh-meta/3 nodes reject unknown discriminants
            // before dispatch. Never retry a timeout or an application error.
            MetaResponse::Error { message } if message.starts_with("malformed request: ") => {
                *legacy = true;
            }
            other => {
                expect_ok(other)?;
                bail!("unexpected response to FindWindow");
            }
        }
    }
    let mut rows = find_response(
        client
            .request(MetaRequest::Find {
                query: query.to_owned(),
                prefer_name,
            })
            .await?,
    )?;
    if !options.exclude.is_empty() {
        rows.retain(|m| !options.should_exclude(&m.name, &m.hash.to_string()));
    }
    let total = rows.len() as u64;
    if let Some(window) = window {
        let n = window.rows() as usize;
        if matches!(window, FindWindow::Last(_)) {
            rows.drain(..rows.len().saturating_sub(n));
        } else {
            rows.truncate(n);
        }
    }
    Ok((total, rows))
}

pub(super) async fn unbounded(
    query: &str,
    prefer_name: bool,
    node: Option<String>,
    no_relay: bool,
) -> Result<Vec<FindMatch>> {
    let mut source = Source::open(node, no_relay).await?;
    let result = source
        .find(query, prefer_name, None, &SearchOptions::default())
        .await;
    let closed = source.close().await;
    let (_, rows) = result?;
    closed?;
    Ok(rows)
}

/// A count prints the clipped total. A preview only consumes the first row
/// after selecting the window. Ordinary output preserves every selected row.
#[derive(Clone, Copy)]
pub(super) enum Output {
    Count,
    Preview,
    Rows,
}

pub(super) async fn search(
    queries: &[String],
    prefer_name: bool,
    node: Option<String>,
    no_relay: bool,
    options: &SearchOptions,
    output: Output,
) -> Result<(u64, Vec<TaggedMatch>)> {
    if queries.is_empty() {
        return Ok((0, Vec::new()));
    }
    let mut source = Source::open(node, no_relay).await?;
    let result = collect(&mut source, queries, prefer_name, options, output).await;
    let closed = source.close().await;
    let result = result?;
    closed?;
    Ok(result)
}

async fn collect(
    source: &mut Source,
    queries: &[String],
    prefer_name: bool,
    options: &SearchOptions,
    output: Output,
) -> Result<(u64, Vec<TaggedMatch>)> {
    // Rank each query independently. A first/last N of the concatenated
    // groups needs at most the first/last N from each group. Continue
    // scanning subsequent queries so later errors cannot become success.
    let trailing = options.first.is_none() && options.last.is_some();
    let mut limit = options.first.or(options.last).unwrap_or(usize::MAX);
    if matches!(output, Output::Preview) && !trailing {
        limit = limit.min(1);
    }
    let mut total = 0_u64;
    let mut selected = VecDeque::new();
    for query in queries {
        let available = if trailing {
            limit
        } else {
            limit - selected.len()
        };
        let window = if matches!(output, Output::Count) {
            Some(FindWindow::Count)
        } else if available <= MAX_FIND_ROWS as usize {
            Some(if trailing {
                FindWindow::Last(available as u32)
            } else {
                FindWindow::First(available as u32)
            })
        } else {
            None
        };
        let (count, matches) = source.find(query, prefer_name, window, options).await?;
        total = total.checked_add(count).context("match count overflow")?;
        for m in matches {
            if selected.len() == limit {
                if !trailing || limit == 0 {
                    break;
                }
                selected.pop_front();
            }
            selected.push_back(TaggedMatch {
                query: query.clone(),
                hash: m.hash,
                name: m.name,
                kind: m.kind,
                is_hash_match: m.is_hash_match,
            });
        }
    }
    if matches!(output, Output::Preview) {
        selected.truncate(1);
    }
    Ok((total.min(limit as u64), selected.into()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::MatchKind;
    use iroh_blobs::Hash;

    struct Peer {
        requests: Vec<MetaRequest>,
        replies: VecDeque<MetaResponse>,
    }

    impl MetaRequester for Peer {
        async fn request(&mut self, request: MetaRequest) -> Result<MetaResponse> {
            self.requests.push(request);
            Ok(self.replies.pop_front().unwrap())
        }
    }

    fn row(name: &str) -> FindMatch {
        FindMatch {
            hash: Hash::from_bytes([7; 32]),
            name: name.into(),
            kind: MatchKind::Contains,
            is_hash_match: false,
        }
    }

    #[tokio::test]
    async fn old_peer_negotiates_once_and_exclusions_stay_private() {
        let mut peer = Peer {
            requests: vec![],
            replies: VecDeque::from([
                MetaResponse::Error {
                    message: "malformed request: unknown discriminant".into(),
                },
                MetaResponse::Find {
                    matches: vec![row("a"), row("b")],
                },
                MetaResponse::Find { matches: vec![] },
                MetaResponse::Find {
                    matches: vec![row("skip"), row("keep")],
                },
            ]),
        };
        let opts = SearchOptions::default();
        let mut legacy = false;
        let (_, rows) = remote(
            &mut peer,
            &mut legacy,
            "",
            true,
            Some(FindWindow::Last(1)),
            &opts,
        )
        .await
        .unwrap();
        assert!(legacy);
        assert_eq!(rows[0].name, "b");
        remote(
            &mut peer,
            &mut legacy,
            "",
            true,
            Some(FindWindow::Count),
            &opts,
        )
        .await
        .unwrap();
        let opts = SearchOptions::new(Some(1), None, false, vec!["SKIP".into()]);
        legacy = false;
        let (count, rows) = remote(
            &mut peer,
            &mut legacy,
            "",
            true,
            Some(FindWindow::First(1)),
            &opts,
        )
        .await
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(rows[0].name, "keep");
        assert!(matches!(peer.requests[0], MetaRequest::FindWindow { .. }));
        assert!(
            peer.requests[1..]
                .iter()
                .all(|req| matches!(req, MetaRequest::Find { .. }))
        );
    }

    #[tokio::test]
    async fn bad_lengths_and_store_errors_are_not_downgrades() {
        let mut peer = Peer {
            requests: vec![],
            replies: VecDeque::from([
                MetaResponse::Error {
                    message: "read failed".into(),
                },
                MetaResponse::FindWindow {
                    total: 1,
                    matches: vec![],
                },
                MetaResponse::FindWindow {
                    total: 2,
                    matches: vec![row("unexpected")],
                },
            ]),
        };
        let mut legacy = false;
        for window in [FindWindow::Count, FindWindow::First(1), FindWindow::Count] {
            assert!(
                remote(
                    &mut peer,
                    &mut legacy,
                    "a",
                    true,
                    Some(window),
                    &SearchOptions::default()
                )
                .await
                .is_err()
            );
            assert!(!legacy);
        }
        assert_eq!(peer.requests.len(), 3);
    }
}
