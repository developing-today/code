# The graph family: portable graph collections

Source: `pkgs/id/crates/id-cli/src/cli/graph.rs`, `pkgs/id/crates/id-cli/src/cli/mod.rs`, `pkgs/id/src/graph/mod.rs` and `pkgs/id/crates/id-core/src/portable_graph.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/ — provenance only; this chapter is complete without following it.

`id graph` works on portable graph collections: descriptors, files and links addressed by content ID, held in one private collection directory the host names explicitly. It defines one top-level command with 25 leaf commands: the original 24 landed across #24388, peer-sync (#24458), federated (#24500), expression (#24532) and indexed-namespace (#24588), and `query-ir` added direct `GraphIndex` execution. The library underneath is the facade's `graph` module (the portable local graph host) over `id_core::portable_graph` (portable graph descriptors and graph-pack bytes, without storage or network access); see [The id facade crate](../library/facade.md) and [The crates](../library/crates.md).

The discipline is host-selected scope: a store represents one caller-authorized scope, and a graph plan can add descriptors within it but cannot select a store, read a file or fetch bytes. Only the host supplies paths to the separate transfer methods. Pure evaluation (`eval`, `snapshot`) needs no store at all.

## Syntax

```
id graph [--store <DIR>] [--inline <BYTES>] <COMMAND>
```

| Flag       | Argument | Default | Meaning                                                                                          |
| ---------- | -------- | ------- | ------------------------------------------------------------------------------------------------ |
| `--store`  | `DIR`    | none    | Private graph collection directory. Commands other than pure evaluation use the directory named here. |
| `--inline` | `BYTES`  | `4096`  | Inline payload threshold in bytes. Zero stores nonempty files in the bucket.                    |

## The 25 leaf commands

| Command          | What it does                                                                                          |
| ---------------- | ----------------------------------------------------------------------------------------------------- |
| `eval`           | Evaluate an explicit snapshot and app operations from JSON on stdin, without storage.                 |
| `apply`          | Apply an app proposal from stdin as a single transaction.                                             |
| `snapshot`       | Print a JSON descriptor map for pure evaluation.                                                      |
| `show <ID>`      | Inspect a descriptor and its direct assertions.                                                       |
| `node <NAMESPACE> <NAME>` | Create or recover the stable ID of a named graph node.                                       |
| `add <PATH>`     | Add local bytes and a file descriptor (`--label`, repeatable `--source`, `--format` one of bytes, text, json or record). |
| `ref <HASH> <LABEL>` | Register a known hash and source labels without the file (`--size`, repeatable `--source`, `--format`). |
| `hydrate <HASH> <PATH>` | Verify bytes and fill all local descriptors referencing a hash.                                |
| `get <ID> <PATH>` | Copy verified file bytes to a new path.                                                              |
| `link <FROM> <RELATION> <TO>` | Create a directed or symmetric link between descriptors, including other links (`--note`, `--undirected`). |
| `property <SUBJECT> <KEY> <VALUE>` | Annotate a descriptor with a typed assertion (a JSON string, boolean or safe integer). |
| `match <PATTERN>` | Match nodes, links and cycles with filters, projections, ordering and aggregates (repeatable `--also` joins another local collection read-only, up to seven). |
| `path <FROM> <TO>` | Find a shortest path; set both IDs equal to find a non-empty cycle (`--relation` repeatable up to sixteen, `--direction` one of out, in, either or undirected, `--max-hops` 1–64, default 16, repeatable `--also` up to seven). |
| `query`          | Read a structured JSON graph query from stdin (repeatable `--also`, as for `match`).                 |
| `query-ir`       | Execute a `GraphQueryIR` or `GraphJoinIR` JSON spec directly against a persistent `redb` `GraphIndex` (`--index` required, `--query` optional file or stdin, repeatable `--allow-graph` or `--allow-all-graphs`, `--policy-epoch` default 0, `--limit` 1–1000, `--cursor`, `--sort-by` / `--sort-dir` `asc`/`desc` and `--max-intermediate-rows` for `kind="join"`, `--max-steps` default 1,000,000, `--low-disclosure`). |
| `federate`       | Run a signed query across local and explicitly trusted remote collections, under a trusted local JSON route policy (`--policy`; `--match`, `--split`, `--direct`, `--replicate`, `--fanout` 1–8 default 4, `--timeout` 1–120 s default 30, `--relay`, `--explain`). |
| `query-host`     | Serve a bounded number of signed graph queries or act as a forwarding peer (`--policy`, `--ticket`, `--requests` 1–4096 default 32, `--timeout` 1–86400 s default 300, `--relay`). |
| `bind <PATH> <TARGET>` | Sign a name with this device's Iroh identity, advancing its generation (`--replace` confirms all the local heads to replace, required for conflicts). |
| `resolve <PATH>` | Resolve an exact name with explicitly ordered owner fallback (repeatable `--owner`, required).       |
| `names`          | List current signed heads in one owner's Willow area (`--owner`, with `--name` or `--prefix`, `--since`/`--before`, and `--limit`/`--after` paging of 1–1000 paths). |
| `offer`          | Offer one pinned graph selection to an authenticated Iroh recipient (same selection flags as `share`: repeatable `--root`, `--match`, or `--owner` with `--name`/`--prefix` and optional `--since`/`--before`, plus `--aliases`, `--properties` or repeatable `--key`, and `--expect-pin`; recipient `--peer` or `--group` with `--events`, `--ticket`, and transfer options `--content`, `--relay`, `--timeout` 1–3600 s default 120). |
| `fetch <TICKET>` | Fetch a pinned selection from a single trusted ticket and sender, and optionally repair missing content (`--from`, `--max-bytes` default 64 MiB, plus the transfer options). |
| `share`          | Preview an explicit selection, or export its verified pack (selection by repeatable `--root`, `--match`, or `--owner` with `--name`/`--prefix` and optional `--since`/`--before`, plus `--aliases`, `--properties` or repeatable `--key`, and `--expect-pin`; `--pack` writes the pack, `--full` requires `--pack` to include source bytes, `--requested` requires `--pack` and `--full` to satisfy a scoped request). No implicit whole-store export. |
| `missing`        | Request missing or damaged content for one reference pack (`--pack`).                                 |
| `unpack <PATH>`  | Merge a verified pack without removing existing local data (`--expect-pin` verifies a trusted reference pin, or `--requested` requires a full reply to a saved request). |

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
- `fetch` trusts exactly one ticket and one expected sender (`--from`); a selection arriving from anyone else is not imported.

## What a recipient can recheck

A reference pin identifies the selected collection inventory. Give the recipient the expected pin separately from the pack, then use `unpack --expect-pin` to reject an inventory that does not match. A pin sent only inside an untrusted pack is not an independent expectation.

The [local graph CLI fixture](https://github.com/developing-today/code/blob/main/pkgs/id/tests/graph_ranked_citation_contract.py) exercises a ranked citation selection and a clean recipient store. The recipient imports the reference pack, then queries the directed `cites` edge and recreates a byte-identical reference pack from the explicit descriptor roots. It does this after the sender store and ranking vectors have been removed. The other candidate citation is absent, and the sender refuses to export a changed top hit under the earlier pin.

This establishes reproducibility of the selected references, not the correctness of the original ranking, the publisher's authority, or the presence of source file bytes. Do not treat a pinned reference pack as a source grant.
