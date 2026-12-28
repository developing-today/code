# Verified zero-byte graph reads

An HTTP byte range cannot overlap a file with no bytes. The graph API
correctly responds with 416 to that request. The isolated worker previously
made such a request for every network read, so a file that worked locally
appeared unavailable over HTTP.

For #34402, the worker asks for an entire object only when the authorized
content ID is the exact digest of zero bytes. It checks for a successful
200 response, a zero length when declared, no partial range or content
encoding and no body bytes. Even when the digest is known, the host must
establish availability and authority. Empty content, a missing object and
a rejected read remain distinct journal outcomes.

The database adapter can also bind zero-byte buffers as SQL NULL, which
normally marks external storage. Write empty values with zeroblob(0).
An existing zero-size blob row with NULL data can represent the same
empty body after the size and digest checks. A descriptor with no blob
row still fails the availability check.

Half-open graph ranges with equal endpoints have a separate protocol. The
host verifies the chunk manifest and returns a single terminal event with
the requested offset and zero data. No data chunk is requested. The
manifest transfer and one effect consume their normal budgets. Replaying
requires the same authorized binding and receipt.

The Worker suite covers online, local and offline paths, grant withdrawal
and invalid replies. Build Core Graph's browser guest and run
`node test/core-graph-empty-browser.mjs` from pkgs/id-explorer to check
the real public graph handler on an in-memory graph and the two isolated
browser bundles. For the native checks, set ID_GRAPH_NATIVE_GUEST to a
compiled x64musl examples/roc-world/test/graph-read.roc and include the
ignored world_native::graph_reads tests with sandbox-exec enabled.
