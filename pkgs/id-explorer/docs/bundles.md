# Verified ID bundles

#32487 owns the container. A release publisher supplies its fixed set of
file descriptors and payloads. #32437 supplies boot membership from the
observed trace and author references. #32485 imports the same ordered
payload index from `graph/bundle-manifest.mjs` for its streaming transport.

## Wire format

A version 1 bundle contains the ASCII magic `id.bundle/v1` and a newline,
a four-byte unsigned big-endian header length, a canonical UTF-8 JSON
header and the concatenated payloads. The header has three fields in order.

- `audience` is null for reusable content. A custom bundle binds the host's
  opaque, high-entropy account session scope via the digest of the JSON
  pair `["id.bundle-audience/v1",scope]`.
- `manifest` is the shared `id.bundle-manifest/v1` payload index. Each
  entry records object ID, zero-based payload offset, encoded byte length,
  codec and chunk-manifest ID or null. Offsets exclude framing and header.
- `files` contains one canonical graph file descriptor per entry in the
  same order. Its content hash addresses the uncompressed bytes. Its
  descriptor ID must equal the manifest object ID.

Reusable and custom assemblies sort by unique graph object ID. Index
offsets are contiguous. JSON uses the canonical field order, no extra
fields or whitespace, and standard JSON.stringify escaping. The bundle
content hash covers every byte including framing. Its own graph file
descriptor uses label `id.bundle/v1` and format `bytes`.

Publishers use Node 24.13's zlib bindings, zstd level 3 by default and
Brotli quality 5 for the web target. A supplied `compressed: true` flag
keeps precompressed media raw. Pin the encoder release when reproducing
bytes. Compression runs independently per member. The decoded size is
bounded by each verified descriptor and the aggregate limits. The host
supports at most 1,000 entries, a 1 MiB header, 24 MiB per member,
32 MiB of decoded payload and a 40 MiB wire object. Callers can lower
these limits. Browser hosts without a native Brotli DecompressionStream
must supply their own trusted, bounded `decodeBrotli(bytes, maxBytes)`.
Missing codec support fails closed.

## Authority and delivery

`assembleBundle` takes a host signer with an Ed25519 private CryptoKey,
actor, publisher or server role, issuance time and optional authority
graph ID. A detached receipt signs the canonical JSON record containing
schema, operation, hash, actor, role, issued and authority in that order.
The schema is `id.bundle-attestation/v1` and operation is `assemble`.
This statement attests assembly. Name binding, delivery custody and app
admission each require their own evidence under #32473.

`serveBundle` and `extractBundle` require an independently pinned hash,
actor, role, authority and public CryptoKey. The trusted host can supply
`trust.accept(record)` to apply issuance windows and current delegation
or revocation checks. A peer may deliver the bundle. Its headers cannot
choose the trusted key, expected hash or authorization callback.
Only the verified record and signature go in `x-id-bundle-receipt`.

The host must authenticate the viewer, select the session scope and
provide the corresponding protected store. It checks each descriptor
through `authorize({object,file}, scope)`. Only an explicit `public`
decision permits a reusable entry. An opaque private scope also permits
`scoped`. If a member is denied, the host cannot hand out the containing
bytes. It can construct a new authorized miss set. Responses for fixed
public content allow shared caching with revalidation. Custom responses
are private and no-store. The module keeps no assembly cache.

## Extraction

The receiver verifies the content address and signature, canonical
index and descriptors, audience and per-member policy before decoding.
It stages the verified payloads and reproduces each #32483 CDC commitment
before any store writes. It rechecks grants before installation. A
verified payload is stored under its own hash and its file description
under the graph object ID, using the existing graph reader's store
convention. Chunked members also install individually addressable chunks
and manifest nodes for local ranges. The container is discarded. The
host must still enforce account isolation and current grants on local
reads. A storage failure can leave individually verified objects in the
scoped cache, so the caller should only report a complete extraction on
success.
