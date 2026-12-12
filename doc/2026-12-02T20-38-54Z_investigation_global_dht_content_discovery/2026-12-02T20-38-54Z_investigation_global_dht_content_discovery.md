# Investigation: Global (Mainline DHT) Content Discovery for Public Worlds

- **Date:** 2026-12-02
- **Issue:** developing-today/code#2263 (follow-up D of #2050, epic #2056)
- **Gate:** follow-up A, #2260, closed 2026-11-16. The holder table is
  `pkgs/id/crates/id-core/src/holders.rs`.
- **Main at time of writing:** `1b693f60f`
- **Recommendation:** **adapt.** Announce one Mainline infohash per opted-in
  public world, never one per blob. Resolve it through the address index, then
  hand off to the in-world holder query that #2260 already built. Default off,
  behind the existing `dht` feature. Implementation issue: #18519.

## 1. Evidence base

The issue asks for a code read of the experiment, not just the blog. The
experiment's GitHub repository (`n0-computer/iroh-content-discovery`) is
outside this repo's access scope, so the code read uses the crates n0
published from it to crates.io. Each was downloaded as a `.crate` archive and
read in full where cited:

| Crate                              | Version | Published  | Role                                                    |
| ---------------------------------- | ------- | ---------- | ------------------------------------------------------- |
| `iroh-mainline-endpoint-discovery` | 0.2.0   | 2026-11-18 | Client: publish infohashes, resolve them to EndpointIds |
| `udp-addr-index`                   | 0.2.0   | 2026-11-18 | Address-index server (lib + binary)                     |
| `udp-addr-index-proto`             | 0.2.0   | 2026-11-18 | Wire format shared by both                              |
| `iroh-mainline-content-discovery`  | 0.6.0   | older      | Earlier tracker design (iroh 0.34); context only        |
| `iroh-content-discovery`           | 0.3.0   | older      | Earlier tracker design; context only                    |

The current design is the first three crates. The `udp-addr-index` crate's
`repository` field points at the experiment repo, and
`iroh-mainline-endpoint-discovery` depends on `udp-addr-index-proto`, so these
are the experiment's published code. The two older crates use a tracker plus
`announce_peer` with the first 20 bytes of the BLAKE3 hash; the new design
replaces both, so they are not evaluated further.

Secondary source: the iroh blog post "Iroh global content discovery" (2026).

## 2. How the experiment works (from the code)

### Announce

`Publisher` (`publisher.rs`) keeps two things current:

1. **One signed index record** on an address-index server.
   `SignedRecord::sign` (`record.rs`) signs `{ addr: SocketAddrV4, ts }` with
   the endpoint's `SecretKey`. `addr` is the public socket the index server
   observed for the publisher, so a record copied into another socket's slot
   fails `SignedRecord::decode`, which checks both the signature and that
   `record.addr() == slot`. Republished every `INDEX_REFRESH` = 30 min; the
   server keeps it for `value_ttl_secs` = 1 h.
2. **One Mainline announcement per registered infohash.** Each infohash gets
   its own worker that runs `get_closest_nodes(hash)` then
   `announce_peer(hash, None)` (implied port, so the DHT stores the observed
   socket). Renewed every `REFRESH` = 10 min minus up to 60 s jitter; failures
   retry after 30 s. All workers share one pacing lock with
   `ANNOUNCE_SPACING` = 250 ms between announcement starts.

The infohash for a blob is `infohash_from_blake3(h) = SHA-1(h.as_bytes())`
(`lib.rs`). The mapping is caller-defined: `add_infohash` takes any 20-byte
`Id`, so nothing forces one infohash per blob.

### Lookup

`Resolver::resolve` (`resolver.rs`) runs `get_peers(infohash)`, then asks the
address index for each returned compact IPv4 socket and keeps the records that
decode and verify. The output is a stream of `EndpointId`s. The `blobs`
example then hands those to the iroh-blobs downloader through its
`ContentDiscovery` trait, which is where the size query and BLAKE3
verification happen.

### The address index

`udp-addr-index` (`lib.rs`, `store.rs`, `udp.rs`) is an in-memory map from
`SocketAddrV4` to at most `MAX_VALUE_LEN` opaque bytes. It runs on the same
UDP socket as a Mainline node, picking its packets off by a magic prefix.

- **Anti-spoofing:** a put needs a stateless token: a BLAKE3 keyed hash of
  the source socket and a 30 s time bucket. A client must round-trip from its
  real socket to get one. Values are opaque; **the server verifies no
  signature.** Readers verify.
