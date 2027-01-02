# Graph storage for sprites

A host chooses the collection, user and permitted effects. The same reader works with sprite JSON and IDSP1 edits. The graph transports the exact UTF-8 document. The sprite library validates its pixels and timing. For an edit, the library must already have the matching base artwork.

## Exchange a proposal offline

```js
import { Library, encode } from "./assets.mjs";
import { graphPlan, graphReader } from "./graph.mjs";

const original = new Library().get("hero/scout");
const plan = await graphPlan("heroes/main", encode(original));
const json = JSON.stringify(plan); // save this text as proposal.json
const trusted = JSON.parse(json);
const source = new Library({ graph: graphReader(trusted) });
const sprite = await source.resolve({ source: "graph", key: "heroes/main" });
const pinned = await source.resolve({ source: "graph", key: plan.operations[1].label });
```

The envelope contains a name document, a JSON document labeled by its SHA-256 digest and a directed `id.sprite/v1` edge. A graph name may be an alias for the embedded artwork name. The reader accepts only those three operations and returns data for the requested alias or digest. It never applies the proposal, opens a URL, or loads a nested graph. `graph.mjs` also exports `graphQuery(key)`, which builds the structured `id graph query` payload (`match`, `where`, `return: ['sprite']`, and `limit: 1` for `sha256:` pins or `limit: 2` for alias lookups so ambiguity fails closed).

Names are trimmed, nonempty UTF-8 labels up to 1,024 bytes without control characters. Reserve `sha256:` for 64 lowercase hexadecimal digits. The transport limit is 1 MiB per JSON document. Use Web Crypto in a secure browser context or Node 20+. Validate app-specific compatibility and confirm the digest from a trusted source before installing remote skins. A matching digest alone does not establish authorship.

## Native ID collection

Review the three operations first. Use the project binary with the private collection selected by its host.

```sh
/path/to/id graph eval < proposal.json
/path/to/id graph --store /path/to/collection apply < proposal.json
/path/to/id graph --store /path/to/collection match 'MATCH (a)-[e]->(s) WHERE a.label="heroes/main" RETURN s'
```

A trusted Node host can do a round trip without shell interpolation.

```js
import { nativeGraph } from "./native-graph.mjs";
import { Library, encode } from "./assets.mjs";

const host = nativeGraph({
  binary: "/path/to/id",
  store: "/path/to/collection",
  allowWrite: true,
});
const library = new Library({ graph: host.read });
const pin = await host.write("heroes/main", encode(library.get("hero/scout")));
const sprite = await library.resolve({ source: "graph", key: pin });
```

The host must supply absolute paths. Writes require an explicit opt-in. Each write applies the complete proposal in one native transaction. Native graph IDs identify BLAKE3 descriptors. SHA-256 is a separate application-level label verified over the payload. The command-line host also verifies the stored BLAKE3 bytes during export. The adapter reads from a private temporary directory and removes it on completion. An ambiguous native name fails closed. Select a specific SHA-256 revision instead. Copying only descriptors between devices requires hydration before reading.

Run `ID_EXE=/path/to/id node --test graph.test.mjs` on Fleet for a real temporary-collection test. Without the binary the tests cover the offline envelope and a model of the web routes.

## Local ID web host

The [Core Graph route](../../../crates/id-web/src/default_home_routes/apps_knowledge.rs) and native collections use separate stores. The route accepts actor labels from its caller. Use it only inside a trusted local session where the host controls actor selection. An actor string is not proof of identity. Never pass an actor from an uploaded document.

```js
import { coreGraph } from "./graph.mjs";
import { Library, encode } from "./assets.mjs";

const host = coreGraph({ viewer: "local-artist" });
const library = new Library({ graph: host.read });
const pin = await host.write("heroes/main", encode(library.get("hero/scout")));
const sprite = await library.resolve({ source: "graph", key: "heroes/main", pin });
```

