# World commands: administering and verifying

Source: `pkgs/id/crates/id-cli/src/cli/world.rs` under https://github.com/developing-today/code/blob/main/pkgs/id/crates/id-cli/src/cli/world.rs — provenance only; this chapter is complete without following it.

This chapter is the operator side of `id world`: changing a live world's capabilities, profile, isolation and file scope; diagnosing a setup; reconciling a world to a `world.toml`; checking sessions against the shell contract; recording, replaying and verifying fixtures offline; replicating a world durably; creating worlds; and managing a world directory's journal file. The participant side is in [World commands: joining and playing](cli-worlds.md).

The common per-command flags — `<NODE>`, `--admin-token` (environment fallback `ID_WORLD_ADMIN_TOKEN`), `--capability` (environment fallback `ID_WORLD_CAPABILITY`), `--world` (environment fallback `ID_WORLD`), `--addr` and `--no-relay` — are stated once in [World commands: joining and playing](cli-worlds.md) and are not repeated in the tables below. Each table below lists the flags specific to the command, plus its credential requirement where that is the point of the command.

Exit behaviour, all commands in this chapter unless a command states otherwise: success exits `0`; a handler error prints `Error: <message>` to stderr and exits `1`; a clap parse error prints the error and usage to stderr and exits `2`. Three commands define their own non-zero behaviour in source and state it in their sections: `doctor`, `journal check`, and the offline pair `replay` / `verify`. `measure` and `contract` also narrow their failure conditions, stated in their sections.

Feature gating follows [World commands: joining and playing](cli-worlds.md): all world command variants remain in the parser. Without `world-state`, dispatch reports `this build has no world-state support`, exit `1`. Without `sandbox-exec`, execution commands such as `measure`, `replay`, and `verify` remain visible but return an execution-unavailable error, exit `1`; journal inspection and backup stay available in a state-only build.

The toy host used in the examples is the invented node ID `0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef`. Token and capability values in examples (`toy-cap-0001` and similar) are invented toy credentials; real values are never printed by these commands and are named, never valued, in this chapter.

## `caps` (grant, revoke and ceiling changes)

Changes a world's capabilities. The read form is in [World commands: joining and playing](cli-worlds.md).

```
id world caps <NODE> [--grant <CAP>]... [--revoke <CAP>]... [--ceiling <CAPS>] [--admin-token <TOKEN>]
```

| Flag            | Argument                                        | Default                        | Meaning                                                                               |
| --------------- | ----------------------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters                               | required                       | The host's node ID.                                                                   |
| `--grant`       | capability name                                 | — (none)                       | Capability to grant; repeatable. `*` grants the whole catalog.                        |
| `--revoke`      | capability name                                 | — (none)                       | Capability to revoke; repeatable.                                                     |
| `--ceiling`     | capability names, comma-separated or repeatable | — (none)                       | Capability ceiling to set. Only known capabilities; `*` is not accepted in a ceiling. |
| `--admin-token` | token                                           | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. Required for any change.                                     |
| `--capability`  | capability string                               | — (env `ID_WORLD_CAPABILITY`)  | A guest capability. Sufficient for reading; never sufficient for a change.            |

Behaviour: any of `--grant`, `--revoke` or `--ceiling` turns the invocation into a change, and a change needs the admin token. A guest capability alone cannot change anything. The background model is in [Capabilities, ceilings and providers](../concepts/capabilities.md).

Example — grant one toy capability, revoke another, and set a two-capability ceiling:

```
$ id world caps 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --grant toy.cap.read --revoke toy.cap.write \
    --ceiling toy.cap.read,toy.cap.chat
```

Failures: a change attempted without the admin token, or with only a guest capability, is refused, exit `1`. An unknown capability name in `--ceiling`, or `*` in `--ceiling`, is refused, exit `1`.

## `profile` (limit writes)

Persists a world's requested execution profile bounds. The read form is in [World commands: joining and playing](cli-worlds.md).

```
id world profile <NODE> [--wasm-fuel <N>] [--wasm-memory-bytes <N>] [...] [--admin-token <TOKEN>]
```

| Flag                        | Argument               | Default                        | Meaning                                                                             |
| --------------------------- | ---------------------- | ------------------------------ | ----------------------------------------------------------------------------------- |
| `<NODE>`                    | 64 hex characters      | required                       | The host's node ID.                                                                 |
| `--wasm-fuel`               | integer                | — (none)                       | Requested Wasm fuel limit per transaction/event. Visible alias: `--fuel`.           |
| `--wasm-memory-bytes`       | integer (bytes)        | — (none)                       | Requested Wasm linear memory in bytes. Visible alias: `--wasm-memory`.              |
| `--wasm-message-bytes`      | integer (bytes)        | — (none)                       | Requested Wasm message payload limit in bytes. Visible alias: `--wasm-message`.     |
| `--native-memory-bytes`     | integer (bytes)        | — (none)                       | Requested native address-space cap in bytes. Visible alias: `--native-memory`.      |
| `--native-cpu-seconds`      | integer (seconds)      | — (none)                       | Requested native CPU cap in seconds. Visible alias: `--native-cpu`.                 |
| `--native-call-deadline-ms` | integer (milliseconds) | — (none)                       | Requested native call deadline in milliseconds. Visible alias: `--native-deadline`. |
| `--admin-token`             | token                  | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. Required when any limit flag is given.                     |

Behaviour: giving any limit flag persists the new profile and requires the admin token. Giving none prints the current persisted profile (the read form). The limit flags take bytes, seconds and milliseconds as raw integers; contrast the serve-side runtime flags in [serve and publications](cli-serve.md), which take MiB and KiB units.

Example — set a toy fuel limit using the short alias:

```
$ id world profile 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --fuel 5000000
```

Failures: a limit flag without the admin token is refused, exit `1`.

## `presentation`

Shows or replaces a world's presentation policy: whether user-uploaded art renders, the richest rung the world draws, which filters and shaders are allowed, and the world's own fallback art.

```
id world presentation <NODE> [--set <FILE> --admin-token <TOKEN>]
```

