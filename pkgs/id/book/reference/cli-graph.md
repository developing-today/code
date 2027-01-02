# The graph family: portable graph collections

Source: `pkgs/id/crates/id-cli/src/cli/graph.rs`, `pkgs/id/crates/id-cli/src/commands/graph_journal.rs`, `pkgs/id/crates/id-cli/src/cli/mod.rs`, `pkgs/id/src/graph/mod.rs` and `pkgs/id/crates/id-core/src/portable_graph.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/ — provenance only; this chapter is complete without following it.

`id graph` works on portable graph collections: descriptors, files and links addressed by content ID, held in one private collection directory the host names explicitly. It defines one top-level command with 30 commands: the original 24 landed across #24388, peer-sync (#24458), federated (#24500), expression (#24532) and indexed-namespace (#24588), `query-ir` added direct `GraphIndex` execution, `journal` groups the journal maintenance subcommands, `fork` groups signed lineage operations, `document-history` lists signed heads, `document-fork` projects two signed note heads for review, and `document-merge` handles private signed decisions. The library underneath is the facade's `graph` module (the portable local graph host) over `id_core::portable_graph` (portable graph descriptors and graph-pack bytes, without storage or network access); see [The id facade crate](../library/facade.md) and [The crates](../library/crates.md).

The discipline is host-selected scope: a store represents one caller-authorized scope, and a graph plan can add descriptors within it but cannot select a store, read a file or fetch bytes. Only the host supplies paths to the separate transfer methods. Pure evaluation (`eval`, `snapshot`) needs no store at all.

## Syntax

```
id graph [--store <DIR>] [--inline <BYTES>] <COMMAND>
```

| Flag       | Argument | Default | Meaning                                                                                               |
| ---------- | -------- | ------- | ----------------------------------------------------------------------------------------------------- |
| `--store`  | `DIR`    | none    | Private graph collection directory. Commands other than pure evaluation use the directory named here. |
| `--inline` | `BYTES`  | `4096`  | Inline payload threshold in bytes. Zero stores nonempty files in the bucket.                          |

## The 30 commands

| Command                               | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `document-history <DOC>`              | List every signed tip, parent, Explorer revision and recorded merge under the supplied authority.                                                                                                                                                                                                                                                                                                                                                      |
| `document-fork <DOC> <LEFT> <RIGHT>`  | Review a private document with the pinned editor. Requires `--note-owner`, `--editor-build` and `--authority`.                                                                                                                                                                                                                                                                                                                                         |
| `document-merge <DOC> <LEFT> <RIGHT>` | Preview, confirm or verify a private signed Explorer decision from stdin. See the owner workflow below.                                                                                                                                                                                                                                                                                                                                                |
| `fork --binding <ID> <ACTION>`        | Manage signed branches of one exact owner binding in this collection (`start`, `inspect`, `compare`, `create`, `update`, `merge`, `pin`, `follow`, `replay`). No operation rebinds a name.                                                                                                                                                                                                                                                             |
| `eval`                                | Evaluate an explicit snapshot and app operations from JSON on stdin, without storage.                                                                                                                                                                                                                                                                                                                                                                  |
| `apply`                               | Apply an app proposal from stdin as a single transaction.                                                                                                                                                                                                                                                                                                                                                                                              |
| `snapshot`                            | Print a JSON descriptor map for pure evaluation.                                                                                                                                                                                                                                                                                                                                                                                                       |
| `show <ID>`                           | Inspect a descriptor and its direct assertions.                                                                                                                                                                                                                                                                                                                                                                                                        |
| `node <NAMESPACE> <NAME>`             | Create or recover the stable ID of a named graph node.                                                                                                                                                                                                                                                                                                                                                                                                 |
| `add <PATH>`                          | Add local bytes and a file descriptor (`--label`, repeatable `--source`, `--format` one of bytes, text, json or record).                                                                                                                                                                                                                                                                                                                               |
| `ref <HASH> <LABEL>`                  | Register a known hash and source labels without the file (`--size`, repeatable `--source`, `--format`).                                                                                                                                                                                                                                                                                                                                                |
| `hydrate <HASH> <PATH>`               | Verify bytes and fill all local descriptors referencing a hash.                                                                                                                                                                                                                                                                                                                                                                                        |
| `get <ID> <PATH>`                     | Copy verified file bytes to a new path.                                                                                                                                                                                                                                                                                                                                                                                                                |
| `link <FROM> <RELATION> <TO>`         | Create a directed or symmetric link between descriptors, including other links (`--note`, `--undirected`).                                                                                                                                                                                                                                                                                                                                             |
| `property <SUBJECT> <KEY> <VALUE>`    | Annotate a descriptor with a typed assertion (a JSON string, boolean or safe integer).                                                                                                                                                                                                                                                                                                                                                                 |
| `match <PATTERN>`                     | Match nodes, links and cycles with filters, projections, ordering and aggregates (repeatable `--also` joins another local collection read-only, up to seven).                                                                                                                                                                                                                                                                                          |
| `path <FROM> <TO>`                    | Find a shortest path; set both IDs equal to find a non-empty cycle (`--relation` repeatable up to sixteen, `--direction` one of out, in, either or undirected, `--max-hops` 1–64, default 16, repeatable `--also` up to seven).                                                                                                                                                                                                                        |
| `query`                               | Read a structured JSON graph query from stdin (repeatable `--also`, as for `match`).                                                                                                                                                                                                                                                                                                                                                                   |
| `query-ir`                            | Execute a `GraphQueryIR` or `GraphJoinIR` JSON spec directly against a persistent `redb` `GraphIndex` (`--index` required, `--query` optional file or stdin, repeatable `--allow-graph` or `--allow-all-graphs`, `--policy-epoch` default 0, `--limit` 1–1000, `--cursor`, `--sort-by` / `--sort-dir` `asc`/`desc` and `--max-intermediate-rows` for `kind="join"`, `--max-steps` default 1,000,000, `--low-disclosure`).                              |
| `federate`                            | Run a signed query across local and explicitly trusted remote collections, under a trusted local JSON route policy (`--policy`; `--match`, `--split`, `--direct`, `--replicate`, `--fanout` 1–8 default 4, `--timeout` 1–120 s default 30, `--relay`, `--explain`).                                                                                                                                                                                    |
| `query-host`                          | Serve a bounded number of signed graph queries or act as a forwarding peer (`--policy`, `--ticket`, `--requests` 1–4096 default 32, `--timeout` 1–86400 s default 300, `--relay`).                                                                                                                                                                                                                                                                     |
| `bind <PATH> <TARGET>`                | Sign a name with this device's Iroh identity, advancing its generation (`--replace` confirms all the local heads to replace, required for conflicts).                                                                                                                                                                                                                                                                                                  |
| `resolve <PATH>`                      | Resolve an exact name with explicitly ordered owner fallback (repeatable `--owner`, required).                                                                                                                                                                                                                                                                                                                                                         |
| `names`                               | List current signed heads in one owner's Willow area (`--owner`, with `--name` or `--prefix`, `--since`/`--before`, and `--limit`/`--after` paging of 1–1000 paths).                                                                                                                                                                                                                                                                                   |
| `offer`                               | Offer one pinned graph selection to an authenticated Iroh recipient (same selection flags as `share`: repeatable `--root`, `--match`, or `--owner` with `--name`/`--prefix` and optional `--since`/`--before`, plus `--aliases`, `--properties` or repeatable `--key`, and `--expect-pin`; recipient `--peer` or `--group` with `--events`, `--ticket`, and transfer options `--content`, `--relay`, `--timeout` 1–3600 s default 120).                |
| `fetch <TICKET>`                      | Fetch a pinned selection from a single trusted ticket and sender, and optionally repair missing content (`--from`, optional `--expect-pin`, `--max-bytes` default 64 MiB, plus the transfer options).                                                                                                                                                                                                                                                  |
| `share`                               | Preview an explicit selection, or export its verified pack (selection by repeatable `--root`, `--match`, or `--owner` with `--name`/`--prefix` and optional `--since`/`--before`, plus `--aliases`, `--properties` or repeatable `--key`, and `--expect-pin`; `--pack` writes the pack, `--full` requires `--pack` to include source bytes, `--requested` requires `--pack` and `--full` to satisfy a scoped request). No implicit whole-store export. |
| `missing`                             | Request missing or damaged content for one reference pack (`--pack`).                                                                                                                                                                                                                                                                                                                                                                                  |
| `unpack <PATH>`                       | Merge a verified pack without removing existing local data (`--expect-pin` verifies a trusted reference pin, or `--requested` requires a full reply to a saved request).                                                                                                                                                                                                                                                                               |
| `journal <ACTION>`                    | Maintain a persistent `id.journal/v1` store named by each action's own `--store-path`, never `--store`: `status`, `handover-apply`, `prune-prefix`, `pin-add`, `pin-remove`, `pin-list`, `inspect-fork`, `reconcile-fork` and `verify-integrity`.                                                                                                                                                                                                      |

Worked example (toy data):

```
$ id graph --store ./collection add ./notes.txt --label notes
$ id graph --store ./collection node example.app root
$ id graph --store ./collection share --root <DESCRIPTOR_ID> --pack ./selection.pack --full
```

Failure shapes:

- A plan or query that tries to select its own store, read a file or fetch bytes is outside the model: those choices belong to the host alone, and the command refuses rather than widening its scope.
- `bind` over an existing head without `--replace` naming every head it replaces is a conflict, not an overwrite.
- `share` and `offer` with `--expect-pin` refuse to export or offer a selection whose reference inventory changed since preview; `--properties` conflicts with `--key`, and namespace (`--owner`) selection rejects `--root`, `--match`, `--aliases`, `--properties`, and `--key`.
- `unpack` with `--expect-pin` refuses a pack whose reference inventory does not match the pin; `--requested` refuses anything short of a full reply to the saved request.
- To connect devices through the ID operator relay alone, add `--operator-relay` to both `offer` and `fetch`. This disables direct IP and public discovery. The receiver rejects any ticket containing another route. The flag conflicts with `--relay`. Omitting both uses direct addresses as before.
- `fetch` requires a trusted ticket and the expected sender (`--from`). To require an exact selection, supply `--expect-pin` with the reference inventory ID from an independently approved `share` preview. A mismatch stops before connecting. A new signed name can change this pin even when the file bytes stay the same. The reference pin differs from a single file hash. It confers no execution rights.

## Discover private document heads

Start with a document descriptor and independent host approvals. The
read-only history command opens the existing private store without a
signing key. It lists current signed heads in ID order. No position in
the list implies a preferred branch.

```sh
id graph --store "$PRIVATE_COLLECTION" document-history "$DOC" \
  --note-owner "$NOTE_KEY" --editor-build "$EDITOR_BUILD" --authority "$GRANT"
