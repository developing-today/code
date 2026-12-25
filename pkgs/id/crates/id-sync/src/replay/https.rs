//! The origin is supplied by the operator. Inventory may identify objects,
//! but may never choose a new destination or override local trust.

use std::{collections::BTreeSet, time::Duration};

use anyhow::{Result, ensure};
use id_core::connectivity::within;
use reqwest::{Client, Url};
use serde::Deserialize;

use super::{Evidence, MAX_BYTES, Progress, ReplayGraph, TIMEOUT, Trust, check_id};
use crate::checked_json::from_slice_unique;

const INDEX_LIMIT: usize = 64 * 1024;
const PAGE_LIMIT: usize = 100;
const PATH: &str = "/try/replay-objects/v1/";

#[derive(Deserialize)]
struct Entry {
    id: String,
    trust: String,
    warning: bool,
}

#[derive(Deserialize)]
struct Listing {
    objects: Vec<Entry>,
    // Missing is an error. Only an explicit null denotes the final page.
    cursor: serde_json::Value,
}

fn validate_cursor(value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.encode_utf16().count() <= 2048
            && !value.chars().any(char::is_control),
        "invalid inventory cursor"
    );
    Ok(())
}

fn base(origin: &str, include_untrusted: bool) -> Result<Url> {
    let mut url = Url::parse(origin)?;
    ensure!(
        url.scheme() == "https"
            && url.path() == "/"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "expected a bare HTTPS origin"
    );
    url.set_path(PATH);
    if include_untrusted {
        url.set_query(Some("includeUntrusted=1"));
    }
    Ok(url)
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(TIMEOUT)
        .build()?)
}