| Flag            | Argument          | Default                        | Meaning                                                                                     |
| --------------- | ----------------- | ------------------------------ | ------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                                                         |
| `--set`         | file path (JSON)  | — (none)                       | Replace the policy with the one in this file. A duplicated key or unknown field is refused. |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. Required with `--set`.                                             |

Behaviour: without `--set` it prints the current policy, and needs no token, because the policy is public before anyone joins. With `--set` the host checks the policy, journals it and applies it at once. An empty file object `{}` is the default policy, which denies user shaders and disguise filters.

Example: stop rendering user uploads and draw nothing richer than tiles.

```
$ cat presentation.json
{"assets": {"user_uploads": "deny", "max_rung": "tileset"}}
$ id world presentation 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --set presentation.json
```

Failures: `--set` without the admin token, a malformed file or a wrong admin token is refused, exit `1`.

## `doctor`

Diagnoses a broken world setup and prints the fix for each problem. It takes no `<NODE>`: every check is local.

```
id world doctor [OPTIONS]
```

| Flag         | Argument                                        | Default                                                   | Meaning                                                                                                                                                                           |
| ------------ | ----------------------------------------------- | --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--roc-bin`  | binary                                          | `ID_ROC_BIN`, then the pinned nightly, then `roc` on PATH | Roc compiler binary to check. Environment fallback: `ID_ROC_BIN`.                                                                                                                 |
| `--platform` | directory                                       | `ID_ROC_PLATFORM`, or `./examples/roc-world`              | World platform directory to check. Environment fallback: `ID_ROC_PLATFORM`.                                                                                                       |
| `--journal`  | file path                                       | — (none)                                                  | World journal (`journal.jsonl`) to check for format errors.                                                                                                                       |
| `--ceiling`  | capability names, comma-separated or repeatable | — (none)                                                  | Capability ceiling to check. Only known capabilities, no `*`. Without it, the ceiling check reports that none is configured.                                                      |
| `--profile`  | file path (JSON)                                | — (none)                                                  | Execution profile to check, as a JSON file whose fields are the execution-profile bounds, e.g. `{"wasm_fuel": 0}`. Without it, the profile check reports that none is configured. |
| `--json`     | switch                                          | off                                                       | Print one machine-readable report instead of text.                                                                                                                                |

Behaviour: checks the Roc toolchain, the platform build, the capability ceiling, the execution profile, the journal format and the clock. Each problem is printed with its fix.

Exit behaviour, defined in source: `doctor` exits non-zero only when a check FAILs. A warning does not fail the command.

Example:

```
$ id world doctor --journal ./toy-world-dir/journal.jsonl --json
```

Failures: a FAIL check exits `1`. Warnings alone exit `0`.

## `diff`

Shows the drift between a `world.toml` file and a live world. Read-only: it changes nothing on the host.

```
id world diff <NODE> --file <FILE> --capability <CAP>
```

| Flag           | Argument          | Default                              | Meaning                                                                                              |
| -------------- | ----------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `<NODE>`       | 64 hex characters | required                             | The host's node ID.                                                                                  |
| `--file`       | file path         | required                             | Path to the `world.toml` to compare against.                                                         |
| `--capability` | capability string | required (env `ID_WORLD_CAPABILITY`) | A guest capability, enough to read the world. No admin token is needed or accepted for this command. |

Behaviour: prints the drift report and stays informational: drift alone does not fail the command. If the manifest's plan is one an `apply` would refuse (the schedule-horizon check), `diff` prints ``warning: `world apply` would refuse this manifest: <error>`` to stderr and still exits `0`.

Example:

```
$ id world diff 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --file ./toy-world.toml --capability toy-cap-0001
```

Failures: a missing or malformed `world.toml` fails the command, exit `1`. An invalid capability is refused by the host, exit `1`. Drift itself is not a failure.

## `apply`

Reconciles a live world to a `world.toml`. Idempotent and journaled by the host.

```
id world apply <NODE> --file <FILE> --admin-token <TOKEN> --capability <CAP> [--dry-run]
```

| Flag            | Argument          | Default                               | Meaning                                                                                                                |
| --------------- | ----------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                              | The host's node ID.                                                                                                    |
| `--file`        | file path         | required                              | Path to the `world.toml` to apply.                                                                                     |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                               |
| `--capability`  | capability string | required (env `ID_WORLD_CAPABILITY`)  | A guest capability, used to read the current state. Applying reads before it writes, so both credentials are required. |
| `--dry-run`     | switch            | off                                   | Print the plan only; change nothing.                                                                                   |

Behaviour: prints the plan and applies it. Every step — module install, grants, ceiling, profile, presentation policy, schedules — is applied through the admin operations and journaled by the host. When the plan is empty the command prints `no drift` and changes nothing. A full apply prints `applied <N> step(s)`; a partial apply prints `applied <N> of <M> step(s); the rest were reported but not applied`. With `--dry-run` it prints the plan and then `dry run: nothing changed`. Before any step runs, the plan passes the schedule-horizon check: a plan that fails it is refused whole, so no partial apply happens on that account.

A `[presentation]` table sets the world's presentation policy, in the same shape `id world presentation --set` takes. Leaving the table out leaves the live policy alone. A present table replaces the policy whole, and its omitted fields take their defaults, so an empty `[presentation]` resets a changed policy:

```toml
[presentation.assets]
user_uploads = "deny"
max_rung = "tileset"
```

Example — preview, then apply, a toy manifest:

```
$ id world apply 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --file ./toy-world.toml --capability toy-cap-0001 --dry-run
$ id world apply 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --file ./toy-world.toml --capability toy-cap-0001
```

Failures: omitting either credential is refused, exit `1`. A plan that fails the schedule-horizon check is refused before any step runs, exit `1`, with no partial apply.

## `contract`

Prints the versioned shell contract — the frame protocol every shell speaks — or checks a recorded session against it. It takes no `<NODE>`.

```
id world contract [--check <FILE> | --check-suite <FILE> [--json]]
```

| Flag            | Argument  | Default  | Meaning                                                                                                                                                                                                                                                              |
| --------------- | --------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--check`       | file path | — (none) | Transcript to check. `-` reads stdin. Without `--check` or `--check-suite`, the command prints the shell contract itself. Conflicts with `--check-suite`.                                                                                                            |
| `--check-suite` | file path | — (none) | Suite manifest to run: every shell's capability statement and recorded session, checked in one pass. `shell-suite` is the compatible first-party format; `id-shell-conformance-suite` opts into the strict external-author profile. Conflicts with `--check`.        |
| `--json`        | —         | off      | With `--check-suite`, emit a versioned `id-shell-conformance-report` JSON object. It binds the manifest bytes, embedded contract bytes and revision, each shell's declared artifact, target, capability statement and exclusions, and each recorded session's bytes. |

