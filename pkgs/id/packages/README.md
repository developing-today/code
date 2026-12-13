# Roc application libraries

The portable kit provides pure Roc modules for apps that run in more than one
host. Use a single package by itself or compose several in your app core.
A terminal, a browser, a native GUI or a service can supply the inputs. The
app's host still owns I/O, time, permissions and durable storage.

| Package | What to reach for | Modules |
| --- | --- | --- |
| [id-foundation](id-foundation/README.md) | Parse and display exact quantities, compare prices, summarize samples | Decimal, Ratio, Duration, Tokens, Summary |
| [id-interaction](id-interaction/README.md) | Decode a form, navigate controls and reveal a selection in a large list | Form, Validate, Focus, Selection, Page |
| [id-runtime](id-runtime/README.md) | Reject late results, coalesce edits, schedule work, undo changes | Request, Backoff, Debounce, Agenda, History |
| [id-scene](id-scene/README.md) | Convert pointer coordinates, cull tiles and sample animations on a fixed clock | Viewport, Camera, Grid, StepClock, Animation |
| [id-sync](id-sync/README.md) | Track remote events, resume streams, replay writes and resolve edits | LogicalClock, Register, Cursor, Outbox, Reconcile |
| [id-app-kit](id-app-kit/README.md) | Reuse the same commands and results across semantic UI, text and JSON | Commands, Panel |

The first five packages have no external imports. The app kit adds the pure
[roc-world](../examples/roc-world/package.roc) helpers and foundation. Existing
specialized packages still cover [layout](id-layout/Layout.roc),
[recurrence](id-calendar-recurrence/package.roc), [QR](id-qr/README.md),
[PDF](id-pdf/README.md), [journal records](id-journal/README.md) and games.

## Find a function

From `pkgs/id`, use the Python standard-library tool. Search matches package
names, module names, summaries and public signatures in the six packages.
An empty result returns exit code 1. Use JSON for editor integrations.

```sh
python3 scripts/roc-kit.py list
python3 scripts/roc-kit.py list undo
python3 scripts/roc-kit.py list --json U64
```

## Start an app

```sh
python3 scripts/roc-kit.py new examples/field-notes
```

The new directory contains a working one-line editor with history and a
canonical snapshot. Try `set Pick up bread`, `set Buy apples`, `undo` and
`redo`. Only the current draft is saved. Start with
[the model and update loop](../examples/roc-kit-starter/core/App.roc).
Change the inputs, results and actions together there.

Use `--target web`, `--target stdio`, `--target program` or `--target core`
to limit generation. The default writes all three adapters and the core.
The directory name becomes the app identifier and the parent must exist.
Generated manifests reference this source tree. Moving the app to a different
depth requires updating the relative imports. Generation leaves the app
roster and deployment settings alone.

On a Fleet runner in the pinned ID toolchain, build the host once per target.
The native stdio host targets Linux x86-64 musl. The web and ID world hosts
both emit Wasm and expose different interfaces.

```sh
roc test examples/field-notes/core/main.roc

bash examples/roc-stdio/build-host.sh
roc build examples/field-notes/stdio/main.roc --target=x64musl --output=field-notes
printf 'set Pick up bread\nset Buy apples\nundo\n' | ./field-notes

bash examples/roc-web-wasm/build-host.sh
roc build examples/field-notes/web/main.roc --target=wasm32 --wasm-memory=8454144 --output=field-notes-web.wasm

bash examples/roc-world/build-host.sh
roc build examples/field-notes/program/main.roc --target=wasm32 --wasm-memory=8454144 --output=field-notes-world.wasm
```

## Use a different platform

Export a relocatable source bundle. Omit all package options to include the
whole kit. Each package includes a README and an importing test package.
The `app-kit` option pulls in foundation and just the pure world modules it needs.
The bundle includes the compiler tag in `roc-version`. Bring your own platform
and compiler.

```sh
python3 scripts/roc-kit.py bundle portable --package foundation --package runtime
```

In `portable/package.roc`, declare local imports.

```roc
package [Example] {
    foundation: "./packages/id-foundation/package.roc",
    runtime: "./packages/id-runtime/package.roc",
}
```

In `portable/Example.roc`, call the public APIs.

```roc
import foundation.Duration
import runtime.History

Example := {}.{}

before = History.start(Duration.format(60), 8)
after = History.push(before, Duration.format(90))
expect History.undo(after).current == "0:01:00"
```

## Verify changes

Use the [pinned compiler](../nix/roc-version) on Fleet. Run
`roc test packages/id-scene/tests/package.roc` for one package, or
`python3 scripts/test_roc_kit.py` for the catalog, CLI failures, generated app
and relocated package consumers. The existing `bash scripts/roc-test.sh` includes
these checks and all fourteen migrated utility cores. After building their web
modules, run `node examples/roc-web-wasm/test/roc-kit.mjs` and
`node examples/roc-web-wasm/test/portions.mjs` to exercise the web ABI.

For a full adapter check, run `bash scripts/roc-kit-hosts-test.sh` in the same
Linux toolchain with Node.js and Zig. It builds a new app in a temporary
directory, compares browser and world output after each event, and checks the native transcript.
