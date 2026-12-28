# Release size measurements

The private release listing estimates an uncached app payload from the
verified Wasm bytes in its named release. The estimate covers only the
uncompressed module. A boot pack, source, demo, other assets, protocol
overhead and later graph reads are outside this estimate.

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