Behaviour: a transcript has one JSON object per line, of the form `{"from": "client"|"server", "frame": {...}}`. The check prints each violation.

Exit behaviour: the command fails, exit `1`, if there is any violation under `--check`, or if any shell fails under `--check-suite`. With `--json`, an unrecorded session also makes the run fail after the JSON report is written to stdout. Printing the contract with no flags exits `0`.

Example — check a toy recorded session from stdin:

```
$ cat ./toy-session.jsonl | id world contract --check -
```

Failures: `--check` together with `--check-suite` is a clap error, exit `2`. A malformed transcript fails the check, exit `1`.

The JSON report follows [`shell-conformance-report.v1.schema.json`](../../contract/shell-conformance-report.v1.schema.json), schema version 1. Its `kit.source_digest` identifies the
checker and contract-validation source, and `contract.digest`, `manifest.digest`
and each recorded-session `evidence.blake3` are BLAKE3 hashes of the exact bytes
read. Each shell entry has one `checks` item with `outcome`, `recorded`, frame
count and failures. The outcome is `unrecorded` when a shell has no session.
Artifact, target, statement and exclusions are copied from
that shell's manifest entry; the manifest digest binds those declarations. An
unrecorded session has `evidence: null` and is reported as unrecorded by the
check result. This transcript report does not claim that rendering or an entire
live workflow was exercised.

Example — emit the evidence-bound report:

```
$ id world contract --check-suite ./suite.json --json > report.json
```

External authors should use `suite: "id-shell-conformance-suite"`, version `1`,
as described by [`shell-conformance-suite.v1.schema.json`](../../contract/shell-conformance-suite.v1.schema.json).
The manifest pins the runner's embedded contract with its exact `version`,
`revision` and `digest` (`blake3:<64 lowercase hex digits>`). Each shell entry
requires an artifact name, version and BLAKE3 digest plus a target triple;
unknown fields in the profile and capability statement are errors. Relative
`session` and `workflow_evidence` paths resolve from the manifest's directory.
The workflow evidence document follows
[`workflow-evidence.v1.schema.json`](../../contract/workflow-evidence.v1.schema.json).
The JSON report records its digest and one `unverified` outcome per behavioral
case. A transcript PASS does not execute or certify those behaviors; use the
independent test references in the evidence document. The copyable example is
[`contract/examples/public-shell/`](../../contract/examples/public-shell/README.md).
This profile reuses the shipped checker; it does not add wire frames or change
the rule that shells ignore unknown server frames.
The permissive first-party `shell-suite` format reports `profile: "legacy"` and
is not public certification evidence.

### Listing a shell

A shell author lists a shell by publishing a
[`shell-listing.v1.schema.json`](../../contract/shell-listing.v1.schema.json)
document as the payload of a signed program bundle with the
`id-shell-listing-v1` category, on any program registry. The bundle's author
key is the publisher, and the listing names the artifact and its digest, the
source and licence, the targets, the exact contract pin, the capability
statement and exclusions, and the digests of the strict-profile reports behind
it. `id_worlds::shell_listing::inspect` is the reader's check. It shows a
listing as currently compatible only when the reader trusts the publisher, the
pin matches the reader's own contract, every cited report was fetched, matches
the listing's artifact, target and statement and passed, and a registry was
seen listing it within the reader's freshness window. A report carried in a
listing is the publisher's self-report. A listing is discovery metadata: it is
never downloaded and run, it grants no world or device authority, and
delisting on one registry does not remove an installed shell. The example is
[`contract/examples/public-shell/listing/`](../../contract/examples/public-shell/listing/listing.json).

Three subcommands of one top-level command work these listings from files on
this machine:

```
id shell-listing publish <LISTING> --key-file <FILE> --version <N> --out <BUNDLE> [--gallery <DIR>]
id shell-listing inspect <BUNDLE> [--trust-key <HEX>]... [--report <FILE>]... [--verifier-key <HEX>]... [--verification <FILE>]... [--gallery <DIR>] [--max-age <DURATION>] [--json]
id shell-listing attest <BUNDLE> --report <FILE> --key-file <FILE> --version <N> --out <BUNDLE> [--gallery <DIR>]
```

`publish` checks the listing document against the profile, signs it with the
key in `--key-file` (created on first use; its public half is the publisher),
writes the bundle to `--out`, and with `--gallery` also publishes it into that
gallery directory. It prints one JSON object: the publisher, the bundle's name,
version and content hash, and whether the gallery lists it. A listing that
breaks the profile is refused and nothing is written.

`inspect` verifies the bundle and prints the reader's conclusion: the
publisher's standing against the `--trust-key` keys, the contract pin against
this binary's contract, the cited reports among the `--report` files, and, with
`--gallery`, whether that gallery lists the bundle now. The last line says
whether the listing may be shown as currently compatible, which needs all four
and an observation no older than `--max-age` (default `1h`). Without
`--gallery` the bundle is only a local file, so it is never shown as current.
`--json` prints the same as one object. Neither command contacts a host, and
`inspect` changes nothing.

`attest` is the verifier's side. A verifier that ran the conformance suite
itself signs, with its own key, a verification
([`shell-verification.v1.schema.json`](../../contract/shell-verification.v1.schema.json))
naming the listed artifact, the contract pin and the digest of the report its
run produced. Reports carry no time or machine fields, so a faithful
reproduction has the publisher's digest. The report must be one the listing
cites, about the listed artifact, and passing, or nothing is signed. The
verification is a program bundle with the `id-shell-verification-v1` category
and travels on any registry as a listing does. `inspect` reports the evidence as
`reproduced`, naming the verifiers, only when a `--verifier-key` verifier other
than the listing's own publisher verified every cited report. Otherwise passing
evidence stays `self-reported`, and a verification never turns failing or
missing evidence into passing.

