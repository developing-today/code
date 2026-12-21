# Public service discovery for ID (#28057)

ID peers need to locate public rooms, players, boards, servers and replay providers before they know a host. A typed, operator-declared public selector drives both Mainline lookup and a live request to the resulting Iroh endpoint. Discovery must never walk local worlds, saves, credentials, private graph data or social contacts. Mainline indexes are public and stale records can outlive withdrawal. Require a fresh authenticated response and expire it locally. Keep explicit direct peers separate from all public lookups. Leave content transfer and trust decisions to their respective protocols.

**Verified when** two independently keyed endpoints answer a third client on isolated loopback, only requested active services are visible, stale or invalid responses fail closed and a local Mainline test network resolves an announced selector. A separate deployment receipt is needed to demonstrate external reachability and independent administration.

## Operator guide

Build the root binary with `cargo build --locked -p id --no-default-features --features dht` and the CLI peer with `cargo build --locked -p id-cli --no-default-features --features dht --bin id-discover` under `pkgs/id`. Direct and explicit-relay discovery work without the optional feature. Mainline requires outbound UDP. A public DHT query discloses the public topic hash and the network address of the client. Public announcements can be correlated with an endpoint. Use public slugs only. A name is a service claim, never access to a world. Do not use private room names, personal handles, object IDs or secrets.

### Direct, offline and permanent operation

Start two independent temporary peers and copy their endpoint IDs from startup JSON. Use a separate client to query each. These commands need no central site, DNS, DHT or relay.

```sh
id-discover announce --service room:arcade --service presence:arcade --listen 127.0.0.1:42101
id-discover announce --service room:arcade --service board:arcade --listen 127.0.0.1:42102
id-discover seek --service room:arcade --peer "$FIRST" --addr 127.0.0.1:42101
id-discover seek --service room:arcade --peer "$SECOND" --addr 127.0.0.1:42102
id-discover seek --service board:arcade --peer "$FIRST" --addr 127.0.0.1:42101
```

The last command should print an empty array and return nonzero. Supplying `--peer` with `--dht` must be rejected before a socket opens. The temporary CLI serves directory answers only. A presence claim means that endpoint is answering for the named room. A player, a score and a replay still require their own evidence.

For a permanent ID server, use a dedicated, empty state directory and retain its endpoint key across restarts. Never enable this example on a store containing private records. The existing ID server also serves its normal protocols. The public directory itself has no write, sync or object transfer operation. Keep automatic gossip and mDNS off unless deliberately enabled.

```sh
ID_PUBLIC_SERVICES=room:arcade,server:arcade \
  id --data-dir /var/lib/id-arcade serve --iroh-port 42103 \
  --no-gossip --no-mdns --no-default-bootstrap --dht
id-discover seek --service room:arcade --dht
```

For a restricted direct deployment use the temporary CLI peer or the dedicated replay peer. The general ID server retains its preexisting public endpoint defaults unless explicitly replaced. The search command uses a read-only Mainline address lookup by default. Endpoint addresses and service records still use separate Mainline library versions, tracked in #28005. The server's `--dht` flag alone does not list services.

### NixOS and relay

Use [the ID module](../../pkgs/id/nix/id-module.nix) with an ID package built with the optional feature for DHT. These options do not open the firewall. The relay and index are separate services. All names and addresses below are placeholders. Use your own controlled endpoints.

```nix
services.id.instances.arcade = {
  enable = true;
  web = false;
  noGossip = true;
  noMdns = true;
  extraArgs = [ "--no-default-bootstrap" ];
  publicDiscovery = {
    services = [ "room:arcade" "server:arcade" ];
    dht = true;
    relay = "https://relay.example.org";
    bootstrap = [ "192.0.2.10:6881" ];
    index = [ "192.0.2.11:6882" ];
  };
};
```

Set the same replacement Mainline seeds and UDP address index on the reader. The seeds replace public Mainline bootstrap. Supplying replacement seeds requires both the index and an exclusive relay, preventing fallback to the separate public address lookup. Omit both lists for public discovery. The custom relay must have a trusted TLS certificate and an HTTPS origin with no embedded credentials, query or path.

```sh
ID_DHT_BOOTSTRAP=192.0.2.10:6881 ID_DHT_INDEX=192.0.2.11:6882 \
  id-discover seek --service room:arcade --dht --relay https://relay.example.org
id-discover seek --service room:arcade --peer "$SERVER" --relay https://relay.example.org
```

The equivalent server variables are `ID_PUBLIC_SERVICES`, `ID_PUBLIC_RELAY`, `ID_DHT_BOOTSTRAP` and `ID_DHT_INDEX`. Lists use comma separators without spaces. Use the same relay origin for the announcer and client. The [standalone relay package](../../pkgs/deploy/iroh-relay.nix) already bundles [the tunnel configuration](../../pkgs/id/tests/fixtures/relay/tunnel.toml). The [system service registry](../../pkgs/deploy/services.nix) provides the `iroh-relay` target, SIGINT shutdown and a loopback health probe. On an authorized relay host with the dedicated account, deploy that target separately and enable `iroh-relay.service`. Keep HTTP 3340 and metrics 9090 on loopback. Terminate trusted TLS on the tunnel, support WebSocket upgrades and limit bandwidth and connections before publishing the hostname. Configure the relay's advertised URL for its installed version and verify signed handshakes. UDP address discovery stays off on the tunnel. The relay carries encrypted transport only and needs neither replica storage nor ID credentials. The pkarr DNS server is distinct from a Mainline UDP address index.

### Failure handling and verification

