# Portable ID graph collections

A collection is a private directory for one reader. Add a document under two labels, attach a note explaining the relationship, then carry the links to a second device. Both labels point to the same BLAKE3 content ID. The receiving device chooses where to keep the bytes.

The [native CLI](#native-graph-in-the-main-id-binary) needs only the ID binary. The Python companion uses Python 3.11+, SQLite and two optional packages for this tool only. From `pkgs/id/scripts/graph`, use a virtual environment with `python3 -m pip install -r requirements.txt`. Use a new private directory per sharing scope. New collections and exported files are owner-only on POSIX. Existing directories keep their permissions. **Only include material approved for export together.** Reference packs include file names, source labels, sizes, hashes, links, annotation text and property values. Avoid credentials or private paths in these fields. A recipient can keep and redistribute a copy. There is no encryption, sender authentication or remote revocation in the pack format.

## Native graph in the main ID binary

`id graph` is part of the regular Rust binary. It has no Python runtime dependency. Use a trusted build of the project binary, since many systems have an unrelated command named `id`. Choose a private collection directory explicitly. The local host and this directory's Python tools use the same SQLite descriptors, content bucket and v1/v2 packs. Do not run concurrent maintenance on a collection. Separate from `--store` portable SQLite collections, `id graph query-ir` executes `GraphQueryIR` or `GraphJoinIR` JSON specs directly against a persistent `redb` `GraphIndex` (`--index <PATH>`, optional `--query <PATH>` or stdin, `--allow-graph <HEX64>` / `--allow-all-graphs`, `--policy-epoch`, `--limit`, `--cursor`, `--sort-by`, `--sort-dir asc|desc`, `--max-intermediate-rows`, `--max-steps`, and `--low-disclosure`).

### One proposal, two hosts

Any app can send the following JSON on stdin. Save it as `proposal.json`. A reference like `$0` means the result of an earlier operation in this batch, numbered from zero.

```json
{
  "operations": [
    { "op": "document", "label": "Notebook", "format": "text", "text": "The orchard ledger" },
    { "op": "document", "label": "Observation", "format": "text", "text": "Spring grafts" },
    { "op": "link", "from": "$0", "relation": "cites", "to": "$1" },
    { "op": "property", "subject": "$2", "key": "confidence", "value": 95 }
  ]
}
```

```sh
id graph eval < proposal.json
id graph --store laptop apply < proposal.json
id graph --store laptop snapshot
pattern='MATCH (a)-[e:cites]->(b) WHERE e.confidence=95 RETURN e'
id graph --store laptop match "$pattern"
id graph --store laptop share --match "$pattern" --key confidence
```

- **Pure evaluation.** `eval` accepts an optional `objects` map from a snapshot, `operations` and an optional structured `query`. It returns the updated descriptor map, ordered result IDs and any requested rows. There are no file reads for payloads, database writes, network calls or content lookups. The output describes documents by hash. Keep the original proposal if you want to store the bytes.
- **Explicit effects.** `apply` accepts only the operations envelope. The host checks all references and sizes and commits a batch atomically in SQLite. The result contains the same ordered IDs. Replaying an accepted batch coalesces identical objects. The host controls storage and may choose `--inline 0` to keep nonempty files in the bucket.
- **Inputs.** Use `document` for up to 1 MiB of UTF-8 text or JSON per document. JSON is checked and its exact bytes are retained. Use `ref` with `hash`, `size`, `label`, `format` and optional `sources` to describe existing content. A link can carry `note` and `undirected`. A property accepts a JSON string, safe integer or boolean. Supply existing descriptor IDs or earlier results for endpoints and subjects. Plans allow 1,024 operations and CLI JSON input is capped at 8 MiB. Use `add` for a larger local file.
- **Permissions.** Each store is one scope. Pass only an authorized snapshot to a pure app. A proposal has no field for a destination, a command to execute or an access grant. Trusted hosts must authorize proposals before applying them. A descriptor ID does not authenticate a claim. Signed records, live subscriptions, revocation and the `id nav` typed graph retain their existing access rules.

### Named nodes, links and cycles

Use a stable namespace and name to create the same node independently on multiple devices. A node is a portable JSON document. Its descriptor remains a file for older readers and existing graph packs. The native evaluator recognizes `nodeNamespace` and `nodeName` by recomputing the descriptor, even on a replica with no source bytes. Namespace strings are application data. Use signed name bindings to establish ownership.

This example creates a two-person cycle, properties on both a person and a link, and two links that describe each other’s subject. Save it as `team.json`. The numbers in `$0`, `$1` and later references are zero-based positions of earlier operations.

```json
{
  "operations": [
    { "op": "node", "namespace": "team", "name": "Ada" },
    { "op": "node", "namespace": "team", "name": "Bo" },
    { "op": "link", "from": "$0", "relation": "reviews", "to": "$1" },
    { "op": "link", "from": "$1", "relation": "reviews", "to": "$0" },
    { "op": "property", "subject": "$0", "key": "threshold", "value": 75 },
    { "op": "property", "subject": "$2", "key": "score", "value": 90 },
    { "op": "property", "subject": "$3", "key": "score", "value": 60 },
    { "op": "link", "from": "$2", "relation": "responds", "to": "$3" },
    { "op": "link", "from": "$3", "relation": "responds", "to": "$2" }
  ]
}
```

```sh
id graph eval < team.json
id graph --store team apply < team.json
ada=$(id graph --store team node team Ada)
id graph --store team match "MATCH (n) WHERE n.nodeNamespace='team' RETURN n.nodeName AS person ORDER BY person"
id graph --store team match 'MATCH (a)-[e:reviews]->(b)-[f:reviews]->(a) WHERE e.score >= a.threshold RETURN a.label AS reviewer, b.label AS subject, e.score AS score'
id graph --store team match 'MATCH (e)-[x:responds]->(f)-[y:responds]->(e), (a)-[e:reviews]->(b) RETURN a.label AS reviewer, e.score AS score, f.score AS reply ORDER BY score DESC'
id graph --store team path "$ada" "$ada" --relation reviews
```

The first filtered cycle returns Ada, Bo and 90. The last MATCH follows a cycle between two review links, then uses the same variable `e` as a traversed edge. A self-loop is `MATCH (a)-[e:reviews]->(a) RETURN e`. Each link can be traversed once per trail. Its ID can also be bound as an endpoint or the subject of an assertion. Use a shared undirected link for a single symmetric fact or two directed links when each direction needs its own score, evidence or provenance.

A property is an immutable descriptor with its own ID, so an assertion can have annotations and links too. Add as many separate facts as your application needs within the batch and query budgets. Adding a fact preserves all prior IDs. Distinct assertions about a key coexist. Write a new relationship between existing objects to close a cycle. Embedding two descriptors' final hashes inside each other would require circular hash definitions and is unsupported.

### Property queries and summaries

A standalone `MATCH (n)` scans every descriptor, including isolated documents, links and property assertions. Use `n.kind` to filter `file`, `link` or `property`. Structural fields such as `id`, `label`, `relation`, `from`, `to`, `subject`, `key`, `value`, `nodeNamespace` and `nodeName` take precedence over user assertions. Prefix a colliding property key with `prop:` inside backticks, for example `` n.`prop:label` ``. Repeated values project as a sorted unique list, one value as a scalar and missing fields as JSON null.

```sh
id graph --store team match 'MATCH (a)-[e:reviews]->(b) RETURN e.relation AS topic, COUNT(*) AS reviews, AVG(e.score) AS mean, MAX(e.score) AS highest ORDER BY mean DESC LIMIT 10'
id graph --store team match "MATCH (a)-[e:reviews]->(b) WHERE (a.label STARTS WITH 'A' OR e.score IN [50,60]) AND NOT e.score IS NULL RETURN DISTINCT a.label AS person ORDER BY person SKIP 1 LIMIT 5"
id graph --store team match "MATCH (p) WHERE p.kind='property' AND p.key='score' RETURN p.subject AS edge, p.value AS score ORDER BY score DESC"
```

- Predicates accept field-to-field comparisons, strings, safe integers and booleans. Use `=`, `!=`, `<>`, `<`, `<=`, `>`, `>=`, `IN`, `CONTAINS`, `STARTS WITH`, `ENDS WITH`, `IS NULL` or `IS NOT NULL`. Parentheses override the usual precedence of NOT, AND and OR. A comparison succeeds if any present pair of values matches. For multi-valued tags use `NOT (n.tag='draft')` to exclude every object with a draft tag. A plain inequality can also match a second, different tag.
- Plain projected fields become grouping keys alongside aggregates. `COUNT(*)` counts bindings. `COUNT(field)` counts present values. `SUM` and `AVG` take safe integers. `MIN`, `MAX` and `COLLECT` operate on present values. Return aliases make stable JSON keys. Order by projected names or aliases using ASC or DESC. Missing values sort last. Grouping, DISTINCT and ordering precede SKIP and LIMIT.
- An app can include a MATCH string in `pattern` instead of a structured `query` when calling `graph eval`. The Rust function `id_core::portable_graph::syntax::parse` returns the structured form. Pure evaluation uses only the supplied snapshot and operations. `graph match` and `graph query` can read a local union with `--also`.
- Sharing and Iroh federation require link patterns returning bare IDs. Local property projections and scans cannot become export roots. Remote predicates can compare fields in a whole pattern. Split mode keeps OR and NOT clauses together and rejects a comparison when its variables never occur in the same fragment. Use a whole query in that case. Property views and aggregates run on local collections, including explicitly replicated ones.
- This is a bounded read-only MATCH dialect. It accepts statements up to 16 KiB, up to six connected hops, up to 32 view columns and a final limit of 1–1,000 rows. The default is 100. Sorting and aggregation require all candidate rows, so an over-budget query fails instead of returning a partial aggregate. Use an ID binding or exact relation to narrow broad queries.

### Shortest paths of unknown length

`id graph --store team path FROM TO` returns ordered `nodes`, `edges` and `length`, or null if there is no path within the bound. Give the same ID twice to find its shortest non-empty cycle. Retracing a single shared edge does not form a cycle. Use `--relation` up to sixteen times, `--direction out|in|either|undirected`, `--also` for authorized local collections and `--max-hops` from 1 to 64 (default 16). The search uses breadth-first traversal and resolves ties by edge ID. Only explicit links are traversed. Every endpoint may itself be a link or an assertion.

The native store reads adjacency through endpoint indexes, with a 100,000-edge visit budget and a 64 MiB read budget. A budget error is distinct from no path. For pure evaluation, add `"path":{"from":"$0","to":"$0","relations":["reviews"]}` alongside the operations in the example. The result is in `path`. Use one of `path`, `pattern` or `query` per request. The same API is available from Rust through `PathQuery::search`, `GraphStore::path` and `GraphStore::path_union`.

Run `python3 scripts/graph/verify_expressions.py "$CARGO_TARGET_DIR/debug/id"` in Fleet from `pkgs/id` to check pure and native evaluation, link cycles, property queries, grouped pages and sharing boundaries.

### Queries and app interfaces

The original ID-returning form remains available with all four directions. A bare variable becomes a key in the JSON result, such as `{"e":"content/raw-blake3-256.…"}`. Use `show ID` for structural fields and assertions. The equivalent app query below can be passed to `id graph --store laptop query` on stdin or used in `eval` as the value of `query`.

```json
{
  "match": [{ "from": "a", "edge": "e", "to": "b", "relation": "cites", "direction": "out" }],
  "where": [{ "var": "e", "key": "confidence", "value": 95 }],
  "return": ["e"],
  "limit": 100
}
```

Use `bind` to map variables to known IDs. The native store traverses a single frontier across authorized local collections. With a bound ID and all relation names specified, it seeks the ID and each (endpoint, relation) pair, including links whose endpoints are other links. A wildcard broadens this neighborhood to all incident relations. Assertions can live in a third collection. Unbound exact relations use the SQLite relation index and load only candidate links, dependencies and relevant assertions. A single unfiltered exact hop can stop at its limit in ID order. Unbound wildcard queries still load a validated snapshot. Full snapshots allow up to 100,000 descriptors and 64 MiB of descriptor bytes. The traversal work budget also limits high-degree neighborhoods. Structured directions are `out`, `in`, `either` and `undirected`. Keep the same link ID out of a trail's later hops.

| Caller              | Entry point                                                                                                                                                                                                                           |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Pure Rust           | `id_core::portable_graph` provides descriptor constructors, `plan::evaluate`, `syntax::parse`, `query::query` and `query::select`                                                                                                     |
| Native Rust host    | `id::graph::GraphStore` opens one scope and exposes apply, query, selection, file and pack operations                                                                                                                                 |
| Pure Roc            | [Graph.plan](../../packages/id-graph/README.md) emits proposals, including [Core Graph](../../apps/core-graph/README.md) public parent links                                                                                          |
| Local app or script | JSON on stdin to `id graph eval`, `apply` or `query` (or `id graph query-ir --index <PATH>` against a persistent `redb` `GraphIndex`). [Atlas Notes](../../apps/atlas-notes/README.md) can save an authorized revision via `graph N`. |
| Other ID hosts      | Transport proposals and authorized snapshots through your existing host boundary. No guest receives an automatic filesystem or subprocess grant.                                                                                      |

### Query across collections

A local union can follow a path from one store into another. Use it only for collections you are authorized to correlate. The additional stores open read-only. No IDs or source bytes are copied. Up to eight stores can participate, including the primary store.

```sh
pattern='MATCH (o)-[r:owns]->(a), (a)-[e:likes]->(b) RETURN o,b'
id graph --store laptop match "$pattern" --also archive --also notes
id graph --store laptop query --also archive < query.json
```

Edges join on the **descriptor ID** of their shared endpoint. Two labels for the same file hash can identify different descriptors. A third store can contribute assertions used in `WHERE`. The Rust equivalent is `GraphStore::query_union(&[&first, &second], &request)`.

### Query through trusted peers

A phone can ask a neighbor to forward a query to an archive. The phone needs the neighbor's ticket and the public keys of both systems. The archive can return signed rows through the neighbor or directly to the phone. Paths are fixed by the origin. A responder cannot append other peers. The requester also searches its selected local store.

Run the following example with separate ID data directories on each device. Replace `PHONE`, `NEIGHBOR` and `ARCHIVE` in the JSON files with the corresponding lowercase 64-character public keys from `id id`, verified independently. Use absolute paths when passing `--data-dir`. Ticket paths inside policies are relative to the policy file. Use a new ticket file each time a host starts and pass it privately to the previous hop. A ticket supplies addresses and must match the configured key.

**1. On the archive**, select a collection approved for the listed readers. Save this as `archive.json`.

```json
{
  "callers": ["NEIGHBOR"],
  "origins": ["PHONE"],
  "relations": ["likes"],
  "max_return": "content",
  "allow_direct": true
}
```

```sh
id graph --store published query-host --policy archive.json --ticket archive.ticket
```

**2. On the neighbor**, save this as `neighbor.json` next to the received `archive.ticket`. A forwarding host serves no local rows by default. Only set `"serve":true` if the same callers and origins are approved to read its selected store.

```json
{
  "callers": ["PHONE"],
  "origins": ["PHONE"],
  "forward": true,
  "peers": { "ARCHIVE": "archive.ticket" },
  "relations": ["likes"],
  "max_return": "content",
  "allow_direct": true
}
```

```sh
id graph --store transit query-host --policy neighbor.json --ticket neighbor.ticket
```

**3. On the phone**, save this as `routes.json` next to `neighbor.ticket`. Configure separate routes for additional destinations. For a one-hop query use just the destination in `path` and install its ticket locally.

```json
{
  "peers": { "NEIGHBOR": "neighbor.ticket" },
  "min_trust": 70,
  "allow_direct": true,
  "routes": [{ "path": ["NEIGHBOR", "ARCHIVE"], "trust": 90, "relations": ["likes"], "objects": 500000 }]
}
```

```sh
likes='MATCH (a)-[e:likes]->(b) RETURN e'
id graph --store laptop federate --policy routes.json --match "$likes" --explain
id graph --store laptop federate --policy routes.json --match "$likes"
id graph --store laptop federate --policy routes.json --match "$likes" --direct
id graph --store laptop federate --policy routes.json --match "$pattern" --split
id graph --store laptop federate --policy routes.json --match "$likes" --replicate refs
id graph --store laptop federate --policy routes.json --match "$likes" --replicate content
```

Omit `--match` to pass a structured query on stdin. Each hop requires an exact relation. The default evaluates the whole query separately per collection and combines distinct projections in deterministic order. `--split` compiles single-hop queries. In this example the phone must supply the `owns` edge, while the archive receives only the `likes` fragment. Other routes can supply either or both. The origin joins all shared variables, including link IDs, and disallows reusing a link within a trail. Each participant evaluates the predicates on its own fragment. An assertion on a shared variable must be available on each participating store where it is tested. A local union can resolve more such joins.

**What the operator controls**

- `--explain` shows eligible routes, fragments and local history without dialing. Each path needs a trust score from 1 to 100 and advertised relation coverage. A whole query needs all of its relations. Split routing gives priority to coverage of missing fragments, then redundant paths. Within comparable coverage the score uses configured trust, observed reliability, hit rate, a capped logarithmic object count bonus and a hop penalty. A hit means at least one verified nonempty set, which need not survive the final join. Estimates start with one success and one failure. Counters in the local SQLite store are scoped to origin, path and relation set. History never overrides the trust floor.
- Hosts require both the transport caller and signed origin. The caller must be the preceding key in the signed path. For longer paths, each host must list all earlier relays preceding its immediate caller in `transit`. For example, in a phone, A, B, archive path, the archive lists B in `callers` and A in `transit`. Only enabled forwarders can dial a next hop listed in their local `peers`. Query grants are independent of group membership, signed names and one-shot file transfer grants.
- Trust all participating systems with query constants, predicates and any intermediates they see. Chained replies expose results and packs to the relays. `--direct` requires `allow_direct` at every hop and a reachable phone. It exposes the callback address in the signed plan. The archive sends its answer to the origin's authenticated key and acknowledges delivery through the relays. A single-hop response already goes directly to the phone. Public Iroh discovery and N0 relays require explicit `--relay` on the devices that use them.
- The default `max_return` is `ids`. `refs` also permits projected descriptors and their dependencies. `content` additionally permits source bytes. All hops must permit the requested level. Keep a separate store per disclosure scope. Relation checks restrict traversal and the archive rejects packs containing other link relations, but queries can still test properties, and packs include descriptor metadata. The recipient validates the signature, request, IDs, projection, exact dependency closure, projected link relations and known endpoints, and any content hashes. Each verified pack imports independently **before** global deduplication and the final limit. To constrain replication to one peer use a policy with one route. Split queries return intermediate IDs only.
- The response includes `rows`, `local_counts`, `local_errors`, `sources`, `skipped` and `partial`. A timeout, refused route, validation failure, skipped eligible path or reached per-source limit can make it partial. Empty rows with a failed route do not establish absence. Signatures identify the answering key and bind its answer to this request. They do not establish honest execution, completeness, or that all relays participated. Use synchronized clocks. Duplicate request tracking lasts for this host process.

**Resource limits** include 32 configured routes, eight hops per route, four selected routes by default (`--fanout` from 1 through 8), a 30-second network budget (`--timeout` up to 120), 128 KiB requests, 8 MiB responses and a 2 MiB pack per response. Chained requests run concurrently at the origin. Direct requests divide the remaining budget sequentially. Each host processes one connection at a time, with 32 attempts (`--requests` from 1 through 4,096) and a 300-second lifetime (`--timeout` from 1 through 86,400) by default. Single-hop fragments return at most 1,000 rows each. The local join has a 100,000-step work budget. Narrow large searches with ID bindings or exact predicates. Use `graph offer` and `fetch` for larger transfers.

Run `python3 scripts/graph/verify_federation.py "$CARGO_TARGET_DIR/debug/id"` from `pkgs/id` in Fleet to exercise local unions, separate Iroh identities, trust and routing decisions, both return paths through up to seven relays, split joins and both replication modes.

For a size check, run `python3 scripts/graph/measure_lookup.py "$CARGO_TARGET_DIR/debug/id" --edges 1000000` in the same environment with the companion dependencies. This creates a temporary indexed collection and checks the first ID in a dense and a rare relation against independently computed IDs. It reports seven-run median elapsed times per query including process startup. It measures single-hop reads on a warm filesystem, without network or replication costs.

### Rust app example

Use the typed plan directly when the app and host share a Rust process. The app can preview an authorized snapshot and return its plan to the host. An app running elsewhere can serialize the same plan with Serde.

```rust
use id_core::portable_graph::{Objects, plan::{Operation, Plan}};

let proposal = Plan {
    operations: vec![Operation::Document {
        label: "Notebook".into(),
        text: "The orchard ledger".into(),
        format: "text".into(),
    }],
};
let (objects, ids) = proposal.preview(Objects::new())?;
assert!(objects.contains_key(&ids[0]));
```

For persistence, call `store.apply(&proposal)?` on an authorized mutable `id::graph::GraphStore`. The store validates the plan against its own current contents. Previewing a plan creates no permission to write.

### Share and repair from the native CLI

Review the preview above, then set `pin` to its reference pin. Send the reference pack to the other device. Keep the receiving device's original request file for checking the reply.

```sh
id graph --store laptop share --match "$pattern" --key confidence --expect-pin "$pin" --pack selected.idpack
id graph --store phone unpack selected.idpack --expect-pin "$pin"
id graph --store phone missing --pack selected.idpack > request.json
id graph --store laptop share --match "$pattern" --key confidence --pack reply.idpack --full --requested request.json
id graph --store phone --inline 0 unpack reply.idpack --requested request.json
```

Use `share --root ID` repeatedly for explicit roots, `--aliases` for same-hash file descriptors and `--properties` for all nested annotations. For one-step transfers use `--pack PATH --full` and omit `--requested`. `add`, `ref`, `link`, `property`, `hydrate` and `get` use the same argument order as the companion. Transfer a pack using the existing ID file transport or another channel you trust.

The companion below also supports arbitrary property projections, Atlas ranking, SPARQL, Neo4j and TigerGraph exports, signed names and S3 publication. Those options remain separate from the native CLI. On Fleet, run `python3 scripts/graph/verify_native.py "${CARGO_TARGET_DIR:-target}/debug/id"` from `pkgs/id` with the companion dependencies to compare the two implementations. Add `--core-graph apps/core-graph/stdio/core-graph-stdio` to exercise a compiled Roc app through both native paths.

### Transfer a named selection directly to a peer

Use the project binary on each device. Each device has its own identity directory and a private graph store. The examples use absolute paths because `--data-dir` changes the working directory. Only run `id` from a trusted build. If the shell has a system command of the same name, use the full binary path.

**1. Exchange public device IDs.** On each device, run the following from a private working directory. Use the normal node ID for both ends. Set `sender` and `reader` to the corresponding 64-character public IDs, checked through a trusted channel.

```sh
base="$PWD"
id_device() { id --data-dir "$base/device" "$@"; }
id_collection() { id_device graph --store "$base/collection" "$@"; }
id_device id
```

**2. Name and preview the selection on the sender.** A name can point to a document, link or annotation. Check the preview for everything that will leave the collection, including labels, signed claims and linked objects. Copy the reported `pin` to the shell variable `pin`.

```sh
item=$(id_collection add "$base/chat.json" --format json)
id_collection bind apps/chat "$item"
id_collection names --owner "$sender" --prefix apps
id_collection share --owner "$sender" --prefix apps
```

**3. Start an offer.** This writes a new ticket file and waits for one connection. Give the ticket to the reader through a trusted channel. It contains the sender's addresses, public ID and selection pin. Keep the sender running. Use a new ticket path for every offer.

```sh
id_collection offer --owner "$sender" --prefix apps --expect-pin "$pin" \
  --peer "$reader" --ticket "$base/invite.json" --content
```

**4. On the reader**, save the ticket in the working directory, then fetch. The reader can store bytes separately even when the sender embeds them.

```sh
id_device graph --store "$base/collection" --inline 0 fetch "$base/invite.json" \
  --from "$sender" --content
id_collection resolve apps/chat --owner "$reader" --owner "$sender"
```

Omit `--content` on both ends to copy just the graph. Repeat with a fresh ticket and `--content` to hydrate it. If the sender allows source transfer, the reader can still choose references only. A reference-only sender rejects a request for source data. Both ends report the reference pin, descriptor count and source bytes sent. A warm sync resends the reference inventory and rechecks the reader's cache, with one payload per distinct missing or damaged hash. The sender learns which selected hashes the reader requests. A failed transfer may need a fresh offer. A lost final receipt can leave a successful receiver commit. Retrying is safe.

| Choice                           | Effect                                                                                                                                                                       |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--root ID` or `--match PATTERN` | Use the ordinary graph selection rules for an offer. Check the inventory with `share` first.                                                                                 |
| `--owner KEY --name apps/chat`   | Only that exact name's current heads and their dependencies.                                                                                                                 |
| `--owner KEY --prefix apps`      | Use ID's Willow area model. Whole components match, so `apps2` is excluded. Add `--since` and `--before` for inclusive start and exclusive end in signed Unix seconds.       |
| `--group HASH --events DIR`      | Allow a direct reader or higher role in the sender's signed p2panda group. Use alongside `--peer` to require both checks, or in place of it to accept one qualifying member. |
| `--relay`                        | Opt in on both ends to the N0 relay and public discovery. The default uses direct Iroh connections.                                                                          |
| `--timeout SECONDS`              | Exchange timeout, default 120 seconds.                                                                                                                                       |
| `--max-bytes BYTES`              | Receiver budget for requested bytes, default 64 MiB, subject to the 4 GiB pack limit.                                                                                        |

Names select signed assertions and their dependency closure. The area describes the names. Dependencies can contain data outside that area. Review the preview and pin it. Namespace selection rejects extra alias and property expansion. Shares via file and peer use the same selection logic. The peer protocol uses Iroh with ALPN `/id-graph/1`. This is an ID snapshot exchange, with no background replication or Willow wire service.

Group mode requires an existing signed event database directory under the sender's control, available for exclusive open. Use the hash of the signed group creation event. Local `groups.jsonl` and peer-supplied membership files cannot provide this evidence. The current local fold must include a direct role of at least Read. Pull-only, unknown, removed and locally blocked keys are denied. Nested members and delegated devices have no implicit grant. Group checks run before sending descriptors and again before sending requested payloads. Keep membership events current. Offline removals take effect after ingestion, and previously distributed copies remain usable.

### Resolve concurrent changes

`bind` signs with the local node identity and advances the greatest known generation for the exact owner and path. Each binding is a property descriptor with an independently verifiable signature. It survives ordinary graph packs even if the source bytes are missing. The property ID names the assertion, while `target` names the object.

Replicas merge by union. A higher signed generation supersedes older generations. If two offline devices using the same identity write different answers at the same generation, `resolve` reports `conflict` with both heads in ID order. To reconcile, review all heads and sign a new generation by passing each head's assertion ID once.

```sh
id_collection resolve apps/chat --owner "$sender"
id_collection bind apps/chat "$chosen_target" --replace "$first_head" --replace "$second_head"
```

With repeated `--owner`, only a missing path advances to the next owner. A conflict or an unavailable payload never selects a fallback. The resolver trusts only specified owners. It has no way to detect a withheld newer generation. Signed times filter current heads after resolution and never break ties. Exact names use a SQLite property-key index. Area listing uses an owner/path index. The first writable open creates it for existing collections. Budget time and disk for that build. Unpaged reads stop with an error above 16,384 candidates.

### Page a large signed namespace

```sh
id_collection names --owner "$sender" --prefix apps --limit 32
id_collection names --owner "$sender" --prefix apps --limit 32 --after apps/chat
```

With `--limit` the response is `{"bindings":[...],"next":"apps/chat"}`. Set `--after` to the exact non-null `next` path and keep the owner, prefix and time window fixed. Omit `--prefix` for the entire owner. Paths use binary order. A page can contain 1–1,000 distinct verified paths before time filtering. Concurrent winning claims stay together. Continue until `next` is null even when a filtered page is empty. Each page reads the current store, so a concurrent insertion before the cursor needs a fresh listing. A single path with too many revisions still hits the candidate limit. The index narrows the search and every accepted claim still requires descriptor and signature verification.

To reproduce the key lookup measurement on a remote runner, run `python3 scripts/graph/measure_namespace.py --keys 100000000` from `pkgs/id`. This checks real descriptor query plans on 1,004 rows, then populates one compact 100-million-key SQLite directory across 100 owners. On [the reference run](https://github.com/dezren39/fleet/actions/runs/49050319415) medians were 9.59 µs for an exact key, 16.37 µs for 32 resumed keys, and 230.05 µs for a 1,000-key prefix. Those are warm SQL timings with short synthetic keys. Signature checks, CLI startup, full graphs and transport costs are excluded.

Pure Rust callers can use `id_core::portable_graph::names::{issue, verify, heads}`. Native hosts have `GraphStore::{bind_name, names, resolve}`. The [signed policy](#publish-signed-answers) format below remains a separate option for pinned, expiring policies with handlers. Neither format changes device routing automatically.

Run `python3 scripts/graph/verify_peer.py "${CARGO_TARGET_DIR:-target}/debug/id"` from `pkgs/id` on Fleet to exercise direct transfers with temporary identities.

## Move a collection

Run these examples in a new directory with `graph.py` and its sibling modules available. The commands use two local directories to stand in for devices.

```sh
printf '%s' '{"title":"Orchard","tags":["spring","fruit"]}' > note.json
a=$(python3 graph.py --store laptop add note.json --format json --source 'peer-A:notes')
b=$(python3 graph.py --store laptop add note.json --format json --label copy --source 'peer-B:archive')
python3 graph.py --store laptop link "$b" copy-of "$a" --note 'Second copy for the library'
python3 graph.py --store laptop pack refs.idpack
python3 graph.py --store phone unpack refs.idpack
python3 graph.py --store phone list
python3 graph.py --store phone missing > wanted.json
python3 graph.py --store laptop pack delta.idpack --requested wanted.json --full
python3 graph.py --store phone --inline 0 unpack delta.idpack
python3 graph.py --store phone get "$a" recovered.json
```

Transfer packs and requests with your approved file transport. With a configured ID peer, the pack is an ordinary file for `id put <node_id> refs.idpack` and `id get refs.idpack` on the receiving end. Review requests before fulfilling them. The sender includes **all** file descriptors and source hints for each requested hash in that collection. Hashes can disclose what someone has or wants.

- For one transfer use `pack everything.idpack --full`. Without `--full`, the pack has zero source bytes. Use `--hash content/raw-blake3-256.<hex>` to select all file descriptors for one hash. Hash-filtered packs omit links. To carry particular links and annotations, [share selected IDs or paths](#share-selected-ids-or-paths).
- For an existing hash use `ref HASH LABEL --size BYTES --source LOCATOR`. Repeat `--source` for alternatives. Locators are inert. Supply an independently obtained file with `hydrate HASH PATH`. This fills every local reference after checking byte length and hash.
- `list` shows current placement. `missing` reads and verifies each unique payload and requests absent or damaged bytes once. Reimporting a reference pack preserves already cached content. A full import stages bytes on disk and checks the complete stream before publishing database rows.
- The default inline threshold is 4096 bytes. Larger files use a local bucket at `blobs/<digest>`. The threshold applies on write. Zero still permits an empty blob inline. Repacking the same collection on another device preserves IDs. An abandoned bucket file after interruption or a change to inline placement can consume space until removed. Keep the directory private and avoid concurrent maintenance.

## Exchange through a directory or a private bucket

Use `publish` and `pull` to move a snapshot through a shared POSIX directory or an S3-compatible bucket. A pin is the raw content ID of the canonical **reference pack**. Pass it to a recipient through a trusted channel. It verifies the metadata received but grants no access and proves no publisher identity.

```sh
# On the sender, choose a directory visible to both devices.
pin=$(python3 graph.py --store laptop publish /mnt/shared/field-notes --full)
printf '%s\n' "$pin"

# On the other device, use the printed value for $pin.
python3 graph.py --store phone pull /mnt/shared/field-notes "$pin"
python3 graph.py --store phone list
python3 graph.py --store phone --inline 0 pull /mnt/shared/field-notes "$pin" --full
```

Omit `--full` on the sender to publish metadata only. Publish again with `--full` to supply bytes for the same pin if the collection has not changed. The recipient can repeat a full pull to repair damage. It checks the local cache first and requests each missing or corrupt payload once. Every incoming byte is staged and checked before the database merge. New descriptors require a new pin. Pulling merges into the local collection and never deletes local objects.

For [Cloudflare R2](https://developers.cloudflare.com/r2/examples/aws/boto3/), install `requirements-s3.txt` in place of `requirements.txt`. Use an already configured boto3 profile for the intended account, region `auto`, and your own trusted HTTPS S3 endpoint. Never take endpoint settings from an untrusted sender.

```sh
pin=$(python3 graph.py --store laptop publish s3://my-bucket/field-notes --endpoint "$R2_ENDPOINT" --full)
python3 graph.py --store phone pull s3://my-bucket/field-notes "$pin" --endpoint "$R2_ENDPOINT" --full
```

Use a separate private bucket or access-controlled prefix per sharing scope. Readers need object reads and publishers need writes. Neither operation lists the bucket. The transport stores `pack-<pin digest>` and, for complete snapshots, one `blob-<pin digest>-<content digest>` per distinct payload. Different pins may therefore store identical bytes separately. Uploading references cannot revoke earlier access to bytes. Interrupted uploads can leave unused blobs. The CLI never provisions storage or removes remote objects.

## Read Launchpad from a terminal or a platform host

From this directory, a stdio, SSH or other host can request one JSON page when the user opens a public room. Use `chat` for IRC, `forum` for phpBB and `connections` for shared collections. Pass the page's non-null `next` value as `--before` for older results. The endpoint sees each query. This reader never publishes, imports automatically or resolves source hints.

```sh
python3 public_graph.py feed recent --limit 20
python3 public_graph.py feed room --room maps --before 400
python3 public_graph.py feed forum --after 300
python3 public_graph.py room chat
python3 public_graph.py room forum --before 100
python3 public_graph.py room forum --topics
python3 public_graph.py room forum --thread "$topic_id"
python3 public_graph.py room chat --after 100
python3 public_graph.py get "$object_id"
python3 public_graph.py blob "$object_id" message.txt
python3 public_graph.py room connections
python3 public_graph.py pack "$pin" refs.idpack
python3 public_graph.py pack "$pin" full.idpack --full
python3 graph.py --store public-copy --inline 0 unpack full.idpack
```

A `feed` page returns public previews for `recent`, `chat`, `forum`, `links`, `connections` or `room --room NAME`. A preview is a server claim. Verify content via the descriptor or a trusted pack pin. Continue with the returned cursor, including on empty pages spanning sparse archives. The terminal client never sends Launchpad account cookies.

For a discussion, take a top-level post's `id` as `topic_id`. The thread page contains the original message in `parent` and direct replies in `items`. Follow a reply's own ID to see the next level. Use `--after` with the largest `seq` already received for the same view to read newer posts in ascending order. Use the same filters and the page's non-null `next` as `--after` to continue forward. A cursor excludes the item it names.

Use a file descriptor's `id` for `blob`, including when a message omits inline text. A collection card's `id` is its pack pin. Check that pin through a trusted channel before relying on the contents. Both pack modes verify the canonical reference digest. Full downloads also verify every payload. The reader refuses to replace files and limits each response to 16 MiB. Discovery cards, actor names, times and room membership are server claims. Render all returned text as data.

The default API is [Launchpad](https://id-launchpad.developing-today.workers.dev/try/graph/api?room=chat). Pass `--endpoint https://your-host.example/try/graph/api` before the command or set `ID_GRAPH_ENDPOINT` to use another trusted HTTPS server. A host with an explicit destination must use its native transport. Forward `--peer`, `--iroh` or `--dns` (or set `ID_PEER`, `ID_IROH_ID` or `ID_DNS`) to prevent HTTP lookup even if the destination is empty. The reader rejects redirects and never retries a failed request against another server.

## Use the browser editor

Open [Connections](https://id-explorer.developing-today.workers.dev/try/graph/) in Explorer. Merge a reference or complete `.idpack`, add notes and links, then export a new pack. For selective transfer, send **Download missing list** to the CLI user, who can review it and run `pack delta.idpack --requested wanted.json --full`. Merge the result in the same tab. Browser imports check the pack structure and BLAKE3 IDs. Use the native verifier for signatures. The browser accepts up to 1,000 descriptors and 16 MiB total. Export your work before closing the tab. The editor never connects to your S3 account.

## What is a node?

Every descriptor has an ID derived from its canonical bytes. **Any descriptor can play the role of a vertex** in a relationship. A link has a second role as an edge, addressed by that same ID. You can point from a link to a link, attach evidence to that connection, then annotate the evidence. Create endpoints first. Immutable hash references cannot directly encode cycles of still-uncreated descriptors, but directed cycles between existing vertices and self-links work.

| Kind                   | Structural fields besides `id` and `kind`               | Example                                                        |
| ---------------------- | ------------------------------------------------------- | -------------------------------------------------------------- |
| File, including a note | `label`, `format`, `hash`, `size`, `sources`            | Two labels can describe the same bytes. Placement stays local. |
| Link                   | `from`, `relation`, `to`, `note`, optional `undirected` | A directed citation, or a single symmetric connection.         |
| Property assertion     | `subject`, `key`, `value`                               | An integer confidence rating on a citation.                    |

**Choose the meaning before the direction.** A citation is one directed link. A mutual friendship confirmed independently by each person can use two directed links with separate IDs and provenance. One shared fact such as “same location” uses `--undirected`. It sorts the endpoint IDs, so reversing the inputs creates the same ID. The stored order carries no meaning. Querying a directed link backwards requires no additional storage.

All three kinds accept additional properties. Each assertion is a separate object, so annotations preserve their subject's ID. A different built-in note or endpoint changes a link's ID. Use properties or a linked note to add detail later. An exact duplicate coalesces. Distinct assertions sharing a key coexist, including after a merge. There is no last-writer-wins rule or implicit endorsement by the subject's owner. One collection can hold many assertions per subject within the usual pack and reader limits.

Use the two file IDs from the first example or select objects in Connections.

```sh
edge=$(python3 graph.py --store laptop link "$a" related "$b" --undirected)
claim=$(python3 graph.py --store laptop property "$edge" confidence 95)
python3 graph.py --store laptop property "$claim" reviewed true
python3 graph.py --store laptop property "$a" category '"field note"'
citation=$(python3 graph.py --store laptop link "$a" cites "$b")
python3 graph.py --store laptop link "$citation" supports "$edge"
python3 graph.py --store laptop show "$edge"
```

Values are JSON strings up to 4096 UTF-8 bytes, booleans or integers from −9007199254740991 to 9007199254740991. Keys are nonblank and up to 128 UTF-8 bytes. For richer values, attach a JSON file and link to its ID. **Whole-collection reference packs include all properties**, including values and annotation text. Keep private data in a separate collection.

## Share selected IDs or paths

Use `share` without an output to review every selected descriptor and its **reference pin**. Run the examples above first. This query selects the support link, which connects a citation to a symmetric link. Both links and their endpoints must travel together. Only the confidence assertion is requested. The separate review and category stay behind.

```sh
pattern='MATCH (a)-[e:cites]->(b), (e)-[s:supports]->(r) RETURN s'
python3 graph.py --store laptop share --match "$pattern" --key confidence > preview.json
cat preview.json
pin=$(python3 -c 'import json; print(json.load(open("preview.json"))["pin"])')
python3 graph.py --store laptop share --match "$pattern" --key confidence \
  --expect-pin "$pin" --pack selected.idpack
```

Review the preview before exporting. Send the pack and communicate its pin through a trusted channel. For a single transfer add `--full`. The same pin identifies the descriptors with or without payloads. It does not authenticate the sender or guarantee payload availability. Each included payload is verified separately. If the selection changes between preview and export, `--expect-pin` stops the export.

| Selection                       | What travels                                                                                                                               |
| ------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `--root ID` (repeatable)        | Each selected descriptor, both endpoints of every selected link, and the subject of every selected assertion, recursively                  |
| `--match 'MATCH … RETURN e,f'`  | Returned IDs and their dependencies. Return every link in a path to keep it intact. Returning only an endpoint excludes neighboring links. |
| `--aliases`                     | All file descriptors sharing any selected content hash, including their labels and sources                                                 |
| `--key confidence` (repeatable) | Assertions with these exact keys on selected descriptors, also applied to newly included assertions and aliases                            |
| `--properties`                  | All assertions on the selection, including nested annotations                                                                              |

Choose either roots or a query. Extra aliases and properties are opt-in. Annotations embedded in a link's note and source labels embedded in a file descriptor always travel with that ID. Keys used in a filter do not automatically travel. Use `--key` to include those assertions. The MATCH row limit applies before ID deduplication. Only variables or their `.id` fields can appear in RETURN. A query with no matches stops before writing a pack or opening a bucket.

To start with search, use the same search and embedding options as `match`. For example, `share --match 'MATCH (a)~[e:related]~(b) RETURN e'` with `--seed e --search 95 --via-property confidence` also includes the matching assertion because the seed is returned. Search ranks, query strings and cached vectors stay local.

### Request just the missing bytes

On the receiving device, keep the reference pack and the generated request. Send a copy of the request to the sender. Use the same selection there and return the reply pack. The last command uses the receiver's original request to check the response.

```sh
python3 graph.py --store tablet unpack selected.idpack --expect-pin "$pin"
python3 graph.py --store tablet missing --pack selected.idpack > request.json
python3 graph.py --store laptop share --match "$pattern" --key confidence \
  --expect-pin "$pin" --pack reply.idpack --full --requested request.json
python3 graph.py --store tablet --inline 0 unpack reply.idpack --requested request.json
```

`missing --pack` checks only hashes in this reference pack, including locally damaged copies. It emits the selection pin, a list of missing hashes and the expected reply pin. If the list is empty, the transfer is complete. Requests can reveal what content a recipient lacks. The sender checks the request against the current selection. The reply includes only selected file descriptors for the requested hashes and one copy of each payload. The receiver rejects extra descriptors, even aliases of the same bytes, and requires a full reply. The older unscoped `missing` and `pack --requested` commands use a different list format.

For a shared directory or S3-compatible bucket, use the same selection and let `pull --full` check the cache. The bucket publisher writes payloads before the reference manifest. A failed upload may leave unreferenced blobs.

```sh
python3 graph.py --store laptop share --match "$pattern" --key confidence \
  --expect-pin "$pin" --publish shared-notes --full
python3 graph.py --store phone pull shared-notes "$pin" --full
```

Selection uses the existing ID, file hash and property indexes. It shares the graph reader's visit, byte and lookup limits across the dependency walk. A MATCH and optional search each have separate limits. The pack header must fit 8 MiB. Use at most 50,000 roots and 32 explicit keys.

## Indexed MATCH queries

`match` reads one to six connected relationship patterns using syntax shared with [GQL](https://www.iso.org/standard/76120.html) and [Cypher](https://neo4j.com/docs/cypher-manual/current/clauses/match/). ID implements the limited profile below. It does not claim full dialect compatibility. Use SPARQL for longer paths and joins over RDF predicates. This command operates on a local collection.

```sh
python3 graph.py --store laptop match \
  "MATCH (a)~[e:related]~(b) WHERE a.id='$a' AND e.confidence=95 RETURN e.id, b.label"
python3 graph.py --store laptop match \
  'MATCH (x)-[s:supports]->(y) WHERE x.kind="link" RETURN x.relation, y.confidence'
python3 graph.py --store laptop query 'SELECT ?edge ?claim ?score WHERE {
  ?edge id:property ?claim ; prop:confidence ?score .
  ?claim prop:reviewed true
}'
```

| Pattern        | Matches                                            |
| -------------- | -------------------------------------------------- |
| `(a)-[e]->(b)` | Directed from a to b                               |
| `(a)<-[e]-(b)` | Directed from b to a                               |
| `(a)-[e]-(b)`  | Either orientation of any link                     |
| `(a)~[e]~(b)`  | Either orientation of shared undirected links only |

For either-orientation queries both ordered bindings appear, except that self-loops appear once. Bind one endpoint by ID for a neighborhood. The optional `:relation` is case-sensitive. Each hop requires three distinct variable names. Backticks quote identifiers such as `copy-of`. Filters are typed equality comparisons joined with AND. A multi-valued field matches if any value matches. RETURN yields JSON rows with `variable.field` keys. A bare variable returns its ID. Absent fields produce null, a single property produces its scalar and multiple values produce a sorted array. Structural names always win. To request a custom property named id, write ``e.`prop:id` `` with the field enclosed in backticks. The prefix can also escape keys beginning with `prop:`.

### Follow paths and search for evidence

Chain hops at a shared endpoint or use a comma to join on an earlier variable. The first query returns to the original file via a different link. The second uses the citation itself as the source of a `supports` link, then searches the confidence assertions on the target.

```sh
python3 graph.py --store laptop match \
  'MATCH (a)-[e:cites]->(b)~[r:related]~(a) RETURN a.label,b.label,e.id,r.id'
pattern='MATCH (a)-[e:cites]->(b), (e)-[s:supports]->(r) RETURN a.label,e.id,r.relation,r.confidence'
python3 graph.py --store laptop match "$pattern" --search 95 --seed r --via-property confidence
python3 graph.py --store laptop match "$pattern" --search 95 --seed r --via-property confidence --explain
```

Give every relationship a fresh variable. A vertex can recur, but a path cannot use the same link ID twice, even in reverse. Parallel facts and different paths can produce identical rows. Return link IDs to distinguish them. Independent patterns without a shared variable are rejected.

`--search TEXT` binds ranked IDs to the first node by default. Use `--seed VARIABLE` to start at any endpoint or link. With `--via-property KEY`, only that exact key's assertions enter ranking. Each text contains the key, a space and the JSON value. The query binds the subject of each matching assertion. For exact numeric comparisons use `WHERE r.confidence=95`. The search text `95` can also match `195`.

Rows follow search rank, with unspecified order within a hit. Each ranked row carries `@search` with the original hit ID, lexical and vector ranks, score, variable and bound ID. Multiple matching assertions can support the same path. No hits produce an empty result. Search evidence stays out of the stored graph. See [Names and search](#names-and-search) for Atlas and vector options.

`--explain` shows the join order, bound variables and SQLite access plans without invoking search or following links. The planner prefers a known link ID, then known endpoints, then an exact relation. It can start at the last hop and work backwards. Property search scans the existing subject-first property index. General search still reads the collection before traversal.

The default row limit is 100. LIMIT accepts 1 through 1000 across all hits. Without search, ordering is unspecified. Queries allow 16 KiB of UTF-8, 16 filters and 32 result fields. Traversal shares a budget of 100,000 SQL lookups including misses, 100,000 descriptor visits, 64 MiB of visited descriptors and 8 MiB of output across all paths and hits. Exceeding a budget fails the query without emitting partial rows. No evaluation, writes, procedure calls or remote queries are supported.

SQLite with JSON functions is required. The first open indexes existing descriptors. Indexes on both endpoints plus relation, relation alone, subject plus property key and file hash trade disk space and write cost for faster lookups. ID-based patterns avoid materializing the whole collection. An unanchored filter on a custom value can still visit all candidate links. The RDF view is generated separately. Run `python3 benchmark_patterns.py` through Fleet for a reproducible warm comparison with identical results on 2,000 files and 10,000 links. The benchmark also checks 125 three-hop paths against the known input graph.

RDF predicates under `prop:` (`urn:id:property:`) use percent-encoded keys. Each subject also has `id:property` links to the assertion IDs. Each symmetric fact projects both directions with a single `id:undirected true` link descriptor. A direct RDF triple can collapse multiple facts. Query their IDs for provenance. Property keys and values are searchable under the assertion ID. Join that ID back to its subject to combine Atlas results with graph traversal.

## Ask questions and export

```sh
python3 graph.py --store phone query 'SELECT ?copy ?original ?hash WHERE {
  ?copy rel:copy-of ?original ; id:content ?hash . ?original id:content ?hash
}'
python3 graph.py --store phone query --json-fields 'SELECT ?name WHERE {
  ?s id:content/id:document/field:title/id:text ?name
}'
python3 graph.py --store phone query --search orchard 'SELECT ?s ?score ?other WHERE {
  ?s id:score ?score . OPTIONAL { ?s rel:copy-of ?other }
} ORDER BY DESC(?score)'
python3 graph.py --store phone triples > graph.nt
```

The in-memory Oxigraph view supports local [SPARQL 1.1](https://www.w3.org/TR/sparql11-query/) queries. Use trusted local queries only. SERVICE and Unicode escape sequences are conservatively refused, including inside strings. No update API is exposed. SELECT and ASK return SPARQL JSON. Graph output uses N-Triples. Prefixes are `id:` = `urn:id:`, `rel:` = `urn:id:relation:` and `field:` = `urn:id:field:`. Each link is both an edge and a separately addressable annotation with subject, predicate and object. An annotation can itself be a link endpoint.

Use `--format json` when adding a document and `--json-fields` on queries or exports to reveal available values. Field names are UTF-8 percent encoded. Arrays have indexed child edges and numeric `id:index`. Scalars carry JSON spelling under `id:json` and strings also have `id:text`. This view does not infer typed references from strings. Missing payloads contribute metadata only. Refer to original bytes for exact numeric spelling. JSON field projection can reveal the entire source.

For native records, add canonical signed CBOR with `--format record` and supply `--verifier /path/to/id-graph-export` to `triples` or `query`. The Rust executable from `id-core` also works alone with stdin and JSON stdout. It uses native signature and record validation. An envelope links to its content, logical graph, key, claimed signer, context and ordered assertions. The pair of envelope and zero-based assertion index preserves duplicates. Content IRIs, envelope IRIs and typed byte IRIs stay distinct. Filter by trusted keys, context and graph before relying on a claim. A valid signature alone does not grant authority. Local annotations are unsigned.

## Publish signed answers

A signed lookup pins one owner's exact policy version. The caller chooses the public key and signed record. Signed policies use the same layers and daily handler as local lookups. Use one owner per policy file and full descriptor IDs for targets in the collection.

Build `cargo build --locked -p id-core --bin id-graph-sign-names --bin id-graph-export` in `pkgs/id` through Fleet. The signer requires a caller-selected private Unix regular file containing a raw 32-byte Ed25519 seed with mode 0400 or 0600. Use a dedicated publisher identity and keep its key outside the collection. Set `OWNER` to its 64-character lowercase public key, `EXPIRY` to a future Unix time in seconds, and `SIGNER` and `VERIFIER` to the trusted native executable paths.

```sh
policy=$(python3 graph.py --store laptop add names.json --format json)
record=$(python3 graph.py --store laptop sign-names "$policy" "$OWNER" \
  --signer "$SIGNER" --key-file "$KEY_FILE" --expires "$EXPIRY")
snapshot=$(python3 graph.py --store laptop publish /mnt/shared/apps --full)

# Recipient, using the agreed snapshot, owner and signed record descriptor.
python3 graph.py --store phone pull /mnt/shared/apps "$snapshot" --full
python3 graph.py --store phone resolve-signed "$OWNER" "$record" chat --verifier "$VERIFIER"
```

The snapshot identifies a collection. The record descriptor identifies a signed version of the owner's answers. Share all three public values through a trusted channel. The policy JSON and signed envelope bytes must both be available. The target can be a reference. Reference-only sharing keeps the policy and envelope bytes on the sender until explicitly transferred.

The native graph record uses the owner's key as logical graph, signer and subject, context `id/graph-names/v1`, and a single relation `id/names-until/<seconds>` pointing to the policy descriptor. The signer verifies the key matches the requested owner. The resolver verifies the signature, context, owner, exact expiry, descriptor and contents. A new version needs a new record pin. Earlier records remain usable until expiry if selected. There is no automatic discovery, latest-version service or revocation. Imported claims never change local routing. Test a local installation with `python3 verify_signed_names.py "$SIGNER" "$VERIFIER"`, which uses two synthetic identities in a temporary directory.

## Names and search

Pass a trusted local file to `resolve names.json OWNER chat`. Replace the example placeholders with a 64-character lowercase hex Iroh ID and full descriptor IDs from `list`.

```json
{
  "<owner>": [
    { "layer": "personal", "bindings": { "chat": "<id-a>", "quote-of-the-day": { "app": "daily", "ids": ["<id-a>", "<id-b>"] } } },
    { "layer": "defaults", "bindings": { "featured-app": "<id-b>", "checkers": "<id-c>" } }
  ]
}
```

Each owner has an independent, ordered list. Only an absent exact name falls through. An unavailable selected object stops resolution. The built-in daily handler cycles by UTC days since 1970-01-01. A policy is a local preference, no proof of remote ownership. Policies and programs never load from a pack.

`search TEXT` uses local keyword matching. Add `--atlas-binary /path/to/atlas-search` to run the existing [Atlas Notes provider](../../apps/atlas-notes/provider.py) over a temporary index of this collection. Search indexes verified UTF-8 text, JSON (the original text field for Atlas Notes exports), annotation notes or relations, and labels for other objects. Equal text shares one transient session and expands back to every matching ID. Atlas Notes returns up to ten text hits.

`search`, `match --search TEXT` and `query --search TEXT` accept `--vectors FILE` for local cosine ranking with precomputed embeddings. Supply a trusted JSON object with `model` (one model and revision), `query_sha256` (lowercase SHA-256 of exact UTF-8 query), `query` (numeric vector), and `documents` (map from lowercase SHA-256 of exact UTF-8 text to vectors from the same model). No embedding service runs automatically. Text hashes are join keys, never raw ID replacements. Reciprocal rank fusion sums 1/(60 + rank) across available lexical and positive cosine matches. The best 100 text groups expand to all their IDs. Temporary `id:score`, `id:lexicalRank` and `id:vectorRank` allow graph filters and joins without adding derived facts to the collection.

## Generate vectors locally with Atlas

Use `--embed-local HELPER MODEL_DIR ORT_LIB` to run the existing Atlas encoder without preparing a vector JSON file. Choose either this option or `--vectors`. You can combine either with the separate `--atlas-binary` keyword provider.

Build `cargo build --locked --release -p atlas-core --bin atlas-graph-embed` in `pkgs/atlas-search` through Fleet. Use a trusted local executable, the [pinned Atlas snapshot and ONNX runtime](../../../atlas-search/book/library/atlas-embed.md) already installed on that device, and a private collection directory. Set the three paths in your environment, then run the following commands from the graph directory.

```sh
python3 graph.py --store laptop search "river bird" --embed-local "$HELPER" "$MODEL_DIR" "$ORT_LIB"
python3 graph.py --store laptop query --search "river bird" \
  --embed-local "$HELPER" "$MODEL_DIR" "$ORT_LIB" \
  'SELECT ?object ?neighbor ?score WHERE {
     ?object id:vectorRank ?rank ; id:score ?score .
     OPTIONAL { ?object rel:seen-on ?neighbor }
   } ORDER BY DESC(?score)'
```

One process per search verifies the pinned files and loads the model. It receives only the query and distinct uncached text from this collection. The first run can be slow. Later runs reuse document vectors in the collection SQLite database. Cache keys combine the model revision with SHA-256 of the exact text. A changed document receives a different key. Corrupt rows are recomputed. Neither packs nor bucket transfers include vectors. Protect the database as you would the original files. Query text and query vectors are not written to this cache.

This mode supports up to 1,024 distinct texts and 8 MiB combined per collection search. Each input must fit the model's 8,192 tokens, including the query prompt. Use smaller documents if needed. The helper times out after five minutes. A failed request reports an error and leaves existing cache entries intact. To search with keywords alone, omit the embedding options.

Check a local installation with `python3 verify_local_model.py "$HELPER" "$MODEL_DIR" "$ORT_LIB"`. It compares document bits and query direction against the Atlas Gate A fixtures in this checkout, then asks a second query using the cached document. It performs no downloads.

## Full Cypher queries with Neo4j

For multi-hop Cypher, create an offline projection for a dedicated Neo4j database.
The CLI writes a new private directory. It never connects to a server.

```sh
python3 graph.py --store laptop cypher bundle
```

`objects.json` contains all descriptors, labels, source hints, annotations and typed
properties. File bytes, embedding vectors and cache placement are excluded. Treat the
bundle as private. The JSON limit is 32 MiB. Hash checks cannot authenticate a sender.

Choose a **new database** or a dedicated existing projection that only receives these
imports. Keep a single writer. Imports are additive. Replaying an identical ID leaves
it unchanged. Previously imported objects remain even when absent from a later bundle.
Use new databases for different readers or snapshots. An import creates a uniqueness
constraint on `IdObject.id`. Apply only bundles approved for that database.

The optional Python adapter takes an already configured Neo4j driver session. Run
from this directory with the driver and database name supplied by your application.

```python
from cypher_export import import_bundle

with driver.session(database=database_name) as session:
    count = import_bundle(session, "bundle")
```

The adapter verifies the complete descriptor set before writing. It uses fixed statements
from the module, ignoring any scripts in the supplied directory. Schema creation commits
separately. Data statements run in one managed transaction in batches of 500 rows.
For another client, review the generated statements, run `schema.cypher` first and
supply the JSON array as the [parameter](https://neo4j.com/docs/cypher-manual/current/syntax/parameters/)
`$rows` to `vertices.cypher`, `directed.cypher`, `shared.cypher`, and `properties.cypher`
in that order. Use scripts you produced yourself.

Every descriptor is an `IdObject` node with its ID and original fields. The matching
`ID_LINK` or `ID_PEER` relationship carries the link ID, relation and note. Use a
directionless pattern for `ID_PEER` because endpoint order is canonical. Each property
has its own node connected by `ID_PROPERTY`, so a numeric score and a text score can
coexist. Join a relationship back to its node by ID to explore evidence about it.

```cypher
MATCH (source:IdObject)-[citation:ID_LINK {relation:'cites'}]->(target:IdObject)
MATCH (fact:IdObject)-[:ID_PROPERTY]->(score:IdObject {key:'score'})
      -[:ID_PROPERTY]->(review:IdObject {key:'reviewed',value:true})
WHERE fact.id = citation.id
RETURN source.label, target.label, citation.id, score.value, review.id
LIMIT 25
```

The embedded integration fixture in `fixtures/CheckGraph.java` takes a trusted
bundle generated from `test_cypher_export.example`. It executes the statements
twice on a disposable database, checking nine IDs, seven relationships, parallel
citations, a link between two link nodes and typed metadata on metadata. Test
dependencies are Neo4j Community 5.26.0 and Jackson Databind 2.18.2 with JDK 21.
The Python CLI needs none of these.

## Export to TigerGraph for GSQL

Run `python3 graph.py --store phone tigergraph bundle` to create a new directory. It contains a headerless `objects.csv` (32 MiB maximum), `schema.gsql` and `queries.gsql`. This offline export includes all descriptors, including private names, sources, annotations and property values. It excludes file payloads, cache data and embedding vectors. Hex encoding provides no confidentiality.

On an isolated TigerGraph instance with unused schema names, review and apply `schema.gsql` once. Make the CSV available to the loader. From the GSQL shell, use a server-readable path.

```gsql
USE GRAPH IdCollection
RUN LOADING JOB loadIdCollection USING idFile="/data/bundle/objects.csv"
```

Check the loader report for rejected rows and compare the vertex count to the exported count. Then run `queries.gsql` for three bounded examples. Loading into a populated graph can merge snapshots. There is no live synchronization or GSQL interpreter in the ID CLI.

- Every descriptor gets an `IdObject` vertex keyed by the original ID. A directed fact traverses source → `IdTail` → link vertex → `IdHead` → target. This keeps parallel links and links to links distinct.
- Each symmetric link vertex has an outgoing `IdPeer` to each distinct endpoint. Both endpoints have the same role. The direction identifies which link owns that incidence even if the endpoint itself is a symmetric link.
- `IdHasProperty` connects a subject to each property vertex. `nameHex` holds the UTF-8 hex of the label, relation or property key. `valueJsonHex` holds the hex of the JSON property value, preserving scalar types. `descriptorHex` holds canonical descriptor bytes. Decode with `json.loads(bytes.fromhex(row["descriptorHex"]))`. Inapplicable fields use `none`. Only the loader uses the last two CSV columns for endpoint IDs.

The generated templates follow TigerGraph’s [schema](https://jp.docs.tigergraph.com/gsql-ref/current/ddl-and-loading/defining-a-graph-schema), [loading job](https://jp.docs.tigergraph.com/gsql-ref/current/ddl-and-loading/creating-a-loading-job) and [query](https://jp.docs.tigergraph.com/gsql-ref/current/querying/query-operations) references. Tests validate the export and its mapping. Verify the templates on your target server version before operational use.

## Wire limits and verification

Collections containing properties or undirected links require v2 readers and use `id.graph-pack/v2`. All other packs retain `id.graph-pack/v1` byte for byte. Older readers reject v2, so upgrade them before sharing or opening an extended collection. Both formats start with the ASCII version marker and LF, a four-byte big-endian header length, then compact UTF-8 JSON with sorted keys and no duplicate keys. The header contains `objects` keyed by BLAKE3 content ID of the encoded descriptor and a Boolean `full`. Full packs append exact payloads in sorted hash order once each. This detects corruption, including trailing bytes, but does not prevent deliberate replacement of an unsigned collection.

Limits are 8 MiB of header and 4 GiB total payload per full transfer. A reference can describe a file of up to 2^53 − 1 bytes, the largest size every implementation reads exactly. JSON and native record projection allow 1 MiB per input, 100,000 base triples per view, 32 JSON levels and 10,000 values per document. Larger files still transfer within pack limits. Search allows 10,000 documents and 32 MiB of text.

Remote verification commands are `python3 -m unittest discover -v` in this directory after installing requirements and `cargo test --locked -p id-core --bin id-graph-export` from `pkgs/id`. The tests use temporary collections, a real Atlas Notes SQLite projection with a stand-in service, and separate Rust signature and Python projection oracles.

## Scheduled Checks & Fleet Registry

Recurring CI verification covering the portable ID graph collection scripts (`pkgs/id/scripts/graph`) is cataloged in the [Fleet Schedule Registry](../../../../doc/fleet-schedule-registry.md) (with producer patch exchanges governed by [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md)):

- [ID Roc Game Checks](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` / daily `07:17 UTC` + `workflow_dispatch`, per-job timeouts `5`–`180` min)
- [ID Workspace Checks](../../../../.github/workflows/id-check.yml) (`41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`, per-job timeouts `5`–`60` min)

## Host ABI & Platform Contract

Graph collection exports and record projections interoperate with `pkgs/id` hosts executing Roc guests across three living host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