## `preflight`

Previews a saved preflight manifest for the CLI terminal (`BuiltinSurface::CliTerminal`), offline. No host is contacted and no world is joined (`crates/id-cli/src/commands/world/preflight.rs`).

```
id world preflight --manifest <FILE> [--expect-manifest-digest <HEX>] [--json]
```

| Flag                       | Argument      | Default  | Meaning                                                                                                                    |
| -------------------------- | ------------- | -------- | -------------------------------------------------------------------------------------------------------------------------- |
| `--manifest`               | file path     | required | Local canonical JSON preflight manifest to validate (bounded by `MAX_PREFLIGHT_MANIFEST_BYTES`) and display.               |
| `--expect-manifest-digest` | 64-hex string | — (none) | Expected lowercase 64-character hexadecimal BLAKE3 digest of the saved manifest; exits nonzero if malformed or mismatched. |
| `--json`                   | flag          | off      | Emit one JSON report instead of the text parity card; no live checks are performed.                                        |

In text mode, the output starts with `Offline parity preview (no live host, release trust, or admission check)` followed by the rendered CLI terminal parity card. In `--json` mode, it prints one JSON object with `schema_version` (`1`), `world_id`, `manifest_digest`, `surface`, `verification` (`"local_manifest_integrity"`), `live_checks_performed` (`false`), and `parity_card`.

## `measure`

Measures a compiled `.wasm` world program's fuel use, offline. No host is contacted. It requires `sandbox-exec`; a state-only build keeps the command visible and reports execution unavailable.

```
id world measure --module <FILE> [OPTIONS]
```