`coreGraph` defaults to `viewer = 'outsider'`, `owner = viewer`, and `visibility = 'private'`. The default viewer is read-only; writes require `viewer !== 'outsider' && viewer === owner` and reject `sha256:` names. To share on this host, write with `visibility: 'public'` and let a reader use `coreGraph({owner: 'local-artist'}).read`. The adapter uses the same-origin `/api/core-graph/object` endpoint with `credentials: 'same-origin'`, `mode: 'same-origin'`, `redirect: 'error'`, and `cache: 'no-store'`, capping decoded response bodies at 7 MiB and object `body` strings at 1 MiB. It stores the pinned document before replacing the name pointer. These are two independent writes. If the second fails, the new revision may already exist and the name may still point to the previous one. Updating a pointer does not revoke older pins or delete shared copies. References cause at most two same-origin GETs. The second key must be a digest.

## Compile a pinned sprite into a Roc app

Run these commands from the package directory on a Fleet runner with access to the selected input. Each of the first four commands shows a different input for the same custom slot. Choose one. Set `pin` to a known SHA-256 of the original sprite or IDSP1 JSON bytes.

```sh
node web/materialize.mjs --as user/pilot --file edit.json --pin "$pin" > pilot.json
node web/materialize.mjs --as user/pilot --plan proposal.json --pin "$pin" > pilot.json
node web/materialize.mjs --as user/pilot --url "$https_url" --pin "$pin" > pilot.json
node web/materialize.mjs --as user/pilot --graph heroes/pilot --id /path/to/id --store /path/to/collection --pin "$pin" > pilot.json

node generate.mjs --add pilot.json --include user/pilot --include hero/pilot --quantize > Gallery.roc
```

`materialize.mjs` accepts only `--as`, `--file`, `--plan`, `--url`, `--graph`, `--id`, `--store`, and `--pin` (no repeated flags, positional arguments, or `--flag=value` syntax; invalid arguments exit with status `2` before touching any source). Pass exactly one of `--file`, `--plan`, `--url`, or `--graph`; `--as` must be a valid Roc sprite name (`^[A-Za-z0-9][A-Za-z0-9._/-]{0,159}$` with no empty, `.`, or `..` segments), and `--pin` accepts 64 lowercase hex digits with an optional `sha256:` prefix. `--file` and `--plan` require a regular file up to 8 MiB. `--id` and `--store` are allowed only with `--graph` and must be absolute paths. For native storage, you can replace `heroes/pilot` with the exact key `sha256:<hex>`. The `--url` option requires an `https:` URL without username or password, always requires `--pin`, omits credentials, and rejects redirects. For a proposal, the pin checks the embedded document. For a local input it checks the file itself. A patch resolves only against an installed, hash-matching stock asset. Images must first be converted to sprite JSON in the editor. The helper emits validated pixels under the new name. Renaming, applying an edit or quantizing colors changes the digest. Use the resulting catalog hash for Roc lookups. Add every other name the app uses to the inclusion list, or omit all `--include` options to retain the full stock catalog.

## Host ABI & Platform Contract

- **Host-side materializer boundary:** [`graph.mjs`](graph.mjs) and [`materialize.mjs`](materialize.mjs) run as host-side JavaScript/Node tooling outside the pure Roc guest ([`../package.roc`](../package.roc)); generated `Gallery.roc` catalogs stand alone with zero runtime network or filesystem I/O.
- **Downstream guest ABIs:** Games bundling materialized catalogs compile against one of the three living platform contracts: the 16-export [Plaza ABI v1](../../../examples/roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`), the 14-export [`roc-web-wasm` ABI v1](../../../examples/roc-web-wasm/ABI.md) (`web_abi_version() -> 1`), or the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../../examples/roc-stdio/platform.roc`](../../../examples/roc-stdio/platform.roc)).
- **Capability governance:** Runtime capability negotiation (`wants`) for host-bound apps is governed by [`WANTS_PROTOCOL.md`](../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../../examples/roc-world/ABI.md#capability-protocol).

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [Scripts Test Workflow](../../../../../.github/workflows/scripts-test.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [ID Roc Game Checks](../../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.
