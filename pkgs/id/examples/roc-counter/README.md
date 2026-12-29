# Roc counter world

A tiny pure Roc world program used by `id`'s multiplayer service. The host
owns the authoritative state; guests send `inc` (`main.roc` trims incoming event
text via `RocText.trim`, so `" inc "` also matches), and every participant sees
the `count=N` boxed `Screen` JSON presentation (20×3 via `view`, or 30×3 via
`layout` when `width >= 30`) over either Iroh or WebSocket. Across the 8-callback
`../roc-world/platform.roc` contract (`init`, `update`, `view`, `layout`,
`records`, `wants`, `snapshot`, `restore`), it also demonstrates structured
`records` mirroring (`{"count": N}`), returns `"{}"` from `wants` (declaring
no host capabilities under
[`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md)), and implements a
total `utf8-text-v1` `I64` decimal round-trip in `snapshot`/`restore` (falling
back to `0` on parse error).

## Build

Requires Zig 0.16 and the Roc nightly that generated
`../roc-world/host/src/roc_platform_abi.zig` (currently
nightly-2026-10-04-130536d). From this directory:

```sh
ROC=/path/to/roc ZIG=zig ./build.sh
```

The world platform lives once in `../roc-world` and is shared by every example
app (see `../roc-world/README.md`). The checked-in `roc_platform_abi.zig` there
is generated Roc ABI code; keep the compiler build pinned when regenerating.
`build.sh` sources `../roc-toolchain.sh` (enforcing the pinned Roc nightly in
`../../nix/roc-version`), builds the freestanding Zig host, compiles `main.roc`
with `--target=wasm32 --wasm-memory=8454144`, shrinks the output with
`wasm-opt -Os --all-features` and `wasm-tools strip` (keeping the `name` section
for Wasmtime trap traces, targeting `<= 400 KB`), and validates the import-free
module with `wasm-tools validate`. The resulting module exports all 16
[Plaza ABI v1](../roc-world/ABI.md) `plaza_*` symbols (including
`plaza_compiler_dialect_version` and `plaza_state_codec_version`) plus `memory`.

## Run a hosted world

```sh
id serve --world --world-admin-token "$WORLD_ADMIN" --world-module counter.wasm
```

Each server offers one named world (`--world-name`, default `lobby`), stored
under `.id-worlds/<name>/`; run several servers to offer several worlds.

Or leave out `--world-module` and install a compiled module while the world is
running:

```sh
id world install HOST_NODE counter.wasm --admin-token "$WORLD_ADMIN" --addr HOST_IP:PORT
```

`id world invite HOST_NODE --admin-token "$WORLD_ADMIN" --name Ada` prints a
guest capability. Join with `id world join HOST_NODE --capability TOKEN`; type
`/input 696e63` to increment and ordinary lines to chat. The browser view at
`http://localhost:PORT/world` uses the same session protocol.

## Camera-free invitation to a signed packaged app

The raw-Wasm recipe above is not a signed release. For `--share`, first run
this counter as a **signed program bundle**, installed with a trusted publisher
and active in the named world (for example, `arena`). Sharing fails closed if
the active app has no verifiable signed release. Keep the host running while
joining; the invitation is not an app-hosting service.

On the host, use its node ID and reachable direct address. This intentionally
prints a bearer invitation to your private terminal; do not capture or publish
this output. No QR image or camera is needed:

```sh
id world invite "$HOST_NODE" --world arena --admin-token "$WORLD_ADMIN" \
  --name Ada --share --addr "$HOST_ADDR" --no-relay
```

Copy the complete single line beginning `id://ticket/` (not its label).
Transfer it privately to the other device. In that device's Bash terminal,
paste it at the hidden prompt, rather than putting the bearer in shell history:

```sh
read -r -s -p 'Paste invitation: ' INVITATION; echo
id world join --invitation "$INVITATION" --world arena \
  --addr "$HOST_ADDR" --no-relay --receipt ./join-receipt.json
unset INVITATION
```

There is no separate node ID, capability, module hash or release identity to
paste into the join command. `--addr` supplies reachability, not authority;
`--world arena` checks the expected name. Before admission the CLI verifies the
host's active signed release against the invitation and prints
`Invitation verified for world arena and publisher ...`. Compare that publisher
with the expected publisher obtained from the host through a trusted channel.
The signed-release check authenticates that publisher's key, not their real-world
identity. A mismatch refuses the join. Type `/input 696e63` to increment in the
ordinary terminal session; Ctrl-C leaves it.

A receipt is written only after the matching-world admission snapshot. It
contains `node`, `world`, `publisher`, `module_hash`, `release_identity` and the
redacted command `id world join --invitation`, never the invitation or guest
capability. Its path must not exist: it is create-only and mode `0600` on Unix.
Choose a new filename for another receipt; an existing path fails without
changing its bytes. `--receipt` cannot be combined with `--after`: replay
replaces the snapshot that proves admission. For a noninteractive admission-only receipt, add
`--command-mode --json </dev/null`; the CLI waits for admission/receipt before
exiting. Capture only the **join** output and receipt, never the host's share
output or a shell trace (`set -x`). The bearer is still a process argument while
join runs; use a trusted local device. Fresh invitations default to one committed
action, not one read; after that action ask the host for a fresh invitation.

### Direct Iroh versus browser-only

These commands use native Iroh/QUIC. With `--addr` and `--no-relay`, a reachable
host (LAN, loopback for tests, or another directly reachable address) needs
**no public relay and no hosting subscription**. Direct reachability is still a
network prerequisite; this does not promise traversal through every firewall.
Omit `--no-relay` only if you deliberately want configured relay discovery.

A browser-only client cannot run this native CLI/QUIC path. The browser world
view uses the host's HTTP/WebSocket endpoint and needs that endpoint reachable
(and appropriate HTTPS/WSS when deployed). This slice does not implement a
browser invitation-paste UI, prove browser transport parity, or provision any
public relay/hosting. The CLI receipt is not evidence of browser admission.

### Reproduce the normal-entry-point witness

From the repository root, dispatch the focused check (no web feature or Roc
rebuild required; it uses the checked-in counter Wasm). Point the receipt at
the runner workspace path that the reusable-output step uploads:

```sh
fleet queue dispatch --repo developing-today/code --ref YOUR_PUSHED_REF \
  --command 'mkdir -p "$GITHUB_WORKSPACE/target/fleet-output" && cd pkgs/id && cargo build -p id --bin id && ID_CLI_BIN="${CARGO_TARGET_DIR:-$PWD/target}/debug/id" ID_CLI_RECEIPT_PATH="$GITHUB_WORKSPACE/target/fleet-output/pasted-invitation-receipt.json" cargo test -p id-cli --lib pasted_invitation_normal_cli_receipt -- --ignored --nocapture' \
  --dispatch --json
```

The named oracle is signed fixture metadata plus successful admission through
the normal `id` executable: the host-side share command and clean guest join
must agree on world, publisher, module hash and release identity. The test
asserts bearer exclusion from guest stdout/stderr/receipt, mode `0600`, bounded
closed-stdin completion, and refusal to overwrite an unchanged receipt. The
optional output path retains the actual CLI-created redacted receipt in the
Fleet artifact; only the redacted receipt and transport summary are published.
The test is ignored in generic unit runs because it needs the separately built
executable; the explicit command above is required. The host is a real loopback
Iroh service with relay disabled, not an Internet/NAT or browser witness.

The program also publishes structured records (`records : Model -> Str`):

```sh
id world records HOST_NODE --capability TOKEN      # {"count": N}
id world mirror HOST_NODE --capability TOKEN --follow        # live replica
id world mirror HOST_NODE --capability TOKEN --dir ./replica # durable replica
```

`records` reads the host's current set; `mirror` replicates it peer-to-peer
over iroh-docs, so a replica keeps receiving changes. Records are bounded
(<= 4096 keys, keys <= 256 bytes without control characters, values <= 8 KiB,
1 MiB total) and are recomputed from the program, never stored as a second
source of truth.

The module has no Wasm imports. The host applies fuel, memory, module-size and
message-size limits. A trap fails closed: that world program is marked
unhealthy and must be reinstalled. A non-ephemeral world keeps its installed
module and journal under `.id-worlds/lobby/`, so state survives restarts by
deterministic replay.

## Schedule Registry

Nightly clean-distro Linux installation verification packages
`pkgs/id/examples/roc-counter/counter.wasm` into `install-oracle-bundle` via
[`.github/workflows/id-install-oracle.yml`](../../../../.github/workflows/id-install-oracle.yml)
(**Surface 4**, `41 8 * * *` / daily `08:41 UTC` + `workflow_dispatch`,
`240 min` pack / `30 min` oracle timeout, `#23089`), tracked in
[`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md).
Update the registry whenever the workflow cadence or scheduled coverage changes.