- **Limits (defaults):** 2,000,000 entries, 16 entries per IPv4 address,
  1 h TTL, 50 requests/s per IP with a burst of 100, in 65,536 hashed
  rate-limit buckets. A full store evicts the entry nearest to expiry.
- **What it learns:** the publisher's public IPv4 socket, its EndpointId, and
  the signing time. It does not learn which hashes the publisher announced;
  that lives in the DHT, not the index. It also sees every reader's IP and
  which socket they looked up.
- **Server discovery** (`addr_index.rs`, `server_list.rs`): explicit servers
  first; otherwise a Pkarr list signed by a trusted key (n0's
  `DEFAULT_INDEX_LIST_KEY`, at most two servers); otherwise servers announced
  under a rendezvous infohash, which the code itself calls untrusted ("anyone
  can announce").
- **IPv4 only.** Every type is `SocketAddrV4`.

## 3. Drew's three questions

### 3.1 What actually lands on the DHT

Whatever infohashes the publisher registers, each as a separate announcement
storing the publisher's public IPv4 socket. In the experiment as shipped, that
is **one announcement per blob hash.**

That choice decides the scaling ceiling. Because of the shared 250 ms pacing,
one publisher can start at most 4 announcements per second, so at most about
2,160 to 2,400 infohashes can be kept fresh inside one 9 to 10 minute refresh
window. Past that, announcements expire before they are renewed. Each
announcement also costs a full `get_closest_nodes` walk (tens of UDP
round-trips). A world with tens of thousands of blobs cannot be announced
per blob from one endpoint.

For id the answer should be **nodes, not content**: announce one infohash per
opted-in public world, for example `SHA-1` of a domain-separated BLAKE3 hash
of the world id. The DHT then says "an endpoint at this IP serves public
world W", not "an endpoint at this IP holds blob B". Per-blob holder answers
come from the world's own channels (#2260's provider table, answered by any
holder or the world's public server). This scales with worlds per node, which
is small, and leaks less: the DHT learns which public worlds an IP serves, not
its full content set.

### 3.2 DHT, gossip and relay are separate layers

| Layer                                                                      | Carries                                                                                                                                                     | Without it                                                                                                                    |
| -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| **Mainline DHT**                                                           | Rendezvous only: infohash to IPv4 sockets, plus (in id today) signed endpoint address records via `iroh-mainline-address-lookup`.                           | A reader who knows nobody in a world has no way in except a configured bootstrap peer or server. Everything else still works. |
| **Address index**                                                          | Socket to signed EndpointId record.                                                                                                                         | DHT results are bare sockets; you cannot tell which iroh endpoint is behind them, so content discovery stops at the DHT.      |
| **Gossip** (`iroh-gossip`, `id-peer-discovery-v1` topic, per-world topics) | Live presence and holder announcements inside a known swarm (`ANNOUNCE_INTERVAL` 30 s, `STALE_THRESHOLD` 120 s; `HolderAnnouncement` capped at 256 hashes). | No live holder updates; readers fall back to asking a known server's provider table.                                          |
| **Relay**                                                                  | Connectivity: carries QUIC traffic when direct paths fail. Knows nothing about content.                                                                     | Peers behind hard NATs cannot connect even after discovery succeeds.                                                          |

**Gossip without the DHT** works once you have one peer in the swarm:
`iroh-gossip` needs bootstrap EndpointIds to join a topic. The DHT is one way
to get that first peer; a configured server or an invite link are others. The
DHT does not replace relay: discovery tells you who to call, relay is one of
the ways the call gets through.

### 3.3 Chatter at thousands of servers

- **DHT announce cost per node** is proportional to what that node announces
  (K infohashes / 10 min), independent of how many other servers exist.
  Lookups are O(log N) hops in the DHT. With per-world announcements, K is
  the number of public worlds a node serves. This layer does not go
  combinatoric.
- **Gossip broadcast** on one shared topic is the combinatoric part. Every
  server announces every 30 s and every member receives every announcement,
  so each node handles about N / 30 messages per second, and the network as
  a whole carries O(N²) per interval. At N = 1,000 that is about 33 inbound
  announcements per second per node, each up to 256 hashes. That is the cap
  to name: **one global discovery topic is fine to the low thousands of
  servers and degrades past that.**
- **What reduces it:** shard by world (already the shape for world topics);
  keep the global topic for presence only, never holder lists; move
  cold-start discovery for public worlds to the DHT (this proposal), so
  readers do not need to sit on the global topic to find a world; raise the
  presence interval as N grows. The DHT is what lets the gossip layer stay
  sharded.

## 4. Announce and lookup flow for id's public worlds

1. A server operator opts a world in (section 5). The world must be public;
   membership-gated worlds can never opt in.
2. The server registers `infohash(W) = SHA-1(BLAKE3("id-world-dht-v1" || world_id))`
   with a `Publisher`. One infohash per world.
3. A reader with only a world id computes `infohash(W)`, runs
   `Resolver::resolve`, and gets EndpointIds of servers for W.
4. The reader dials one, joins W's gossip topic with it as bootstrap, and
   asks its provider table (#2260) for holders of the blob it wants.
5. The multi-provider fetch (#2261) and iroh-blobs verification do the rest.

Per-blob DHT announcements are out of scope. If a single public file ever
needs a direct "who holds this hash" lookup without a world, that is a
separate opt-in and should be its own issue.

## 5. Privacy model and per-world opt-in

- **What becomes public:** "an endpoint at IPv4 socket S serves public world
  W", readable by anyone who can guess or learn W's id; and in the address
  index, S's EndpointId. The blog's own warning applies: anyone who looks up
  the hash learns the IP.
- **What does not:** which blobs the server holds, who the world's members
  are, anything about private worlds.
- **Opt-in:** default off. A world opts in by a server-local setting, the
  same shape as `DhtPolicy` in `pkgs/id/crates/id-sync/src/dht.rs`. Unlike
  address lookup, content announcements can be scoped per world, because the
  publisher chooses each infohash; the existing `DhtPolicy::Endpoint(worlds)`
  set can drive which infohashes are registered, so opting in one world does
  not announce the others. (Address lookup remains endpoint-wide, as that
  module already documents.)
- **Opt-out:** remove the infohash from the `Publisher`; the announcement
  ages out of the DHT within one refresh window plus the DHT's own expiry,
  and the index record within 1 h once no infohash is registered.
- **Private worlds:** refuse to register them. The check belongs where the
  infohash is registered, not in config parsing, so a world that turns
  private stops being announced on the next pass.

## 6. Address-index deployment options

| Option                                                            | For                                                 | Against                                                                                                                                                |
| ----------------------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **n0's curated servers** (`n0_defaults`, Pkarr list, at most two) | Zero ops; same trust posture as using n0 relays.    | Depends on n0 keeping an experiment running; n0 sees reader and publisher IPs.                                                                         |
| **Run our own `udp-addr-index`**                                  | We control retention and limits; the binary exists. | Needs a long-lived host with inbound UDP; Cloudflare Workers cannot take inbound UDP, so this is a VM or home server, which is ops and possibly money. |
| **Rendezvous-discovered servers**                                 | No central list.                                    | Explicitly untrusted in the code; skip.                                                                                                                |

Start with n0's servers and make the server list configurable
(`AddrIndexBuilder::server`) so an operator can point at their own. Running
our own index is a later decision for Drew if n0's stop answering.

## 7. Maintenance risk

- The crates are 0.2.0, published two weeks before this write-up, from a repo
  n0 calls experimental. Expect breaking changes.
- Compatibility today: `iroh-base` ^1.1 and `n0-mainline` 0.8 both fit
  `pkgs/id`'s lock (iroh 1.5.0, and `n0-mainline` 0.8.0 is already present
  next to 0.7.2 via `iroh-mainline-address-lookup` 0.6).
- New transitive dependencies: `sha1_smol`, `simple-dns`, `z32`, `lru`,
  `async-stream`, `udp-addr-index-proto`. All small.
- **If the experiment stalls:** the parts we use are about 1,500 lines of
  client code plus a 300-line wire crate, dual-licensed MIT or Apache-2.0.
  Vendoring them is feasible. The per-world design also limits blast radius:
  turning the feature off loses only cold-start discovery for public worlds.
- IPv4 only. IPv6-only servers cannot announce.

## 8. Recommendation: adapt

Adopt the experiment's client as is, but change what gets announced:

- **Keep:** `Publisher`, `Resolver`, `AddrIndex`, the signed slot-bound
  record, n0's index server list.
- **Change:** one infohash per opted-in public world, not per blob; scope by
  the existing world opt-in set; refuse private worlds.
- **Constrain:** behind the `dht` Cargo feature; off by default; share the
  Mainline node with the existing address lookup where the APIs allow,
  otherwise run a second client-mode node and note the cost.
- **Skip:** per-blob announcements, running our own index server, and the
  untrusted rendezvous server source.

The in-network channels from #2260 stay the primary path. This adds the one
thing they cannot do: let a reader who knows only a public world's id find a
first server for it.

## 9. Follow-on

Exactly one implementation issue is filed for this recommendation: #18519,
added as a sub-issue of #2263. Scope: per-world Mainline announce and resolve behind `dht`,
default off, public worlds only, with a testnet integration test using the
existing `tests/dht_testnet.rs` machinery.