```

The `revisions` map includes each head and its ancestors. Follow
`parents` in their signed order. Use `object` for the corresponding
Explorer revision, `snapshot` for its content digest and the map key
for the signed note ID accepted by `document-fork`. A recorded merge
also includes its decision, base, choices and signed changelog position.
The `object` of a merge is its original catalog target. Its
`checkpointObject` identifies the signed checkpoint when registered as
a fresh fork base. On ordinary revisions the two IDs are identical.
Use `document-merge --verify` with the original catalog record to
recompute the editor result. History checks commitments and omits PM
text, raw steps and participant lists.

The single-grant history is bounded to 256 revisions, 512 signed batches
and 16 MiB of batch evidence. Missing witnesses, omitted siblings and
inconsistent merge history refuse the entire listing. The result covers
the local store. Retain an independent trusted tip to detect rollback of
the whole store or absence of a remote edit.

## Review a private document fork

Run from `pkgs/id` with the repository's pinned editor dependencies installed and an authorized local collection. Use an exact document descriptor and two signed note heads. Supply the namespace owner's public note key, pinned editor build and approved historical authority from trusted host state. The review supports private owner edits under one grant. Groups and mixed grants require the host's membership review.

```sh
id graph --store "$PRIVATE_COLLECTION" document-fork "$DOC" "$LEFT" "$RIGHT" \
  --note-owner "$NOTE_KEY" --editor-build "$EDITOR_BUILD" --authority "$GRANT" |
  bun web/scripts/review-document-fork.ts