| Flag       | Argument   | Default  | Meaning                                                                                                                                                                                                                                                                                         |
| ---------- | ---------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--module` | file path  | required | Wasm module built for the `id` Roc world ABI ([Plaza ABI v1](../../examples/roc-world/ABI.md): 16 `plaza_*` exports for [`platform.roc`](../../examples/roc-world/platform.roc) or 15 `plaza_*` exports for capability-free [`platform-pure.roc`](../../examples/roc-world/platform-pure.roc)). |
| `--seed`   | integer    | `1`      | Deterministic seed supplied to the guest initializer.                                                                                                                                                                                                                                           |
| `--input`  | hex string | — (none) | Event to apply as participant 1, hex-encoded; repeatable, in order.                                                                                                                                                                                                                             |
| `--width`  | integer    | — (none) | Viewport width for the `layout` call. Requires `--height`.                                                                                                                                                                                                                                      |
| `--height` | integer    | — (none) | Viewport height for the `layout` call. Requires `--width`.                                                                                                                                                                                                                                      |

Behaviour: compiles the module with the default limits (verifying v1 startup admission via `plaza_abi_version` and optional `plaza_compiler_dialect_version` / `plaza_state_codec_version`; see [`ABI.md`](../../examples/roc-world/ABI.md)), runs `view`, then optional exports when present — `layout` (with `--width`/`--height`), `records`, `wants` (omitted by `platform-pure.roc`), and `snapshot` — then each `--input` as participant 1 followed by a `view`. It prints one JSON object with, per call kind, the calls made, total and worst fuel, and the worst call as a percent of the fuel limit.

Exit behaviour: non-zero only if the module fails to compile or a call traps.

Example:

```
$ id world measure --module ./toy-world.wasm --width 80 --height 24
```

Failures: `--width` without `--height` (or the reverse) is a clap error, exit `2`. A module that fails to compile, or a call that traps, exits `1`. Without `sandbox-exec`, the visible subcommand returns an execution-unavailable error, exit `1`.

## `logs`

Tails a world's recent events, bounded by retention and a deadline.

```
id world logs <NODE> --capability <CAP> [OPTIONS]
```

| Flag           | Argument             | Default                              | Meaning                                                                                                    |
| -------------- | -------------------- | ------------------------------------ | ---------------------------------------------------------------------------------------------------------- |
| `<NODE>`       | 64 hex characters    | required                             | The host's node ID.                                                                                        |
| `--capability` | capability string    | required (env `ID_WORLD_CAPABILITY`) | A guest capability for the world.                                                                          |
| `--seconds`    | integer, `0..=86400` | `5`                                  | Stop after this many seconds. The maximum is `86400` (24 hours); a larger value is a clap error, exit `2`. |

Example — tail a toy world for 30 seconds:

```
$ id world logs 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001 --seconds 30
```

Failures: an invalid capability is refused by the host, exit `1`.

## `stats`

Prints a world's module, capability, profile, and runtime metrics state as one JSON object, including the per-world logical `memory_budget` ledger (`limit_bytes`, `charged_bytes`, `high_water_bytes`, `refusals` — deterministic logical charges, not an RSS gauge; #22209, #29575).

```
id world stats <NODE> --capability <CAP>
```

| Flag           | Argument          | Default                              | Meaning                           |
| -------------- | ----------------- | ------------------------------------ | --------------------------------- |
| `<NODE>`       | 64 hex characters | required                             | The host's node ID.               |
| `--capability` | capability string | required (env `ID_WORLD_CAPABILITY`) | A guest capability for the world. |

Example:

```
$ id world stats 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --capability toy-cap-0001
```

Failures: an invalid capability is refused by the host, exit `1`. There is no text form; stdout is the JSON object.

## `record`

Writes a world's retained journal history and records to a replayable fixture (JSON Lines). The fixture is the input to `replay` and `verify` below. Host events require the host's admin token.

```
id world record <NODE> --admin-token <TOKEN> [--out <FILE>]
```

| Flag            | Argument          | Default                               | Meaning                                            |
| --------------- | ----------------- | ------------------------------------- | -------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                              | The host's node ID.                                |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                           |
| `--out`         | file path         | stdout                                | Write the fixture here instead of standard output. |

Example:

```
$ id world record 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --out ./toy-fixture.jsonl
```

Failures: a wrong admin token is refused by the host, exit `1`. Note what the fixture does not carry: the install seed. `replay` and `verify` take it as a separate `--seed` argument, supplied by the admin who installed the module.

## `replay`

Replays a recorded fixture offline through a module and compares records. No host is contacted. It requires `sandbox-exec`; a state-only build keeps the command visible and reports execution unavailable.

```
id world replay --module <FILE> --fixture <FILE> --seed <N> [--allow-partial]
```

| Flag              | Argument  | Default  | Meaning                                                                          |
| ----------------- | --------- | -------- | -------------------------------------------------------------------------------- |
| `--module`        | file path | required | The Wasm module the fixture was recorded under.                                  |
| `--fixture`       | file path | required | Fixture written by `world record`.                                               |
| `--seed`          | integer   | required | The seed the module was installed with. The fixture does not carry it.           |
| `--allow-partial` | switch    | off      | Replay a window that does not start at sequence 1. Its records are not compared. |

Behaviour: prints a verdict line first — `records match`, `records differ`, or `records not compared (<reason>)` — followed by the replayed records and view.

Exit behaviour: exits non-zero when the records differ.

Example:

```
$ id world replay --module ./toy-world.wasm --fixture ./toy-fixture.jsonl --seed 1
```

Failures: omitting any of `--module`, `--fixture` or `--seed` is a clap error, exit `2`. A record mismatch exits `1` after the verdict line. Without `sandbox-exec`, the visible subcommand returns an execution-unavailable error, exit `1`.

## `verify`

Verifies a recorded fixture's determinism: replays it twice offline through a module and compares the records after every event. No host is contacted. It requires `sandbox-exec`; a state-only build keeps the command visible and reports execution unavailable.

```
id world verify --module <FILE> --fixture <FILE> --seed <N> [--allow-partial]
```

| Flag              | Argument  | Default  | Meaning                                                                                                                                                                  |
| ----------------- | --------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `--module`        | file path | required | The Wasm module the fixture was recorded under.                                                                                                                          |
| `--fixture`       | file path | required | Fixture written by `world record`.                                                                                                                                       |
| `--seed`          | integer   | required | The seed the module was installed with. The fixture does not carry it.                                                                                                   |
| `--allow-partial` | switch    | off      | Replay a window that does not start at sequence 1. Its records are not compared against the fixture's header, but the two replays are still compared against each other. |

Behaviour: prints a verdict line first. Verification covers the events captured by the admin-authorized fixture, including host-originated events in their recorded order. It proves determinism for that history, not correctness of host policy.

Exit behaviour: exits non-zero at the first divergence, or when the two replays agree with each other but mismatch the fixture's header records (that header verdict is printed, as `replay` prints it).

Example:

```
$ id world verify --module ./toy-world.wasm --fixture ./toy-fixture.jsonl --seed 1
```

Failures: omitting any of `--module`, `--fixture` or `--seed` is a clap error, exit `2`. A divergence exits `1` after the verdict line. Without `sandbox-exec`, the visible subcommand returns an execution-unavailable error, exit `1`.

## `list` (admin form)

Lists the worlds a host serves, using the admin listing. The public directory form is in [World commands: joining and playing](cli-worlds.md).

```
id world list <NODE> --admin-token <TOKEN> [--json]
```

| Flag            | Argument          | Default                        | Meaning                                                                                                       |
| --------------- | ----------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                       | The host's node ID.                                                                                           |
| `--admin-token` | token             | — (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. Giving it selects the admin listing; omitting it reads the public directory instead. |
| `--json`        | switch            | off                            | Print one JSON object instead of tab-separated lines.                                                         |

Example:

```
$ id world list 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --json
```

Failures: a wrong admin token is refused by the host, exit `1`. An unreachable host fails the command, exit `1`.

## `isolation`

Sets whether a world's directory may be read from other unisolated worlds. Worlds are isolated by default; writes never cross worlds.

```
id world isolation <NODE> <isolated|unisolated> --admin-token <TOKEN>
```

| Flag            | Argument               | Default                               | Meaning                                                                                                                           |
| --------------- | ---------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters      | required                              | The host's node ID.                                                                                                               |
| `<MODE>`        | `isolated\|unisolated` | required positional                   | `isolated`: no cross-world reads. `unisolated`: readable from other unisolated worlds. Any other value is a clap error, exit `2`. |
| `--admin-token` | token                  | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                                          |

Example:

```
$ id world isolation 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    unisolated
```

Failures: a wrong admin token is refused, exit `1`.

## `cross-world-write`

Lets other unisolated worlds write into a world, or stops them.

```
id world cross-world-write <NODE> <on|off> --admin-token <TOKEN>
```

| Flag            | Argument          | Default                               | Meaning                                                                                                       |
| --------------- | ----------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                              | The host's node ID.                                                                                           |
| `<MODE>`        | `on\|off`         | required positional                   | `on`: other unisolated worlds may write here. `off`: they may not. Any other value is a clap error, exit `2`. |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                      |

Example:

```
$ id world cross-world-write 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    on
```

Failures: a wrong admin token is refused, exit `1`.

## `force-cross-world-write`

Forces cross-world writes on for an unisolated world, overriding its own setting. There is no mode positional and no off form in this command: it is force-on only. Moderators cannot undo a force.

```
id world force-cross-world-write <NODE> --admin-token <TOKEN>
```

| Flag            | Argument          | Default                               | Meaning                  |
| --------------- | ----------------- | ------------------------------------- | ------------------------ |
| `<NODE>`        | 64 hex characters | required                              | The host's node ID.      |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret. |

Example:

```
$ id world force-cross-world-write 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
```

Failures: a wrong admin token is refused, exit `1`. Passing a mode such as `off` is a clap error (unexpected argument), exit `2`.

## `file-scope`

Sets a world's file scope.

```
id world file-scope <NODE> <confined|unrestricted> --admin-token <TOKEN> [--write-override <on|off>]
```

| Flag               | Argument                 | Default                               | Meaning                                                                                                        |
| ------------------ | ------------------------ | ------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `<NODE>`           | 64 hex characters        | required                              | The host's node ID.                                                                                            |
| `<SCOPE>`          | `confined\|unrestricted` | required positional                   | `confined`: the world's own sandbox root. `unrestricted`: any path. Any other value is a clap error, exit `2`. |
| `--write-override` | `on\|off`                | — (none)                              | Admin file write override for an isolated world.                                                               |
| `--admin-token`    | token                    | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                       |

Example:

```
$ id world file-scope 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    confined --write-override off
```

Failures: a wrong admin token is refused, exit `1`. An invalid `--write-override` value is a clap error, exit `2`.

## `lock`

Sets, shows, clears or tests a world's admission locks: who may enter, use, speak, build or delegate. A lock narrows a scope a capability already carries; it never widens one.

```
id world lock <NODE> set --file <LOCKS.toml> [--petnames <JOURNAL> --owner <KEY>] --admin-token <TOKEN>
id world lock <NODE> show --admin-token <TOKEN>
id world lock <NODE> clear <VERB> --admin-token <TOKEN>
id world lock <NODE> test <VERB> --subject <ACCOUNT|PETNAME> [--scope <SCOPE>]... [--petnames <JOURNAL> --owner <KEY>] --admin-token <TOKEN>
```

| Flag            | Argument                             | Default                               | Meaning                                                                                                                          |
| --------------- | ------------------------------------ | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters                    | required                              | The host's node ID.                                                                                                              |
| `<ACTION>`      | `set\|show\|clear\|test`             | required positional                   | `set` the locks in `--file`, `show` the world's locks as one JSON line each, `clear` one verb's lock, or `test` one verb's lock. |
| `<VERB>`        | `enter\|use\|speak\|build\|delegate` | required for `clear` and `test`       | The verb whose lock to clear or test.                                                                                            |
| `--file`        | path                                 | required for `set`                    | A lock document of `[lock.<verb>]` tables. It is checked before anything reaches the host.                                       |
| `--subject`     | account id                           | required for `test`                   | The account to test the lock against, by its directory id.                                                                       |
| `--scope`       | scope name (repeatable)              | none                                  | For `test`: a scope the account's capability would carry, for `scope` atoms. With none, a `scope` atom fails.                    |
| `--petnames`    | path                                 | none (needs `--owner`)                | A petname journal. `{ petname = "…" }` atoms in `--file`, and a `--subject` that is not a key, are resolved from it.             |
| `--owner`       | 64 hex characters                    | none (needs `--petnames`)             | Whose petnames to read from `--petnames`.                                                                                        |
| `--admin-token` | token                                | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                                                                                         |
| `--world`       | name                                 | the host's default world              | World to change. Environment fallback: `ID_WORLD`.                                                                               |

A lock document, with toy data:

```toml
[lock.speak]
not = { tag = "muted" }

