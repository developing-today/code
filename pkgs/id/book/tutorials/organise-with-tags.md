# Tutorial: organise a library with tags and claims

This tutorial organises a small library of stored files with two different metadata systems that the command line keeps separate. Tags (`id tag`) are file metadata held in the node's tag store: key/value pairs attached to a file, with multiple values allowed per key. Claims (`id claim`) are statements about a subject held in the event store: a name and an optional value, in either the `shared` scope or the `local` scope. Tags answer "what did I label this file"; claims answer "what is asserted about this subject, and who else can see it". All names and values in this tutorial are toy data.

The tag family is documented in [The tag family](../reference/cli-tags.md); claims, documents, and groups are documented in [Groups, documents, claims and keys](../reference/cli-groups-identity.md). Claims live in the event store, selected by the global flag `--event-store <DIR>`, whose runtime default is the directory `events` inside the data dir.

## Step 1: store three files

```sh
id --new library put shopping.txt reading.txt photos.txt
```

Create the three files first with any content; the content does not matter for this tutorial. The command form is the one from [Tutorial: store, share and fetch a file between two nodes](share-a-file.md): `--new <NAME>` creates `.iroh/library/` once, and later commands in this tutorial reuse it with `--data-dir .iroh/library`.

## Step 2: set tags

`id tag set <FILE> <KEY> [VALUE]` attaches one value. Run it again with a different value to attach a second value under the same key; a key with no value is a key-only tag.

```sh
id --data-dir .iroh/library tag set shopping.txt kind list
id --data-dir .iroh/library tag set shopping.txt topic food
id --data-dir .iroh/library tag set reading.txt kind list
id --data-dir .iroh/library tag set reading.txt topic books
id --data-dir .iroh/library tag set photos.txt kind photo
id --data-dir .iroh/library tag set photos.txt pinned
```

The last command sets a key-only tag named `pinned` on `photos.txt`. Binary values are supported without putting raw bytes on the command line: `--value-hex <HEX>` takes a hex value, and `--value-file <PATH>` reads the value from a file (`-` reads stdin). The two flags conflict with each other and with the positional value.

## Step 3: read tags back

```sh
id --data-dir .iroh/library tag list
id --data-dir .iroh/library tag list shopping.txt
```

With a file argument, `tag list` prints that file's tags; without one, it prints tags for every file. Display defaults are literal: a non-UTF-8 value is shown as `<binary N bytes>`, and values are truncated at 256 bytes. The flags `--hex` and `--binary` change the value display, and `--no-truncate` prints full values.

## Step 4: search by tags

`id tag search` takes structured terms, and all terms must match (they are ANDed). A term is one of `key:`, `:value`, `key:value`, a `"literal"` quoted string, or a bare word matched case-insensitively across subject, key, and value.

```sh
id --data-dir .iroh/library tag search kind:list
id --data-dir .iroh/library tag search kind:list topic:books
id --data-dir .iroh/library tag search pinned
```

The first search lists `shopping.txt` and `reading.txt`. The second lists only `reading.txt`. The third lists `photos.txt`, matched on its key-only tag. The same query forms work against stored files in general search: `id search kind:list` is not a tag search — for file search by name and hash, see [File commands: put, get, find and kin](../reference/cli-files.md). Keep the two apart: `tag search` queries the tag store; `find` and `search` query file names and hashes.

## Step 5: remove a tag value

`id tag del <FILE> <KEY> [VALUE]` with a value removes that one value. Without a value it deletes every value for the key, plus the key-only tag.

```sh
id --data-dir .iroh/library tag del photos.txt pinned
id --data-dir .iroh/library tag list photos.txt
```

The list for `photos.txt` now shows `kind` with value `photo`, and no `pinned` entry.

## Step 6: set claims, shared and local

`id claim set <SUBJECT> <NAME> [VALUE]` records a claim about a subject. Unlike `id tag`, which accepts file names, `id claim` requires `<SUBJECT>` to be a 64-character hex hash (for example, a stored file's blob hash from `id list`). The default scope is `shared`. The flag `--scope <shared|local>` selects the scope explicitly, and a `local:` prefix on the name is shorthand for the local scope when `--scope` is absent.

First list the stored files to get the 64-character hex hashes of `reading.txt` and `photos.txt` (substitute them as `<READING_HASH>` and `<PHOTOS_HASH>` below):

```sh
id --data-dir .iroh/library list
```

Then record the claims against those hashes:

```sh
id --data-dir .iroh/library claim set <READING_HASH> status finished
id --data-dir .iroh/library claim set <READING_HASH> local:rating 5
id --data-dir .iroh/library claim set <PHOTOS_HASH> status unreviewed
```

Read them back and search them:

```sh
id --data-dir .iroh/library claim list <READING_HASH>
id --data-dir .iroh/library claim search status
id --data-dir .iroh/library claim search status finished
```

`claim list <SUBJECT>` prints every claim about one subject (`subject=<HASH> name=<NAME> [value=<VALUE>] author=<KEY> scope=<shared|local> event=<HASH>`). `claim search <NAME> [VALUE]` finds claims by name, optionally narrowed to one value: the first search lists both `status` claims, the second lists only the claim about `<READING_HASH>`. `id claim review` lists claims awaiting review and takes no arguments.

## Step 7: move a claim between scopes, deliberately

`id claim scope <SUBJECT> <NAME> <shared|local>` moves an existing claim. Moving a local claim to the shared scope publishes it, and that direction requires the confirmation flag `--yes`:

```sh
id --data-dir .iroh/library claim scope <READING_HASH> rating shared --yes
id --data-dir .iroh/library claim clear <PHOTOS_HASH> status
```

`claim clear <SUBJECT> <NAME>` removes a claim outright; after the second command, `claim search status` lists only the claim about `<READING_HASH>`.

## What success looks like

- `tag search kind:list` lists exactly `shopping.txt` and `reading.txt`.
- `tag list photos.txt` shows `photos.txt	kind=photo` and, after Step 5, no `pinned` entry.
- `claim list <READING_HASH>` shows `name=status value=finished` and `name=rating value=5`, with `rating` in `scope=shared` after Step 7.
- `claim search status` lists one claim: the one about `<READING_HASH>`.

## One failure shape

Omit `--yes` in Step 7:

```sh
id --data-dir .iroh/library claim scope <READING_HASH> rating shared
```

The handler refuses the move, because it would publish a local claim, and exits with code 1. The claim stays in the local scope — `claim list <READING_HASH>` still shows `scope=local` — and no partial move is recorded. Add `--yes` to confirm the publication and re-run. This refusal is the scope system's guard working as designed: a local claim never becomes shared as a side effect of a command that did not confirm publication.

## Host ABI & Capability Boundary

Guest apps consuming tagged files and scoped claims target three living Roc host ABI contracts:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (12 required + 2 optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Scheduled CI & fleet registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md), [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, 5–60 min per-job timeouts), and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`).
