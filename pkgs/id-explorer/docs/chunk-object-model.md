# Chunked graph objects, version 1

A file keeps its whole-byte BLAKE3 content ID and byte length. Its canonical
graph descriptor has the source `id:chunks/v1/<manifest graph ID>`. Labels
and sources contribute to descriptor IDs only. The existing flat ingestion
path is unchanged. Pack ingestion uses this model where it already promoted
oversized blobs. No new size policy is set. Legacy `id.blob/v1` media and
multipart uploads retain their independent wire format. A failed chunked
read never switches to that format. If multiple representations coexist,
the explicit media ID selects the original media. Whole-content and large
graph descriptor reads use the CDC copy whenever one exists. An earlier
flat or multipart upload does not satisfy CDC ingestion.

## Tree

Both levels are ordinary graph files with format `json`, no sources, and
label equal to the schema. Hash the UTF-8 bytes of compact JSON with the
following keys in order. All hashes are `content/raw-blake3-256.<hex>`.
All counts and sizes are nonnegative safe integers measured in entries or
bytes. The outer descriptor is pinned before resolving the manifest.

- The root contains `schema` (`id.chunk-manifest/v1`), `chunker`
  (`algorithm`, `min`, `avg`, `max`), `hash` (whole content), `size`,
  `count` (total chunks), and `groups`. Each group entry is an ordered
  triple of group graph ID, byte length and chunk count.
- A group contains `schema` (`id.chunk-group/v1`) and `chunks`, an ordered
  array of pairs of raw chunk hash and length. Every group except the
  last contains 128 chunks. No offsets enter group hashes. Lengths locate
  ranges, so a reader can skip unaffected groups without loading their lists.
- The empty stream has zero groups. Only the final chunk may be short.
  Indexes for media and archives are separate application objects. The
  chunker treats all content as opaque bytes.

## Boundaries

`fastcdc-gear32-v1` uses 16,384 / 65,536 / 262,144 bytes as minimum,
target average and maximum. Build the 256-entry Gear table by applying
xorshift32 (left 13, unsigned right 17, left 5) successively to seed
`0x9e3779b9`, storing the new unsigned word each time. Reset the fingerprint
to zero after each cut. Starting at byte 16,384 inclusive (one-based),
update it as twice its old value plus the table word indexed by the byte,
modulo 2^32. Cut on zero low 17 bits before byte 65,536 and zero low 15
bits thereafter, always cutting at the maximum or EOF. Source stream
segmentation has no effect on cuts.

## Verification

A host supplies authorized storage and a byte budget. D1 indexes hold no
independent authority over chunk hashes. Recompute both graph-file IDs and
check the root's whole hash and length against the descriptor. Each stored
chunk must match its complete declared length, BLAKE3 hash and CDC boundary
before any bytes are used, including for a subrange. Return a fresh buffer
containing only the requested bytes. Fragments remain private to one accumulator.
An interrupted or rejected accumulator is discarded. A full read also checks
the concatenated bytes against the whole hash. During ingestion the store
reads the staged tree and chunks back through that same verifier before
publishing the descriptor and completion row. Staging errors leave no
complete object. This representation confers no viewer authority.