async fn get(client: &Client, url: Url, limit: usize) -> Result<Vec<u8>> {
    let mut response = client.get(url).send().await?;
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "replay request failed ({})",
        response.status()
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes
                .len()
                .checked_add(chunk.len())
                .is_some_and(|total| total <= limit),
            "replay response too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

async fn fetch_with<F, Fut>(
    graph: &ReplayGraph,
    base: &Url,
    id: &str,
    read: &mut F,
) -> Result<Evidence>
where
    F: FnMut(Url, usize) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>>>,
{
    check_id(id)?;
    let mut url = base.clone();
    url.set_path(&format!("{PATH}{id}"));
    let bytes = read(url, MAX_BYTES).await?;
    graph.put(&bytes, Some(id))
}

/// Fetch a single exact object with the same verification path as a mirror.
pub async fn fetch_https(
    graph: &ReplayGraph,
    origin: &str,
    id: &str,
    include_untrusted: bool,
) -> Result<Evidence> {
    let base = base(origin, include_untrusted)?;
    let client = client()?;
    fetch_with(graph, &base, id, &mut |url, limit| get(&client, url, limit)).await
}

/// Pull one page of public evidence. The exclusive cursor is scoped to this
/// origin and filter. Retries skip IDs that reached the graph before failure.
pub async fn mirror_https_page(
    graph: &ReplayGraph,
    origin: &str,
    cursor: Option<&str>,
    include_untrusted: bool,
) -> Result<Progress> {
    let client = client()?;
    within(
        Duration::from_secs(120),
        "mirroring public replays",
        mirror_with(graph, origin, cursor, include_untrusted, |url, limit| {
            get(&client, url, limit)
        }),
    )
    .await
}

async fn mirror_with<F, Fut>(
    graph: &ReplayGraph,
    origin: &str,
    cursor: Option<&str>,
    include_untrusted: bool,
    mut read: F,
) -> Result<Progress>
where
    F: FnMut(Url, usize) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>>>,
{
    let base = base(origin, include_untrusted)?;
    let mut url = base.clone();
    if let Some(value) = cursor {
        validate_cursor(value)?;
        url.query_pairs_mut().append_pair("cursor", value);
    }
    let bytes = read(url, INDEX_LIMIT).await?;
    ensure!(bytes.len() <= INDEX_LIMIT, "inventory exceeds byte budget");
    let listing: Listing = from_slice_unique(&bytes)?;
    ensure!(
        listing.objects.len() <= PAGE_LIMIT,
        "inventory exceeds object budget"
    );
    let next: Option<String> = serde_json::from_value(listing.cursor)?;
    if let Some(value) = next.as_deref() {
        validate_cursor(value)?;
        ensure!(Some(value) != cursor, "repeated inventory cursor");
    }
    // Validate the complete page before fetching anything it references.
    let mut ids = BTreeSet::new();
    for entry in listing.objects {
        check_id(&entry.id)?;
        if include_untrusted || (entry.trust == "official" && !entry.warning) {
            ids.insert(entry.id);
        }
    }
    let mut step = Progress {
        next,
        copied: 0,
        quarantined: 0,
    };
    for id in ids {
        if !graph.contains(&id)? {
            let evidence = fetch_with(graph, &base, &id, &mut read).await?;
            step.copied = step.copied.saturating_add(1);
            if evidence.trust != Trust::Pinned {
                step.quarantined = step.quarantined.saturating_add(1);
            }
        }
    }
    Ok(step)
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::future::ready;
    use tempfile::tempdir;

    const ORIGIN: &str = "https://mirror.example";
    const WIRE: &str = r#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c","payload":"e30=","signature":"51e27e2fbe2dbb19c96e090ad3f74fa90f967947bd2d17723c86658f91811c6a4830c3ed14636cd4477772d8b10495a99aa89929c154031e64d68c9b6f7bfd08"}"#;
    const ID: &str = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";
    const ISSUER: &str = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";

    // Oracle: an opaque cursor is query data only. No metadata can redirect
    // a read or authenticate a signature under a different pin policy.
    #[tokio::test]
    async fn test_replay_https_scope_and_resume() {
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        let data =
            json!({"id":ID,"trust":"official","warning":false,"url":"https://other.example/"});
        let hidden = json!({"id":"0".repeat(64),"trust":"foreign","warning":true});
        let page = json!({"objects":[data.clone(),data,hidden],"cursor":"next&includeUntrusted=1"});
        let mut calls = Vec::new();
        let mut read = |url: Url, limit: usize| {
            calls.push((url.to_string(), limit));
            ready(Ok(if url.path() == PATH {
                page.to_string().into_bytes()
            } else {
                WIRE.as_bytes().to_vec()
            }))
        };
        for expected in [1, 0] {
            let result = mirror_with(&graph, ORIGIN, Some("a+&/="), false, &mut read)
                .await
                .unwrap();
            assert_eq!(result.next.as_deref(), Some("next&includeUntrusted=1"));
            assert_eq!((result.copied, result.quarantined), (expected, expected));
        }
        assert_eq!(calls.len(), 3);
        assert_eq!(
            calls[0],
            (format!("{ORIGIN}{PATH}?cursor=a%2B%26%2F%3D"), INDEX_LIMIT)
        );
        assert_eq!(calls[1], (format!("{ORIGIN}{PATH}{ID}"), MAX_BYTES));
        assert!(graph.get(ID, false).is_err());
        let empty = mirror_with(&graph, ORIGIN, None, false, |_, _| {
            ready(Ok(br#"{"objects":[],"cursor":"more"}"#.to_vec()))
        })
        .await
        .unwrap();
        assert_eq!(empty.next.as_deref(), Some("more"));
    }

    // Oracle: a failed digest check does not commit. Explicit inspection is
    // sent on both listing and object requests and the reader rechecks the pin.
    #[tokio::test]
    async fn test_replay_https_digest_and_inspection() {
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[ISSUER.to_owned()]).unwrap();
        let page = json!({"objects":[{"id":ID,"trust":"foreign","warning":true}],"cursor":null});
        for payload in [WIRE.replace("e30=", "e10="), WIRE.to_owned()] {
            let result = mirror_with(&graph, ORIGIN, None, true, |url, _| {
                assert_eq!(url.query(), Some("includeUntrusted=1"));
                ready(Ok(if url.path() == PATH {
                    page.to_string().into_bytes()
                } else {
                    payload.as_bytes().to_vec()
                }))
            })
            .await;
            if payload == WIRE {
                let step = result.unwrap();
                assert_eq!((step.next, step.copied, step.quarantined), (None, 1, 0));
                assert_eq!(graph.get(ID, false).unwrap().1, WIRE.as_bytes());
            } else {
                assert!(result.is_err());
                assert!(graph.page(None, true).unwrap().is_empty());
            }
        }
    }

    // Oracle: malformed, looping or oversized pages cause no object reads.
    #[tokio::test]
    async fn test_replay_https_limits() {
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        let row = json!({"id":ID,"trust":"official","warning":false});
        for bytes in [
            vec![b' ';INDEX_LIMIT+1],
            json!({"objects":vec![row.clone();101],"cursor":null}).to_string().into_bytes(),
            json!({"objects":[row,{"id":"../private","trust":"official","warning":false}],"cursor":null}).to_string().into_bytes(),
            br#"{"objects":[],"cursor":"previous"}"#.to_vec(),
            br#"{"objects":[],"cursor":null,"cursor":"other"}"#.to_vec(),
            br#"{"objects":[]}"#.to_vec(),
            json!({"objects":[],"cursor":"a".repeat(2049)}).to_string().into_bytes(),
        ]{
            assert!(mirror_with(&graph,ORIGIN,Some("previous"),false,|url,_|{
                assert_eq!(url.path(),PATH);
                ready(Ok(bytes.clone()))
            }).await.is_err());
        }
        for origin in [
            "http://mirror.example",
            "https://user@mirror.example",
            "https://mirror.example/path",
            "https://mirror.example/?x=1",
        ] {
            assert!(base(origin, false).is_err());
        }
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            /// `validate_cursor` accepts non-empty strings with no control
            /// characters and at most 2048 UTF-16 code units, and rejects all
            /// others (including supplementary-plane chars counted as 2 units).
            #[test]
            fn validate_cursor_matches_utf16_and_control_rules(
                s in prop_oneof![
                    Just(String::new()),
                    Just("\u{1F600}".repeat(1024)),
                    Just("\u{1F600}".repeat(1025)),
                    Just("a".repeat(2048)),
                    Just("a".repeat(2049)),
                    "\\PC{0,64}",
                ],
            ) {
                let expected_ok = !s.is_empty()
                    && s.encode_utf16().count() <= 2048
                    && !s.chars().any(char::is_control);
                prop_assert_eq!(validate_cursor(&s).is_ok(), expected_ok);
            }

            /// `base` accepts only bare `https://<host>[:<port>]/` origins
            /// without userinfo, non-root path, query, or fragment, and maps
            /// `include_untrusted` strictly to `?includeUntrusted=1`.
            #[test]
            fn base_enforces_bare_https_origin(
                label in "[a-z0-9]{1,12}",
                port in prop::option::of(1024_u16..65535),
                include_untrusted in any::<bool>(),
            ) {
                let origin = match port {
                    Some(p) => format!("https://{label}.example:{p}"),
                    None => format!("https://{label}.example"),
                };
                let url = base(&origin, include_untrusted).unwrap();
                prop_assert_eq!(url.scheme(), "https");
                prop_assert_eq!(url.path(), PATH);
                prop_assert_eq!(
                    url.query(),
                    if include_untrusted { Some("includeUntrusted=1") } else { None }
                );

                // Non-HTTPS, extra path, query, fragment, or userinfo must fail.
                prop_assert!(base(&origin.replacen("https://", "http://", 1), include_untrusted).is_err());
                let extra_url = format!("{origin}/extra");
                prop_assert!(base(&extra_url, include_untrusted).is_err());
                let query_url = format!("{origin}/?a=1");
                prop_assert!(base(&query_url, include_untrusted).is_err());
                let frag_url = format!("{origin}/#frag");
                prop_assert!(base(&frag_url, include_untrusted).is_err());
                let userinfo_url = format!("https://user@{label}.example");
                prop_assert!(base(&userinfo_url, include_untrusted).is_err());
            }

            /// `mirror_with` rejects any page whose `cursor` repeats the input
            /// cursor, and never performs object reads on a rejected page.
            #[test]
            fn mirror_with_rejects_repeated_cursor_without_object_fetches(
                cursor in "[a-zA-Z0-9_-]{1,32}",
            ) {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let dir = tempdir().unwrap();
                    let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
                    let page = json!({"objects": [], "cursor": cursor}).to_string().into_bytes();
                    let mut fetched_paths = Vec::new();
                    let res = mirror_with(&graph, ORIGIN, Some(&cursor), false, |url, _| {
                        fetched_paths.push(url.path().to_owned());
                        ready(Ok(page.clone()))
                    })
                    .await;
                    assert!(res.is_err());
                    assert_eq!(fetched_paths, vec![PATH.to_owned()]);
                });
            }

            /// `mirror_with` filters non-official or warning-flagged entries
            /// when `include_untrusted == false`, while admitting them when
            /// `include_untrusted == true`, and retries are idempotent.
            #[test]
            fn mirror_with_trust_filtering_and_idempotent_retry(
                trust in prop_oneof![Just("official"), Just("foreign"), Just("community")],
                warning in any::<bool>(),
                include_untrusted in any::<bool>(),
            ) {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                rt.block_on(async {
                    let dir = tempdir().unwrap();
                    let graph = ReplayGraph::open(dir.path(), &[ISSUER.to_owned()]).unwrap();
                    let page = json!({
                        "objects": [{"id": ID, "trust": trust, "warning": warning}],
                        "cursor": null
                    })
                    .to_string()
                    .into_bytes();
                    let expect_fetch = include_untrusted || (trust == "official" && !warning);
                    let first = mirror_with(&graph, ORIGIN, None, include_untrusted, |url, _| {
                        ready(Ok(if url.path() == PATH {
                            page.clone()
                        } else {
                            WIRE.as_bytes().to_vec()
                        }))
                    })
                    .await
                    .unwrap();
                    assert_eq!(first.next, None);
                    assert_eq!(first.copied, usize::from(expect_fetch));
                    assert_eq!(first.quarantined, 0);

                    // Second pass over the same page must copy 0 objects.
                    let second = mirror_with(&graph, ORIGIN, None, include_untrusted, |url, _| {
                        ready(Ok(if url.path() == PATH {
                            page.clone()
                        } else {
                            WIRE.as_bytes().to_vec()
                        }))
                    })
                    .await
                    .unwrap();
                    assert_eq!(second.copied, 0);
                    assert_eq!(second.quarantined, 0);
                });
            }
        }
    }
}