Inspect `journalctl -u id-arcade -u iroh-relay` for startup errors and publication retries. Probe `http://127.0.0.1:3340/ping` from the relay host, then require a successful live query from a separate client. A running service or an HTTP 200 alone does not prove relay connectivity. Synchronize clocks. Hints are valid for at most 60 seconds. The directory caps requests at 80 bytes, replies at eight bytes, declarations at 32, concurrent responder slots at 64 and candidate dials at 32 per query. Probe and index initialization deadlines are ten seconds each. The publisher renews Mainline entries in the background. A missing or stale result is unavailable, never grounds for a trust upgrade or a public fallback.

To withdraw, remove the service list and DHT opt-in, restore the earlier relay and seed settings and restart the instance. Dropping the publisher stops renewal. Cached DHT entries can survive until their network TTL, but live probes will no longer confirm them. If bootstrap or the index is unavailable, restart without DHT and use pinned direct addresses. Restore the protected endpoint state from backup to retain its identity, or redistribute a new endpoint ID after rotation. The relay can be stopped independently.

Run the following focused checks from `pkgs/id` on Fleet.

```sh
cargo test --locked -p id-sync --features dht --lib test_public_directory
cargo test --locked -p id-cli --no-default-features --features dht --bin id-discover test_public_directory
cargo test --locked -p id --no-default-features --features dht --test world_dht_testnet test_public_directory
```

The tests exercise two independent keys and a client over direct Iroh, expiry and invalid selector handling, and a local Mainline testnet with UDP address index and a relay-only probe. The relay fixture trusts its self-signed test certificate only inside the test. Production clients keep normal TLS verification. No new runtime dependencies are required.

At inspection on 2026-12-19, the available host reported `id-primary.service` active and both `iroh-relay.service` and `iroh-dns-server.service` inactive. The checked-in pilot advertises a tunnel route, which is not a current reachability receipt. No instance was opted in, no public service activated, and no live DNS or trust configuration changed. Independent-host replay retrieval and validator evidence remain rollout checks under #28052.

---

## 2026-12-19T06-10-30Z Update: public replay provider

Build `id-replay` alongside `id-discover` by adding `--bin id-replay` to the id-cli build. Serve only a dedicated public replica, using a protected endpoint key file and independently obtained issuer pin. Replication is read-only unless the operator separately supplies deposit identities. On the replica, `--advertise` is required to enable responses and `--dht` is a separate explicit choice. Mainline publication requires an explicit HTTPS relay. The provider never inherits a generic server's list of public services.

```sh
id-replay --store /var/lib/arcade-replica --pin "$ISSUER" --relay "$RELAY" \
  serve --key-file /run/credentials/endpoint --advertise replay:arcade --dht
id-discover seek --service replay:arcade --dht --relay "$RELAY"
id-replay --store ./public-cache --pin "$ISSUER" --relay "$RELAY" \
  pull --peer "$SELECTED_ENDPOINT" --id "$OBJECT_ID"
```

Select the endpoint from the live response before pulling. For a direct-only provider omit both relay and DHT flags and set `--listen IP:PORT`. The client then uses the pinned peer and `--addr IP:PORT` for both commands. The integration test resolves one host using a local Mainline network, pulls the signed fixture into an independent second host and queries that host through a relay before a fresh client retrieves the exact bytes and checks its own issuer pin. This tests public transport and issuer provenance. The fixture is not a game score, and one CI runner is not two independently administered deployments.

---

## 2026-12-19T06-35-00Z Update: offline startup and recovery

A live operator trial exposed a startup race. The UDP index may spend 30 seconds reading its signed list, while the original bootstrap wrapper cut off requests at 10 seconds. Mainline initialization now runs behind the serving router. An inaccessible index cannot delay direct or relay service startup. A watcher using `--dht` retries until the configured service index initializes. A one-shot query still reports an error. Both paths keep their selected destinations. Invalid configuration is rejected before starting discovery.

The index gets 60 seconds per attempt, followed by delays of 5, 10, 20, 40 and then 60 seconds between failures. Watch mode accepts Ctrl-C while initializing. Look for the Mainline retry and initialization messages on standard error. Index initialization alone does not prove that a topic was published. Confirm availability with a second client. Each live probe still has its own ten-second budget. Dropping the router's announcement guard stops pending retries and renewal. Use a pinned peer and relay in a separate reader process for direct monitoring even while Mainline is down.

### Choosing an index

With no custom seeds or index, the client first asks Mainline for the n0 signed list. After an error or a 15-second deadline it can fetch the corresponding signed packet from `https://pkarr.pubky.org` with a five-second timeout, no redirects, a 1,072-byte response limit and the n0 key pinned by Iroh. Reject future sequences beyond five minutes and packets older than 180 days. The sequence is the list revision time, which can stay fixed through periodic republication. A fresh native list takes precedence over the fallback. Indexes supply only endpoint candidates. A configured index bypasses both automatic discovery routes.

For an isolated index, run `id-discover index --listen 127.0.0.1:6882`. Bind only to a specific operator-owned IPv4 address for a remote deploy. The service uses no bootstrap peers or public announcements. It stores at most 8,192 signed endpoint records for one hour, at most 16 per IP, with 50 requests per IP and 1,024 total per second. It verifies the source socket using a one-use 30-second challenge. Stop the service to discard all mappings.

Point both the advertiser and reader at that exact UDP address via `ID_DHT_INDEX`. Every participant must reach the same UDP index and the Mainline nodes through compatible source address mappings. A loopback index is suitable for the local test network, not public NAT traversal. An HTTPS relay cannot transport Mainline UDP or replace this index. The index executable does not itself run a DHT seed. The pinned n0 client only allows a wildcard socket, so this service uses the upstream index store and wire format over a separately bound Tokio socket.
