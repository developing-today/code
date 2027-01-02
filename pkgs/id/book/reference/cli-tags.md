# The tag family

Source: `pkgs/id/crates/id-cli/src/cli/tag.rs`, `pkgs/id/crates/id-cli/src/commands/tag.rs`, `pkgs/id/crates/id-cli/src/cli/mod.rs`, `pkgs/id/crates/id-sync/src/protocol.rs`, and `pkgs/id/crates/id-store/src/tags.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/ — provenance only; this chapter is complete without following it.

`id tag` manages metadata tags: key/value pairs attached to stored files. The parent command has two aliases, `label` and `link`, so every command in this chapter also runs as `id label …` and `id link …`.

## Storage note

Tags are stored in iroh-docs CRDT documents and replicate conflict-free across peers. A tag is a triple: a subject (the file), a key, and an optional value. Multiple values can exist under one key on one file, and a key can also exist with no value at all (a key-only tag).

Tags are a different mechanism from claims. The `claim` family records signed statements about subjects in the event store; the `tag` family records file metadata in the docs store. Claims are covered in [Groups, documents, claims and keys](cli-groups-identity.md); the file commands that create the subjects tags attach to are covered in [File commands: put, get, find and kin](cli-files.md).

Display rules shared by `tag list` and `tag search`:

- A non-UTF-8 value is displayed as `<binary N bytes>` by default, where `N` is the byte count.
- `--hex` displays a non-UTF-8 value as hex (`0x...`) instead.
- `--binary` displays a non-UTF-8 value as lossy text instead.
- Values are truncated at 256 bytes (`TAG_DISPLAY_MAX_BYTES` in [`crates/id-store/src/tags.rs`](../../crates/id-store/src/tags.rs), formatted via `TagDisplayOptions` in [`crates/id-cli/src/commands/tag.rs`](../../crates/id-cli/src/commands/tag.rs)) by default; `--no-truncate` disables the truncation.

## `tag set`

```
id tag set <FILE> <KEY> [VALUE]
id tag add <FILE> <KEY> [VALUE]
```

Alias: `add`.

| Flag           | Argument | Default | Meaning                                                                                                          |
| -------------- | -------- | ------- | ---------------------------------------------------------------------------------------------------------------- |
| `--value-hex`  | `HEX`    | none    | Tag value as hex-encoded raw bytes (binary-safe). Conflicts with the positional `VALUE` and with `--value-file`. |
| `--value-file` | `PATH`   | none    | Read the raw tag value from `PATH`; `-` reads stdin. Conflicts with `--value-hex`.                               |

Behaviour notes:

- With a positional `VALUE`, the tag is `(FILE, KEY, VALUE)`. With no value from any source, the tag is key-only: `(FILE, KEY)` with no value.
- Setting a second value under an existing key adds it; multiple values per key are stored side by side. Setting a tag never removes other values of the same key.
- The value source is exactly one of: positional `VALUE`, `--value-hex`, `--value-file`, or none.

Worked example (toy data):

```
$ id put field-notes.txt
$ id tag set field-notes.txt priority high
tag set: field-notes.txt [priority=high]
$ id tag set field-notes.txt pinned
tag set: field-notes.txt [pinned]
$ printf '\x01\x02' > sig.bin
$ id tag set field-notes.txt marker --value-file sig.bin
tag set: field-notes.txt [marker=<binary 2 bytes>]
$ id tag list field-notes.txt
field-notes.txt	priority=high
field-notes.txt	pinned
field-notes.txt	marker=<binary 2 bytes>
3 tag(s)
```

Failure shapes: `--value-hex` together with a positional value or with `--value-file` is a clap conflict (exit 2). Missing `FILE` or `KEY` positionals are clap errors (exit 2). Handler errors exit 1 under the process-wide rules in [The id command line](cli.md): `set` writes directly to `TagStore` (`MetaRequest::SetTag`) without requiring `FILE` to already exist in the blob store, but refuses the reserved archive-reference keys `archive.rename`, `archive.replace`, and `archive.owner` (`archive reference tags are reserved`, exit 1).

## `tag del`

```
id tag del <FILE> <KEY> [VALUE]
```

Aliases: `rm`, `remove`, `rem`, `delete`, `unset`.

| Flag          | Argument | Default | Meaning                                                                                    |
| ------------- | -------- | ------- | ------------------------------------------------------------------------------------------ |
| `--value-hex` | `HEX`    | none    | Specific value to remove, as hex-encoded raw bytes. Conflicts with the positional `VALUE`. |

Behaviour notes:

- With a value (positional or `--value-hex`), `del` removes exactly that `(KEY, VALUE)` pair from the file.
- With no value, `del` removes every value stored under the key, plus the key-only tag for that key if one exists.

Worked example (toy data):

```
$ id tag set field-notes.txt priority high
tag set: field-notes.txt [priority=high]
$ id tag set field-notes.txt priority low
tag set: field-notes.txt [priority=low]
$ id tag del field-notes.txt priority high
tag deleted: field-notes.txt [priority] (1 removed)
$ id tag list field-notes.txt
field-notes.txt	priority=low
1 tag(s)
$ id tag del field-notes.txt priority
tag deleted: field-notes.txt [priority] (1 removed)
$ id tag list field-notes.txt
(no tags for field-notes.txt)
```

The first `del` removes only `priority=high` and leaves `priority=low`. The second, with no value, removes the key entirely.

Failure shapes: `--value-hex` together with a positional value is a clap conflict (exit 2). Missing `FILE` or `KEY` positionals are clap errors (exit 2). Handler errors exit 1 under the process-wide rules in [The id command line](cli.md), including deleting when no matching tag exists (`no matching tag: <FILE> [<KEY>]`) or attempting to delete a reserved archive-reference key (`archive.rename`, `archive.replace`, `archive.owner` — `archive reference tags are reserved`).

## `tag list`

```
id tag list [FILE]
id tag ls [FILE]
```

Alias: `ls`.

| Flag            | Argument      | Default | Meaning                                                                  |
| --------------- | ------------- | ------- | ------------------------------------------------------------------------ |
| `--hex`         | none (switch) | off     | Show non-UTF-8 values as hex (`0x...`) instead of `<binary N bytes>`.    |
| `--binary`      | none (switch) | off     | Show non-UTF-8 values as lossy text instead of `<binary N bytes>`.       |
| `--no-truncate` | none (switch) | off     | Do not truncate long values; the display default truncates at 256 bytes. |

Behaviour notes:

- With `FILE`, lists the tags on that file. Without `FILE`, lists all tags in the store.
- The `ls` alias belongs to `tag list` itself. It does not extend to the top-level `list` command, which has no `ls` alias (discrepancy CLI-1, covered in [File commands: put, get, find and kin](cli-files.md)).

Worked example (toy data):

```
$ id tag list
field-notes.txt	priority=high
field-notes.txt	pinned
2 tag(s)
$ id tag ls field-notes.txt
field-notes.txt	priority=high
field-notes.txt	pinned
2 tag(s)
```

Each tag prints as `<subject>\t<key>=<value>` (or `<subject>\t<key>` when key-only), followed by `<N> tag(s)`. An empty result prints `(no tags)` (or `(no tags for <file>)` when `FILE` is supplied) and exits 0.

Failure shapes: when no tags exist, `tag list` prints `(no tags for <FILE>)` (with `FILE`) or `(no tags)` (without `FILE`) on stdout and exits 0. Handler errors exit 1 under the process-wide rules in [The id command line](cli.md). The display flags never change what is stored; they change only the rendering of non-UTF-8 and long values.

## `tag search`

```
id tag search <QUERY>...
id tag find <QUERY>...
```

Alias: `find`. At least one query term is required.

| Flag            | Argument      | Default | Meaning                                                                  |
| --------------- | ------------- | ------- | ------------------------------------------------------------------------ |
| `--hex`         | none (switch) | off     | Show non-UTF-8 values as hex (`0x...`) instead of `<binary N bytes>`.    |
| `--binary`      | none (switch) | off     | Show non-UTF-8 values as lossy text instead of `<binary N bytes>`.       |
| `--no-truncate` | none (switch) | off     | Do not truncate long values; the display default truncates at 256 bytes. |

Behaviour notes — the structured query syntax. Each query term takes one of five forms:

| Term form   | Matches                                                                  |
| ----------- | ------------------------------------------------------------------------ |
| `key:`      | Tags whose key is `key` (any value, or key-only).                        |
| `:value`    | Tags whose value is `value` (any key).                                   |
| `key:value` | Tags with exactly that key and that value.                               |
| `"literal"` | Tags where the literal text occurs in any field (subject, key or value). |
| `bare`      | Case-insensitive search across subject, key and value.                   |

- Multiple terms are ANDed: a tag must satisfy every term to be returned.
- Quoted strings are accepted in the key and value positions of a `key:value` term: `"key:":":value"` matches the key `key:` with the value `:value`.

Worked example (toy data):

```
$ id tag search priority:
field-notes.txt	priority=high
1 tag(s)
$ id tag search :high
field-notes.txt	priority=high
1 tag(s)
$ id tag search priority:high
field-notes.txt	priority=high
1 tag(s)
$ id tag search "field-notes"
field-notes.txt	priority=high
field-notes.txt	pinned
2 tag(s)
$ id tag search priority pinned
(no matching tags)
```

The last search returns nothing: `priority` and `pinned` are separate tags on the file, and ANDed terms must all be satisfied by one tag.

Failure shapes: running `tag search` with no query term is a clap error (exit 2), because the parser requires at least one term. A search that matches nothing prints `(no matching tags)` and exits 0 (unlike the file search family, which fails on no matches; see [File commands: put, get, find and kin](cli-files.md)).

## Exit behaviour for this chapter

All commands in this chapter follow the process-wide rules in [The id command line](cli.md): success exits 0, a handler error prints `Error: <message>` on stderr and exits 1, and a clap parse error (missing required argument, conflicting value sources) exits 2.

## Canonical living specifications and CI

- **Tag CLI & store sources:** [`cli/tag.rs`](../../crates/id-cli/src/cli/tag.rs) (`TagCommand`), [`cli/mod.rs`](../../crates/id-cli/src/cli/mod.rs) (`Command::Tag` aliases `["label", "link"]`, `Command::MigrateTags`), [`commands/tag.rs`](../../crates/id-cli/src/commands/tag.rs) (`TagDisplayOptions`, `hex_decode`, `MetaClient::open`), and [`id-store/src/tags.rs`](../../crates/id-store/src/tags.rs) (`TAG_DISPLAY_MAX_BYTES = 256`).
- **Wants and capability protocol:** [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) specifies guest capability `wants` declarations and provider side-contracts for metadata/tag access.
- **Plaza Host ABI v1:** [`ABI.md`](../../examples/roc-world/ABI.md) defines the Roc guest/host ABI boundary for worlds reading or attaching file metadata (`16` `plaza_*` exports plus linear `memory`, `plaza_abi_version() -> 1`, and paired startup profile getters `plaza_compiler_dialect_version() -> 1` (`roc-v1`) and `plaza_state_codec_version() -> 1` (`utf8-text-v1`)).
- **Web Wasm & native stdio ABIs:** [`roc-web-wasm/ABI.md`](../../examples/roc-web-wasm/ABI.md) defines the browser Wasm ABI v1 (`14` `web_*` exports plus linear `memory`, `web_abi_version() -> 1`, with `12` required exports and `2` optional diagnostic exports `web_error_ptr`/`web_error_len`), and [`roc-stdio/platform.roc`](../../examples/roc-stdio/platform.roc) defines the native `x64musl` and `arm64musl` 3-callback stdio platform (`roc_init`, `roc_update`, `roc_view`).
- **CI & schedule registry:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks the scheduled check inventory, including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (daily at `41 8 * * *` UTC plus `workflow_dispatch`, `5`–`60` minute per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (daily at `17 7 * * *` UTC plus `workflow_dispatch`).
- **Patch-series exchange:** [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md) governs how doc and code patch series are produced, audited, and exchanged.