```

The first command verifies the shared ancestor, note witnesses and signed batches from `collab.redb`. Its output contains private content. Keep the pipe local. The editor replays the changes and shows the original and both revisions, exact heads, per-step ranges and any conflicts. For each overlap, append `--left "$CONFLICT_ID"` or `--right "$CONFLICT_ID"` to the editor invocation and rerun the same pipeline. An unmappable step requires a branch edit. A stale or duplicate choice fails.

A clean review includes the proposed ProseMirror document and transformed steps. Neither command signs, publishes, updates a name or changes either head. The publishing host must recheck access, pins and the selected merge against the current catalog.

### Confirm an Explorer decision on the owner device

The authenticated private Explorer host obtains the exact signed catalog
record from `GraphForks.documentDecision` and shows the owner its ID.
Only a local trusted host may supply the options below. Resolve the
owner account, public keys, namespace era, historical batch grant and
current merge authorization from approved local state on **each** new
admission. Keep the authorized collection and decision file private.
A saved record alone cannot establish any of these permissions.

Build the reviewed editor with the pinned web dependencies under
`pkgs/id/web` using
`bun build scripts/admit-document-fork.ts --target=node --outfile=dist/graph-fork-admit.mjs`.
The host pins that bundle's exact raw content ID independently of the
decision, and provides an absolute path to its trusted Node 24 runtime.
This executable pin and the document's historical editor build ID serve
different checks. Never take executable paths or approved pins from a
guest or from an imported decision.

Run from the authorized owner's private working directory. This example
uses Bash. Replace the values with the host's approved pins.

```sh
merge=(id graph --store "$PRIVATE_COLLECTION" document-merge "$DOC" "$LEFT" "$RIGHT"
  --note-owner "$NOTE_KEY" --editor-build "$EDITOR_BUILD" --authority "$GRANT"
  --home "$HOME_PUBLIC_KEY" --actor "$ACCOUNT" --era "$NAMESPACE_ERA"
  --signer "$ACCOUNT_PUBLIC_KEY" --authorization "$CURRENT_MERGE_GRANT"
  --catalog "$DECISION_ID" --node "$NODE" --editor "$BUNDLE" --editor-pin "$BUNDLE_ID")