[lock.enter]
any-of = [ { role = "moderator" }, { tag = "vip" } ]
```

A lock may name people by your own petnames, `{ petname = "alice" }`. They are resolved from `--petnames` before anything is sent, and the host stores the account key, so renaming a petname later never changes who the lock admits and no petname leaves your machine. A document that uses petnames without `--petnames`, or names a petname the owner does not have, fails before connecting.

Example:

```
$ id world lock 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef     set --file locks.toml
enter: version 1
speak: version 1
```

`test` changes nothing. It prints one JSON line: `locked` says whether the verb has a lock, `admitted` whether that lock admits the account, and `deciding` the atom that decided it. It asks the lock alone; a capability still needs the verb's scope before any lock is asked.

```
$ id world lock 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef     test speak --subject ada
{"admitted":false,"deciding":{"tag":"muted"},"locked":true,"subject":"ada","verb":"speak"}
```

Failures: a wrong admin token is refused, exit `1`. A document with an unknown verb or a bad lock fails before connecting, exit `1`. An unknown petname fails before connecting, exit `1`. An unknown `--subject` account or `--scope` name is refused by the host, exit `1`. A missing `--file` for `set`, `<VERB>` for `clear` or `test`, or `--subject` for `test` is a clap error, exit `2`.

## `tag`

Puts a world-held tag on an account, or takes it off, for admission locks to test. The `muted` tag needs the mute power; every other tag needs the tag power. The admin token holds both.

```
id world tag <NODE> <add|remove> <SUBJECT> <TAG> [--petnames <JOURNAL> --owner <KEY>] --admin-token <TOKEN>
```

| Flag            | Argument          | Default                               | Meaning                                                           |
| --------------- | ----------------- | ------------------------------------- | ----------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                              | The host's node ID.                                               |
| `<ACTION>`      | `add\|remove`     | required positional                   | Add the tag or remove it.                                         |
| `<SUBJECT>`     | account id        | required positional                   | The account, by its directory id, or a petname with `--petnames`. |
| `<TAG>`         | tag name          | required positional                   | The tag, such as `muted` or `vip`.                                |
| `--petnames`    | path              | none (needs `--owner`)                | A petname journal to resolve `<SUBJECT>` from, locally.           |
| `--owner`       | 64 hex characters | none (needs `--petnames`)             | Whose petnames to read.                                           |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                          |

Example:

```
$ id world tag 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef     add ada muted
ada: tagged
```

Failures: a wrong admin token or an unknown account is refused, exit `1`.

## `replica`

Follows a pinned writer into a durable replica, opens it under the policy-B admission gate, and serves it.

```
id world replica <NODE> --dir <DIR> --admin-token <TOKEN> [OPTIONS]
```

| Flag            | Argument          | Default                               | Meaning                                                                                                                                                                                                       |
| --------------- | ----------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                              | The writer host's node ID.                                                                                                                                                                                    |
| `--dir`         | directory path    | required                              | Replica directory: the durable journal lives here and is opened in place on later runs (created on first follow). Omitting it is a clap error, exit `2`.                                                      |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | Admin secret of the writer host, authorizing the raw journal feed.                                                                                                                                            |
| `--world`       | name              | `lobby`                               | World to replicate (the writer's world name). Environment fallback: `ID_WORLD`. This is the only world command where `--world` has a clap default value.                                                      |
| `--source`      | 64 hex characters | the writer's node ID                  | Pinned writer source key: the replication stream and the admission lease must both verify against it. The default holds because the writer's node ID is the key the writer signs its replication stream with. |
| `--lease`       | file path (JSON)  | — (none)                              | A writer-signed admission lease to hold while serving: new spectators are admitted only while it verifies (policy B). Without one the replica serves gated, admitting no new spectators.                      |
| `--once`        | switch            | off                                   | Sync once from the writer, print the replica status as JSON, and exit without serving. Conflicts with `--follow`.                                                                                             |
| `--follow`      | switch            | off                                   | Keep following the writer (reconnecting across sessions), printing one JSON line per committed cursor; never serves. Conflicts with `--once`.                                                                 |

Behaviour: in its default mode the command syncs the replica directory from the writer's signed journal feed, prints the replica status (source, world, cursor, staleness) as one JSON object, then serves the replica's world sessions on this node. `--once` stops after the status print. `--follow` keeps the replica journal current without serving.

Example — take one sync of a toy world, print the status, and exit:

```
$ id world replica 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    --dir ./toy-replica --world lobby --once
```

Failures: `--once` together with `--follow` is a clap error, exit `2`. A replication stream or lease that does not verify against `--source` is refused, exit `1`. A wrong admin token is refused by the writer host, exit `1`.

## `create`

Creates a world on a host.

```
id world create <NODE> <NAME> --admin-token <TOKEN>
```

| Flag            | Argument          | Default                               | Meaning                                                    |
| --------------- | ----------------- | ------------------------------------- | ---------------------------------------------------------- |
| `<NODE>`        | 64 hex characters | required                              | The host's node ID.                                        |
| `<NAME>`        | string            | required positional                   | Name of the new world. Charset: `a-z`, `0-9`, `-` and `_`. |
| `--admin-token` | token             | required (env `ID_WORLD_ADMIN_TOKEN`) | The host's admin secret.                                   |

Behaviour: on success the command prints `created`; if the world already exists on the host it prints `exists`.

Example:

```
$ id world create 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef \
    toy-arena
