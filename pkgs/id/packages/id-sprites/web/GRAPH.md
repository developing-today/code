# Graph storage for sprites

A host chooses the collection, user and permitted effects. The same reader works with sprite JSON and IDSP1 edits. The graph transports the exact UTF-8 document. The sprite library validates its pixels and timing. For an edit, the library must already have the matching base artwork.

## Exchange a proposal offline

```js
import { Library, encode } from './assets.mjs'
import { graphPlan, graphReader } from './graph.mjs'

const original = new Library().get('hero/scout')
const plan = await graphPlan('heroes/main', encode(original))
const json = JSON.stringify(plan)      // save this text as proposal.json
const trusted = JSON.parse(json)
const source = new Library({ graph: graphReader(trusted) })
const sprite = await source.resolve({ source: 'graph', key: 'heroes/main' })
const pinned = await source.resolve({ source: 'graph', key: plan.operations[1].label })
```

The envelope contains a name document, a JSON document labeled by its SHA-256 digest and a directed `id.sprite/v1` edge. A graph name may be an alias for the embedded artwork name. The reader accepts only those three operations and returns data for the requested alias or digest. It never applies the proposal, opens a URL, or loads a nested graph.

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
import { nativeGraph } from './native-graph.mjs'
import { Library, encode } from './assets.mjs'

const host = nativeGraph({
  binary: '/path/to/id', store: '/path/to/collection', allowWrite: true,
})
const library = new Library({ graph: host.read })
const pin = await host.write('heroes/main', encode(library.get('hero/scout')))
const sprite = await library.resolve({ source: 'graph', key: pin })
```

The host must supply absolute paths. Writes require an explicit opt-in. Each write applies the complete proposal in one native transaction. Native graph IDs identify BLAKE3 descriptors. SHA-256 is a separate application-level label verified over the payload. The command-line host also verifies the stored BLAKE3 bytes during export. The adapter reads from a private temporary directory and removes it on completion. An ambiguous native name fails closed. Select a specific SHA-256 revision instead. Copying only descriptors between devices requires hydration before reading.

Run `ID_EXE=/path/to/id node --test graph.test.mjs` on Fleet for a real temporary-collection test. Without the binary the tests cover the offline envelope and a model of the web routes.

## Local ID web host

The [Core Graph route](../../../crates/id-web/src/default_home_routes/apps_knowledge.rs) and native collections use separate stores. The route accepts actor labels from its caller. Use it only inside a trusted local session where the host controls actor selection. An actor string is not proof of identity. Never pass an actor from an uploaded document.

```js
import { coreGraph } from './graph.mjs'
import { Library, encode } from './assets.mjs'

const host = coreGraph({ viewer: 'local-artist' })
const library = new Library({ graph: host.read })
const pin = await host.write('heroes/main', encode(library.get('hero/scout')))
const sprite = await library.resolve({ source: 'graph', key: 'heroes/main', pin })
```

The default viewer is read-only. A named owner writes with private policy by default. To share on this host, write with `visibility: 'public'` and let a reader use `coreGraph({owner: 'local-artist'}).read`. The adapter uses the same-origin `/api/core-graph/object` endpoint. It stores the pinned document before replacing the name pointer. These are two independent writes. If the second fails, the new revision may already exist and the name may still point to the previous one. Updating a pointer does not revoke older pins or delete shared copies. References cause at most two same-origin GETs. The second key must be a digest. Redirects are disabled.

## Compile a pinned sprite into a Roc app

Run these commands from the package directory on a Fleet runner with access to the selected input. Each of the first four commands shows a different input for the same custom slot. Choose one. Set `pin` to a known SHA-256 of the original sprite or IDSP1 JSON bytes.

```sh
node web/materialize.mjs --as user/pilot --file edit.json --pin "$pin" > pilot.json
node web/materialize.mjs --as user/pilot --plan proposal.json --pin "$pin" > pilot.json
node web/materialize.mjs --as user/pilot --url "$https_url" --pin "$pin" > pilot.json
node web/materialize.mjs --as user/pilot --graph heroes/pilot --id /path/to/id --store /path/to/collection --pin "$pin" > pilot.json

node generate.mjs --add pilot.json --include user/pilot --include hero/pilot --quantize > Gallery.roc
```

For native storage, you can replace `heroes/pilot` with the exact key `sha256:<hex>`. The URL option always requires a pin, omits credentials and rejects redirects. For a proposal, the pin checks the embedded document. For a local input it checks the file itself. A patch resolves only against an installed, hash-matching stock asset. Images must first be converted to sprite JSON in the editor. The helper emits validated pixels under the new name. Renaming, applying an edit or quantizing colors changes the digest. Use the resulting catalog hash for Roc lookups. Add every other name the app uses to the inclusion list, or omit all `--include` options to retain the full stock catalog.