"${merge[@]}" < "$PRIVATE_DECISION"
```

Check the proposed document, both parents, conflict choices and catalog ID.
The selected namespace comes from the authorized document descriptor.
Only after the owner confirms the preview and the host refreshes its
authorization may it repeat the same command with
`--review "$REVIEW_ID"`, using the returned `review` value. The command
expects the existing local note key. It verifies the signed decision and
editor proof again inside the write transaction. Both parents must still
be the complete head set and the signed changelog must still be at the
reviewed position. A successful write appends a signed merge change,
returns the new note head and leaves names, visibility and original
checkpoints untouched.

Keep the signed decision to audit a saved head. Supply independently
trusted historical pins and use `--verify "$SAVED_HEAD"` with the same
input to recheck both signatures, both paths, the transform, signed
witness and changelog without opening a signing key. This command
supports the first divergent pair under one private namespace owner and
one historical editor grant. It cannot authorize groups, mixed grants or
later divergence through a previous merge.

## Fork lineage subcommands (`id graph fork`)

`id graph fork --binding <ID> <ACTION>` (`crates/id-cli/src/cli/graph.rs`) manages signed branches of one exact owner binding inside the caller-authorized portable graph collection. `--binding <ID>` requires the signed name assertion ID returned by `graph bind` (never a bare name), and no fork action rebinds a name:

| Action                        | Arguments and flags                                                                                                                                                                                                                                                       |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start`                       | Optional `--public` (owner explicitly attests that this lineage root is publicly readable).                                                                                                                                                                               |
| `inspect <TARGET>`            | Exact revision descriptor ID; shows parents, children, provenance, and binding history.                                                                                                                                                                                   |
| `compare <LEFT> <RIGHT>`      | Compare two revisions by ID, retaining line endings and positions.                                                                                                                                                                                                        |
| `create <PARENT> <SOURCE>`    | Branch from an exact revision (including an older head) with new bytes in `<SOURCE>`; optional `--public` and `--nominate` (`--nominate` requires `--public`).                                                                                                            |
| `update <PARENT> <SOURCE>`    | Add a new revision with an explicit parent descriptor ID; optional `--public` and `--nominate` (`--nominate` requires `--public`).                                                                                                                                        |
| `merge <BASE> <LEFT> <RIGHT>` | Preview a three-way merge; commit only with `--review <ID>` confirming the immutable preview ID, optional `--resolutions <PATH>` (JSON array of conflict resolutions, requires `--review`), plus optional `--public` and `--nominate` (`--nominate` requires `--public`). |
| `pin <PARENT> <CHILD>`        | Record an immutable choice of one direct child descriptor with required `--reason <TEXT>`.                                                                                                                                                                                |
| `follow <PARENT> <RANKING>`   | Record the nominated child selected by a private captured ranking JSON file, with required `--expect <CID>`, `--policy <ID>`, and `--reason <TEXT>`.                                                                                                                      |
| `replay <CHOICE>`             | Read a signed choice property ID without consulting live ranking.                                                                                                                                                                                                         |

For compatible verified text or JSON, `compare` returns `similarity` with
the line edits. Each shared line counts once on each side. For example,
two four-line files with three lines in common in the same order score
`0.75`. Endings count, and two empty files score `1`. Unknown revisions,
binary files and unavailable line comparisons report `null`. This score
is for review only and cannot establish ancestry or change any binding.

