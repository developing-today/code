//! Verification of the public replay discovery and pull command.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use std::time::Duration;
use tempfile::tempdir;

const SERVICE: &str = "replay:arcade";
const PIN: &str = "ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c";
const ID: &str = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";
const WIRE: &str = r#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c","payload":"e30=","signature":"51e27e2fbe2dbb19c96e090ad3f74fa90f967947bd2d17723c86658f91811c6a4830c3ed14636cd4477772d8b10495a99aa89929c154031e64d68c9b6f7bfd08"}"#;

// Oracle: exact command grammar, no guessed destinations or private names.
#[test]
fn test_replay_find_arguments() {
    let base = [
        "id-replay",
        "--store",
        "cache",
        "--pin",
        PIN,
        "--relay",
        "https://relay.example",
        "find",
        "--service",
        SERVICE,
        "--id",
        ID,
    ];
    assert!(Cli::try_parse_from(base).is_err());
    assert!(Cli::try_parse_from(base.into_iter().chain(["--dht"])).is_ok());
    assert!(Cli::try_parse_from(base.into_iter().chain(["--dht", "--peer", PIN])).is_err());
    assert!(
        Cli::try_parse_from(
            base.into_iter()
                .chain(["--dht", "--origin", "https://other.example"])
        )
        .is_err()
    );
    assert!(validate_find(SERVICE, ID, true, false).is_ok());
    assert!(validate_find("room:arcade", ID, true, false).is_err());
    assert!(validate_find("replay:private/save", ID, true, false).is_err());
    assert!(validate_find(SERVICE, "../file", true, false).is_err());
    assert!(validate_find(SERVICE, ID, false, false).is_err());
    assert!(validate_find(SERVICE, ID, false, true).is_ok());
}

async fn endpoint() -> Endpoint {
    builder(None, false)
        .unwrap()
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .bind()
        .await
        .unwrap()
}

fn addr(endpoint: &Endpoint) -> EndpointAddr {
    EndpointAddr::from(endpoint.id()).with_ip_addr(endpoint.bound_sockets()[0])
}

async fn host(service: &str, with_object: bool) -> (tempfile::TempDir, Router, EndpointAddr) {
    let dir = tempdir().unwrap();
    let pins = [PIN.to_owned()];
    if with_object {
        ReplayGraph::open(dir.path(), &pins)
            .unwrap()
            .put(WIRE.as_bytes(), Some(ID))
            .unwrap();
    }
    let replica = Replica::open(dir.path(), &pins, &[]).unwrap();
    let host = endpoint().await;
    let address = addr(&host);
    let router = Router::builder(host)
        .accept(
            directory::ALPN,
            Directory::new(vec![service.to_owned()]).unwrap(),
        )
        .accept(replay::ALPN, replica)
        .spawn();
    (dir, router, address)
}

// Oracle: only the live matching provider actually holding the requested
// envelope can supply it. A local reader without the pin cannot promote it.
#[tokio::test]
async fn test_replay_find_providers() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let (_a, wrong, wrong_addr) = host("replay:other", true).await;
        let (_b, empty, empty_addr) = host(SERVICE, false).await;
        let (_c, matching, source) = host(SERVICE, true).await;
        let client = endpoint().await;
        let reader = tempdir().unwrap();
        let graph = ReplayGraph::open(reader.path(), &[PIN.to_owned()]).unwrap();
        let candidates = [
            addr(&client),
            wrong_addr,
            empty_addr.clone(),
            empty_addr,
            source.clone(),
        ];
        let (provider, evidence) = find_from(&graph, &client, SERVICE, ID, false, candidates)
            .await
            .unwrap();
        assert_eq!(provider, source.id);
        assert_eq!(evidence.id, ID);
        assert_eq!(evidence.trust, Trust::Pinned);
        assert_eq!(graph.get(ID, false).unwrap().1, WIRE.as_bytes());
        let no_pin = tempdir().unwrap();
        let unpinned = ReplayGraph::open(no_pin.path(), &[]).unwrap();
        assert!(
            find_from(&unpinned, &client, SERVICE, ID, false, [source.clone()])
                .await
                .is_err()
        );
        assert!(unpinned.get(ID, false).is_err());
        assert_eq!(unpinned.get(ID, true).unwrap().0.trust, Trust::Unpinned);
        let (_, foreign) = find_from(&unpinned, &client, SERVICE, ID, true, [source])
            .await
            .unwrap();
        assert_eq!(foreign.trust, Trust::Unpinned);
        client.close().await;
        wrong.shutdown().await.unwrap();
        empty.shutdown().await.unwrap();
        matching.shutdown().await.unwrap();
    })
    .await
    .unwrap();
}
