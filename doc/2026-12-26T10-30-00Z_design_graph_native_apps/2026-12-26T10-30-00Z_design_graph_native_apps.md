# Graph-native apps: names, blobs, code and art in one verified store

Epic: [#32431](https://github.com/developing-today/code/issues/32431). Direction from Drewry, 2026-12-26.

## Goal

An environment for pure functions and large data that works offline first and peer to peer. Roc apps, their code, art and data are graph objects. Any object can be named, reused and checked. The same design runs on one computer, in a browser, between peers or on the hosted Cloudflare deployment.

## What exists and what is missing

| Need | Today | Gap |
| --- | --- | --- |
| Outside data without losing purity | Guests have no imports. They publish requests, and the player records each answer in the run (#28053). | No request reads the graph. |
| Large objects | Uploads to 2 GiB, chunked, hashed and range-readable. | Apps cannot use them. |
| Names | Sprite names only. Rust resolvers for upstreams and petnames (#21508). | No general names on the hosted graph. |
| Community apps | A 64 MiB file and a form. | Uploads never run. 256 listings in total. |
| Offline | Store and Super shells, one downloadable game bundle. | The player is skipped, so opened apps do not stay. |
| Reuse | Art and packages are compiled into each app. | Nothing inside an app can be referenced. |

## Decisions

1. **The host enforces purity.** An app cannot reach the network, a clock or storage. It can only ask, and the host records the answer. An app that breaks this rule cannot be built for the platform, because a module with imports is refused.
2. **Every answer carries the exact hash.** Names are resolved once, at the edge, and the run keeps both the name and the hash. Replays and checks use the hash.
3. **Resolution order:** recorded hash in a replay, then the user's override, the server's override, the app's pin, and finally the newest version. The rule that decided is recorded.
4. **Newest means highest version, then latest date.** A name without versions uses the latest date.
5. **Verification happens at the reader.** An upstream is a source of bytes, not of trust. The order is memory, local store, then upstreams.
6. **An offline name keeps its last known meaning** and the answer says so (`via: "kept"`). An upstream that answers "no such name" is believed.
7. **Two ways to publish:** a WebAssembly module that matches the approved interface, or Roc source compiled by the service. Both end as graph objects. Without source, the listing says so.
8. **No reference without the object.** Publishing and ranking refuse references the server does not hold.
9. **One start-up download.** Objects an app asks for while starting are observed at publish time and sent as one compressed pack, then stored separately for reuse.
10. **Size limits follow measurements.** First build the oversized apps properly, then measure, then choose 500 KB, 750 KB or 1 MB.

## What a checked score proves

The server re-runs the exact build with the recorded inputs and takes referenced objects from its own store. That proves these inputs give this score with this build. It does not prove that a person played, or that the player used no outside help. Games that need more must have the server deal the seed, hold the secrets or watch the run live.

## Running other people's apps

Running an upload is a new risk, so these are conditions for turning it on, not later improvements: no imports, a worker the page can stop, memory, time and output limits, output never treated as markup, and reports and takedown that also reach cached copies.

## Order of work

| Step | Issues | Result |
| --- | --- | --- |
| 1. Read and name | [#32432](https://github.com/developing-today/code/issues/32432), [#32434](https://github.com/developing-today/code/issues/32434) | Apps read verified objects by hash or name. |
| 2. Decide and keep | [#32435](https://github.com/developing-today/code/issues/32435), [#32436](https://github.com/developing-today/code/issues/32436), [#32443](https://github.com/developing-today/code/issues/32443) | Overrides, one local store, offline apps and download buttons. |
| 3. Our own apps first | [#32440](https://github.com/developing-today/code/issues/32440), [#32442](https://github.com/developing-today/code/issues/32442), [#32437](https://github.com/developing-today/code/issues/32437), [#32444](https://github.com/developing-today/code/issues/32444) | Built-in apps and art in the graph, boot packs, real load costs, new limits. |
| 4. Everyone's apps | [#32441](https://github.com/developing-today/code/issues/32441), [#32438](https://github.com/developing-today/code/issues/32438), [#32445](https://github.com/developing-today/code/issues/32445), [#32439](https://github.com/developing-today/code/issues/32439) | Paged catalogue, WebAssembly apps that run, checked scores, then source publishing. |
| 5. Any size, any place | [#32433](https://github.com/developing-today/code/issues/32433), [#32446](https://github.com/developing-today/code/issues/32446) | Large data for apps, and proof on one machine and between peers. |

Step 5's interfaces are used from step 1 onward. The reader already takes a list of upstreams and a local store as parameters.

## Step 1, first slice

- `player/graph-read.mjs` answers `graph.get` for apps that declare it. It checks every byte, keeps objects in IndexedDB and joins duplicate reads.
- `src/graph-names.mjs` adds names, versions, history and reverse lookup to the public graph.
- Small files can be fetched by content hash as well as object ID.

### Verified when

- `node --test test/graph-read.test.mjs`: forged bytes are refused and not kept, a second read needs no upstream, and a recorded run replays with `fetch` disabled.
- `node --test test/graph-names.test.mjs`: against the real Worker, only the owner can move a name, 1.10 beats 1.9, and history and reverse lookup page correctly.

### Not done yet

- No shipped app uses `graph.get`. `RocCap` needs its typed helper, built and tested with the pinned compiler.
- The native hosts do not answer `graph.get`.
- An answer is limited to 44 KiB because it must fit one host event.
- Overrides and pins are decided here but not built.
- The local store has no eviction or user controls yet.
