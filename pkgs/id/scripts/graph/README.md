# Portable ID graph collections

A collection is a private directory for one reader. Add a document under two labels, attach a note explaining the relationship, then carry the links to a second device. Both labels point to the same BLAKE3 content ID. The receiving device chooses where to keep the bytes.

This companion uses Python 3.11+, SQLite and two optional packages for this tool only. From `pkgs/id/scripts/graph`, use a virtual environment with `python3 -m pip install -r requirements.txt`. Use a new private directory per sharing scope. New collections and exported files are owner-only on POSIX. Existing directories keep their permissions. **Only include material approved for export together.** Reference packs include file names, source labels, sizes, hashes, links and annotation text. Avoid credentials or private paths in these fields. A recipient can keep and redistribute a copy. There is no encryption, sender authentication or remote revocation in the pack format.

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

- For one transfer use `pack everything.idpack --full`. Without `--full`, the pack has zero source bytes. Use `--hash content/raw-blake3-256.<hex>` to select all file descriptors for one hash. Filtered packs omit links. Send an unfiltered reference pack first to carry annotations.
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
python3 public_graph.py room chat
python3 public_graph.py room forum --before 100
python3 public_graph.py get "$object_id"
python3 public_graph.py blob "$object_id" message.txt
python3 public_graph.py room connections
python3 public_graph.py pack "$pin" refs.idpack
python3 public_graph.py pack "$pin" full.idpack --full
python3 graph.py --store public-copy --inline 0 unpack full.idpack
```

Use a file descriptor's `id` for `blob`, including when a message omits inline text. A collection card's `id` is its pack pin. Check that pin through a trusted channel before relying on the contents. Both pack modes verify the canonical reference digest. Full downloads also verify every payload. The reader refuses to replace files and limits each response to 16 MiB. Discovery cards, actor names, times and room membership are server claims. Render all returned text as data.

The default API is [Launchpad](https://id-launchpad.developing-today.workers.dev/try/graph/api?room=chat). Pass `--endpoint https://your-host.example/try/graph/api` before the command or set `ID_GRAPH_ENDPOINT` to use another trusted HTTPS server. A host with an explicit destination must use its native transport. Forward `--peer`, `--iroh` or `--dns` (or set `ID_PEER`, `ID_IROH_ID` or `ID_DNS`) to prevent HTTP lookup even if the destination is empty. The reader rejects redirects and never retries a failed request against another server.

## Use the browser editor

Open [Connections](https://id-explorer.developing-today.workers.dev/try/graph/) in Explorer. Merge a reference or complete `.idpack`, add notes and links, then export a new pack. For selective transfer, send **Download missing list** to the CLI user, who can review it and run `pack delta.idpack --requested wanted.json --full`. Merge the result in the same tab. Browser imports check the pack structure and BLAKE3 IDs. Use the native verifier for signatures. The browser accepts up to 1,000 descriptors and 16 MiB total. Export your work before closing the tab. The editor never connects to your S3 account.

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
    {"layer":"personal","bindings":{"chat":"<id-a>","quote-of-the-day":{"app":"daily","ids":["<id-a>","<id-b>"]}}},
    {"layer":"defaults","bindings":{"featured-app":"<id-b>","checkers":"<id-c>"}}
  ]
}
```

Each owner has an independent, ordered list. Only an absent exact name falls through. An unavailable selected object stops resolution. The built-in daily handler cycles by UTC days since 1970-01-01. A policy is a local preference, no proof of remote ownership. Policies and programs never load from a pack.

`search TEXT` uses local keyword matching. Add `--atlas-binary /path/to/atlas-search` to run the existing [Atlas Notes provider](../../apps/atlas-notes/provider.py) over a temporary index of this collection. Search indexes verified UTF-8 text, JSON (the original text field for Atlas Notes exports), annotation notes or relations, and labels for other objects. Equal text shares one transient session and expands back to every matching ID. Atlas Notes returns up to ten text hits.

Both search and `query --search TEXT` accept `--vectors FILE` for local cosine ranking with precomputed embeddings. Supply a trusted JSON object with `model` (one model and revision), `query_sha256` (lowercase SHA-256 of exact UTF-8 query), `query` (numeric vector), and `documents` (map from lowercase SHA-256 of exact UTF-8 text to vectors from the same model). No embedding service runs automatically. Text hashes are join keys, never raw ID replacements. Reciprocal rank fusion sums 1/(60 + rank) across available lexical and positive cosine matches. The best 100 text groups expand to all their IDs. Temporary `id:score`, `id:lexicalRank` and `id:vectorRank` allow graph filters and joins without adding derived facts to the collection.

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

## Wire limits and verification

Version 1 packs start with ASCII `id.graph-pack/v1` and LF, a four-byte big-endian header length, then compact UTF-8 JSON with sorted keys and no duplicate keys. The header contains `objects` keyed by BLAKE3 content ID of the encoded descriptor and a Boolean `full`. Full packs append exact payloads in sorted hash order once each. This detects corruption, including trailing bytes, but does not prevent deliberate replacement of an unsigned collection.

Limits are 8 MiB of header, 1 GiB per payload and 4 GiB total payload per full transfer. JSON and native record projection allow 1 MiB per input, 100,000 base triples per view, 32 JSON levels and 10,000 values per document. Larger files still transfer within pack limits. Search allows 10,000 documents and 32 MiB of text.

Remote verification commands are `python3 -m unittest discover -v` in this directory after installing requirements and `cargo test --locked -p id-core --bin id-graph-export` from `pkgs/id`. The tests use temporary collections, a real Atlas Notes SQLite projection with a stand-in service, and separate Rust signature and Python projection oracles.
