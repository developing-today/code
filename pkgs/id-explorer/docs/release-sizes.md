# Release size measurements

The private listing shows the cold signed pack estimate for packed
releases, including the app, demos and packaged dependencies. For direct
releases it shows the verified uncompressed module length. Neither estimate
includes the host, source, protocol overhead or later graph reads.

For the run dashboard, call `measureReleaseSizes` in the trusted host
with the admitted app ID, SHA-256 digest, module bytes and optional
`sourceLengths`. Supply only file lengths the reader may see. Leave the
field absent if the source inventory is missing or private. The host
is responsible for attributing those files to this build. The size
measurement alone cannot establish source provenance.

Pass the result as `sizes` to `showRunDashboard` in the same realm.
The dashboard checks the build and displays the source total, the number
of files, the Wasm length and a separate gzip measurement of that Wasm.
Gzip sizes can vary with the encoder. None of these values change an
execution budget, a publishing decision or the count of observed bytes.

The owned Checklist proof measures the web entry and the two Roc files
in its core package. Shared libraries, other front ends and build tools
are outside that source inventory. The demo measures a cold module fetch
and a verified warm replay from local bytes. The client receives the raw
module, while the graph server separately records batch protocol traffic.
The two observations overlap and must never be added as client traffic.

## Signed boot and demo session

The private named-release host can set `observeReleaseSession(report)` to
receive a single `id.roc.release-session/v1` report after the first successful
authored demo for each verified boot opening. Use the existing `bootReader`
and an independent opening per measurement. The report binds the app,
compiled SHA-256 and exact release variant. A repeated click cannot claim
the same download again. Failed demos, revoked openings, alternate settings
and legacy direct readers do not produce this signed-pack report.

Optionally implement `releaseSourceLengths({ appId, buildSha256, variantHash })`
on the trusted host. Return only file lengths authorized for this reader and
build, or `undefined` when unavailable. No file names, source, input log, save,
account ID or graph references are included. The hook runs asynchronously
after the demo, cannot grant access and does not control admission. No public
collector receives these observations.

- `sizes` separates source, compiled module and gzip of the verified module.
- `transfer` counts response bodies for missing pack members. Full cache
  hits are warm, mixed hits are partial, and no hits are cold. Count the
  boot response just once. Cached uncompressed bytes and compressed module
  estimates are separate measures.
- `startup` records total boot time, fetch and pack verification when
  observed, then worker verification, instantiation, initialization and
  first guest view. A missing phase stays null. First view starts at worker
  execution and overlaps earlier worker phases. It does not measure first
  interaction or time waiting for the user to select the demo.
- `demo` separates run, saved-state reload and exact replay. These passes
  execute with live graph access disabled and the verifier checks for no
  effects and zero graph bandwidth. The recorded graph pulls and bytes apply
  only to this short offline demo. Later interactive reads, the host shell,
  decoder, release metadata, headers and external network costs are outside
  this report.

The Fleet fixture `test/boot-listing-browser.mjs` exercises both cache states
with a catalog-pinned Checklist module, a signed SQLite namespace, a bounded
Brotli decoder and isolated workers. It requires `ID_OWNED_PLAYER` and the
staged decoder described in `graph/brotli/README.md`.