## Journal maintenance subcommands (`id graph journal`)

`id graph journal <ACTION>` ([`crates/id-cli/src/commands/graph_journal.rs`](../../crates/id-cli/src/commands/graph_journal.rs), `IDEA-0655`, `IDEA-0656`) operates on a persistent `redb` `GraphJournalStore` named by each action's own `--store-path <PATH>` (never the parent `--store`). Every action emits `plain_field`-sanitized TSV by default or machine-readable JSON with `--json`, and all mutating actions take canonical CBOR record files and explicit caller-supplied monotonic clock ticks (zero wall-clock reads):

| Action             | Flags and defaults                                                                                                                                                                                                                                                                                                                        |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `status`           | `--store-path <PATH>`, `--journal-id <HEX>` (64-hex `raw-blake3-256`), `--trust <full\|quorum>` (default `quorum`), `--json`.                                                                                                                                                                                                             |
| `handover-apply`   | `--store-path <PATH>`, `--handover-cbor <PATH>` (canonical CBOR `WitnessHandoverCheckpoint`), `--json`.                                                                                                                                                                                                                                   |
| `prune-prefix`     | `--store-path <PATH>`, `--tombstone-cbor <PATH>` (canonical CBOR `PrefixPruneTombstone`), `--now-mono-ms <U64>`, `--json`.                                                                                                                                                                                                                |
| `pin-add`          | `--store-path <PATH>`, `--journal-id <HEX>`, `--pin-id <ID>` (`1..=128` bytes), `--retain-from-seq <U64>` (`>= 1`), `--reason <replica_cursor\|rollback_window\|audit_hold\|gc_barrier\|operator_hold>` (default `operator_hold`), `--created-mono-ms <U64>`, optional `--expires-at-mono-ms <U64>` (omit for indefinite hold), `--json`. |
| `pin-remove`       | `--store-path <PATH>`, `--journal-id <HEX>`, `--pin-id <ID>`, `--json`.                                                                                                                                                                                                                                                                   |
| `pin-list`         | `--store-path <PATH>`, `--journal-id <HEX>`, `--json`.                                                                                                                                                                                                                                                                                    |
| `inspect-fork`     | `--store-path <PATH>`, `--journal-id <HEX>`, `--json`.                                                                                                                                                                                                                                                                                    |
| `reconcile-fork`   | `--store-path <PATH>`, `--resolution-cbor <PATH>` (canonical CBOR `JournalForkResolution`), `--quorum-m <U16>` (default `1`, `>= 1`), required repeatable `--operator-key <HEX>` (64-hex Ed25519 verifying keys), optional repeatable `--reintegration-entry <PATH>`, `--json`.                                                           |
| `verify-integrity` | `--store-path <PATH>`, `--journal-id <HEX>`, `--trust <full\|quorum>` (default `quorum`), `--json`.                                                                                                                                                                                                                                       |

## What a recipient can recheck

A reference pin identifies the selected collection inventory. Give the recipient the expected pin separately from the pack, then use `unpack --expect-pin` to reject an inventory that does not match. A pin sent only inside an untrusted pack is not an independent expectation.

The [local graph CLI fixture](https://github.com/developing-today/code/blob/main/pkgs/id/tests/graph_ranked_citation_contract.py) exercises a ranked citation selection and a clean recipient store. The recipient imports the reference pack, then queries the directed `cites` edge and recreates a byte-identical reference pack from the explicit descriptor roots. It does this after the sender store and ranking vectors have been removed. The other candidate citation is absent, and the sender refuses to export a changed top hit under the earlier pin.

This establishes reproducibility of the selected references, not the correctness of the original ranking, the publisher's authority, or the presence of source file bytes. Do not treat a pinned reference pack as a source grant.

## Canonical living specifications and CI

- **Graph CLI & core sources:** [`cli/graph.rs`](../../crates/id-cli/src/cli/graph.rs) (`GraphCommand`, 30 variants), [`commands/graph_journal.rs`](../../crates/id-cli/src/commands/graph_journal.rs), [`src/graph/mod.rs`](../../src/graph/mod.rs), and [`portable_graph.rs`](../../crates/id-core/src/portable_graph.rs).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest capability `wants` declarations, ceilings, and provider side-contracts for graph and storage scopes.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary for worlds querying or proposing graph updates (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