```

Failures: a name outside the charset is refused, exit `1`. A wrong admin token is refused, exit `1`.

## `journal check` and `journal backup`

Inspects or copies a durable world directory's `journal.jsonl`. Local only; no host is contacted. The local read-only reports over the same directory are `fork`, `provenance` and `owner` in [World commands: joining and playing](cli-worlds.md).

```
id world journal check <DIR> [--json]
id world journal backup <DIR> <OUT>
```

### `journal check`

| Flag     | Argument       | Default  | Meaning                                                            |
| -------- | -------------- | -------- | ------------------------------------------------------------------ |
| `<DIR>`  | directory path | required | Directory of the world to check (the one holding `journal.jsonl`). |
| `--json` | switch         | off      | Print one JSON object instead of text lines.                       |

Behaviour: reports the journal's format version and validity, flagging a journal written in a newer format than this binary can read.

Exit behaviour, defined in source: exits non-zero when the journal is invalid or written in a newer format than the binary reads.

Example:

```
$ id world journal check ./toy-world-dir
```

### `journal backup`

| Flag    | Argument       | Default             | Meaning                                                              |
| ------- | -------------- | ------------------- | -------------------------------------------------------------------- |
| `<DIR>` | directory path | required            | Directory of the world to back up (the one holding `journal.jsonl`). |
| `<OUT>` | file path      | required positional | The backup file to write. It must not already exist.                 |

Behaviour: copies the journal to the backup file, byte for byte, so the copy restores the world exactly. The journal must check valid first: the backup runs the same validity check before copying.

Example:

```
$ id world journal backup ./toy-world-dir ./toy-world-journal-backup.jsonl
```

Failures: an `<OUT>` path that already exists fails the command, exit `1`, and the existing file is not overwritten. A journal that does not check valid fails the backup, exit `1`.

## `program` (`updates`, `update`, `history`, `policy`)

Discovers, applies, or configures updates to a durable world's installed program bundle (#8546; source: `WorldCommand::Program(WorldProgramArgs)` / `ProgramCommand` in `pkgs/id/crates/id-cli/src/cli/world.rs` and `pkgs/id/crates/id-cli/src/commands/world/program.rs`). Local only: the world directory is opened offline for one owner act, and no host or registry is contacted.

```
id world program updates <DIR> [--bundle <FILE>]... [--json]
id world program update  <DIR> --bundle <FILE> [--trust-key <HEX>]... [--seed <N>] [--approve] [--json]
id world program history <DIR> [--json]
id world program policy  <DIR> <pinned|tracking> [--json]
```

### `program updates`

| Flag       | Argument       | Default  | Meaning                                                                                    |
| ---------- | -------------- | -------- | ------------------------------------------------------------------------------------------ |
| `<DIR>`    | directory path | required | Directory of the world (the one holding `journal.jsonl`).                                  |
| `--bundle` | `FILE`         | none     | Program bundle file to check for later releases of the installed program line. Repeatable. |
| `--json`   | switch         | off      | Print one JSON object instead of text lines.                                               |

Behaviour: lists which of the supplied bundle files are later releases on the world's installed `(author, name)` program line. Changes nothing.

### `program update`

| Flag          | Argument       | Default  | Meaning                                                                                                                                                          |
| ------------- | -------------- | -------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `<DIR>`       | directory path | required | Directory of the world (the one holding `journal.jsonl`).                                                                                                        |
| `--bundle`    | `FILE`         | required | Program bundle file of the later release to install.                                                                                                             |
| `--trust-key` | `HEX`          | none     | Author key (64 hex characters) whose bundles the world trusts. Repeatable; with none, the world keeps no trust list.                                             |
| `--seed`      | integer        | `1`      | Deterministic seed supplied to the program's initializer.                                                                                                        |
| `--approve`   | switch         | off      | Approve an update that falls outside the envelope (for example, a new [ABI](../../examples/roc-world/ABI.md) or wider capabilities); without it nothing changes. |
| `--json`      | switch         | off      | Print one JSON object instead of text lines.                                                                                                                     |

Behaviour: updates the world's installed program to a later release from `--bundle`, carrying the running state into the new version. An update outside the envelope is refused unless `--approve` is given.

### `program history`

| Flag     | Argument       | Default  | Meaning                                                   |
| -------- | -------------- | -------- | --------------------------------------------------------- |
| `<DIR>`  | directory path | required | Directory of the world (the one holding `journal.jsonl`). |
| `--json` | switch         | off      | Print one JSON object instead of text lines.              |

Behaviour: lists the world's bundle installs, oldest first, as recorded in its journal (each version, journal sequence, and policy chosen at that install). Read-only; the world is not opened.

### `program policy`

| Flag                 | Argument       | Default  | Meaning                                                                                                                              |
| -------------------- | -------------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `<DIR>`              | directory path | required | Directory of the world (the one holding `journal.jsonl`).                                                                            |
| `<pinned\|tracking>` | enum           | required | `pinned` keeps the exact installed content hash until a new install; `tracking` follows later releases on the `(author, name)` line. |
| `--json`             | switch         | off      | Print one JSON object instead of text lines.                                                                                         |

Behaviour: sets how the world's bundle install follows later versions; the change is journaled and survives restart.

Example:

```
$ id world program history ./toy-world-dir
$ id world program policy ./toy-world-dir tracking
$ id world program updates ./toy-world-dir --bundle ./toy-v2.idpb
$ id world program update ./toy-world-dir --bundle ./toy-v2.idpb --approve
```

## `announce` and `lookup`

Publishes a world's signed announcement to pkarr relays, and reads one back, so anyone holding the world id can find the node that hosts it (#10706). The encoding, timing and relay rules are in the design addendum `doc/2026-11-25T03-10-00Z_design_id10706_announcement_pkarr`. No world host is contacted: these commands talk only to the relays.

```
id world announce --key-file <PATH> --node <NODE> --name <NAME> [--description <TEXT>] [--tag <TAG>]... [--listed] [--occupancy <has_room|near_full|full>] [--relay-hint <URL>] [--relay <BASE>]... [--lifetime <DURATION>] [--watch] [--ruleset <NAME> --capability <NAME>... --persistence-policy <POLICY> --platform <roc-world|gemini> [--facts-epoch <N>]]
id world lookup <WORLD_ID> [--relay <BASE>]...
```

### `announce`

| Flag                   | Argument         | Default                        | Meaning                                                                                                              |
| ---------------------- | ---------------- | ------------------------------ | -------------------------------------------------------------------------------------------------------------------- |
| `--key-file`           | file path        | required                       | The world's signing key, an owner-only file created on first use. The world id is its public key.                    |
| `--node`               | 64 hex chars     | required                       | The node that hosts the world. It must not be the world key itself.                                                  |
| `--name`               | text             | required                       | Display name, at most 64 characters.                                                                                 |
| `--description`        | text             | empty                          | At most 200 characters.                                                                                              |
| `--tag`                | text             | none                           | Repeatable, at most 8 tags of at most 32 characters.                                                                 |
| `--listed`             | switch           | off (unlisted)                 | Lets registries include the world. An unlisted world is found only by its id.                                        |
| `--occupancy`          | name             | `has_room`                     | Coarse occupancy: `has_room`, `near_full` or `full`.                                                                 |
| `--relay-hint`         | URL              | none                           | A relay URL that reaches the node, never a raw IP and port.                                                          |
| `--relay`              | base URL         | the developing-today relay     | Repeatable. Each publish is `PUT <base>/<z32 world id>`.                                                             |
| `--lifetime`           | duration         | `3h`                           | How long each announcement stays valid, at most 7 days.                                                              |
| `--watch`              | switch           | off                            | Stay up and republish on the heartbeat (half of the lifetime or of 2 hours, whichever is shorter) until interrupted. |
| `--ruleset`            | name             | none                           | Enable the signed pre-join facts record and name this world's ruleset or facet.                                      |
| `--capability`         | catalogue name   | none                           | Repeatable capabilities this world will exercise; all must be offered by the selected platform.                      |
| `--persistence-policy` | policy           | none                           | Enable facts and state whether persistence is `ephemeral`, `local-durable` or `replicated-durable`.                  |
| `--platform`           | name             | none                           | Enable facts and cite the built-in `roc-world` or `gemini` platform declaration under the world operator key.        |
| `--facts-epoch`        | positive integer | `1` for the first facts record | Forward-only facts version. Increment it for every new facts record; `--watch` republishes the same signed record.   |

Behaviour: without facts flags, signs and publishes the announcement as before. Supplying any facts flag requires `--ruleset`, at least one `--capability`, `--persistence-policy` and `--platform` together. The CLI derives the platform declaration, digest and operator identity from the world key, validates the exercised capabilities against the selected platform, signs the facts and publishes them beside the announcement in the same pkarr packet. Each invocation creates one facts record with its issue time; increment `--facts-epoch` for each new facts record, while `--watch` republishes the same record. It prints one JSON line per publish with `facts_digest` (null when no facts were published), along with `world_id`, `world_z32`, `seq`, `expires_at`, `published` (at least one relay accepted), `contested` (a relay holds a newer announcement, so another publisher has the key) and one `relays` entry per relay with its outcome (`accepted`, `stale`, `refused` or `unreachable`).

Exit behaviour: without `--watch`, exits `1` when no relay accepted the announcement. With `--watch`, a failed publish is printed and retried at the next heartbeat, and an interrupt exits `0`.

Example:

```
$ id world announce --key-file ./toy-world.key --node 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --name harbor --tag calm
$ id world announce --key-file ./toy-world.key --node 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef --name harbor --ruleset harbor-rules-v1 --capability chat.say --capability players.list --persistence-policy local-durable --platform roc-world
```

### `lookup`

| Flag         | Argument     | Default                    | Meaning                    |
| ------------ | ------------ | -------------------------- | -------------------------- |
| `<WORLD_ID>` | 64 hex chars | required                   | The world id to look up.   |
| `--relay`    | base URL     | the developing-today relay | Repeatable relay base URL. |

Behaviour: fetches the world's packet from every relay, keeps only what verifies (the pkarr signature, exactly one announcement record, the world id, the announcement's own signature, a `seq` equal to the packet time, not expired) and prints the newest as one JSON object. The same packet may carry the world's pre-join facts record (#18843 step 3b, the `_idf` sibling record): when it does, the JSON's `facts` block renders the record and its state against the announcement's `facts_hash` (`verified` / `mismatched`); a packet with no facts record renders the `absent` state with the no-facts warning. A packet whose facts record does not verify is refused as a whole, like a packet whose announcement does not verify.

Exit behaviour: exits `1` when no relay served a valid announcement.
