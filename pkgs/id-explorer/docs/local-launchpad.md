# Run Launchpad locally

From `pkgs/id-explorer`, use Node 24 and the project's locked dependencies.
Start from a trusted checkout and a matching staged `built/try` directory.
Use the same release preparation as CI to make that directory when needed
(`nix-shell starter-tools.nix --run 'bash build-starter.sh'` after installing
dependencies). Preparing a full catalog compiles its apps and needs the
build toolchain. The running host uses the prepared files offline.

```sh
node scripts/local-launchpad.mjs
```

Open [the local Store](https://127.0.0.1:8787/try/store/). The host uses
the local runtime's development certificate. A browser may flag it as
untrusted. Only use that development instance on loopback. The terminal
prints the address when the listener is ready. Pass a different port
between 1024 and 65535 as the sole argument if needed. Use Ctrl+C to stop.

The release bundle includes its normal simulation and validator modules.
Compiled app hashes must match the staged catalog. Use a trusted release
as the source of both. The host reports its version as `local`. Each
local instance keeps its own SQLite actors, D1 graph and R2 data on disk
under `~/.local/share/id-launchpad`. Give each running instance a distinct
private `ID_LOCAL_STATE` path outside the asset tree. Restart with the same
path to keep the local graph.

The listener is limited to 127.0.0.1. The Worker refuses foreign origins
and has no external fetch service. Use a local device identity for writes.
Cloudflare credentials, a hosted account and external sign-in are unnecessary.
External providers and cross-machine transports are separate configuration
work. The release client still has its own user-selected network features.

## Verification

With staged assets and `CHROME_BIN` pointing to Chromium, run the following
in Fleet.

```sh
node test/local-launchpad-cli.mjs
node test/local-launchpad.mjs
node test/local-launchpad-exchange.mjs
```

The CLI test exercises startup and shutdown. The browser exercise renders the actual Store, signs in to an isolated actor,
uploads two chunks and checks a byte range spanning them before and after
restarting the runtime. The exchange test uses separate storage directories,
account services and HTTPS listeners. Each home verifies the same owner's
independent permission to publish a name. The receiver checks the pack,
declines altered bytes and serves the original object while the sender is
absent. The name belongs to a different primary namespace on each home.
This exercise transfers bytes only. It grants no permission to execute
the transferred code and establishes no public federation trust.

### Private transfer evidence

Use `copyPublicFile` from `src/public-replica.mjs` only in a trusted host.
The selected root must contain exactly one file, no external sources and
its verified bytes. The reader chooses the exact object and hash in
advance. The host supplies its own authorization callbacks, source read,
destination write and independent destination readback. Keep the sender's
and the receiver's service sessions separate. The destination write is
an explicit local publication. Neither a signed observation nor a network
connection permits publication, name binding or execution.

When the sender participates, pass its cleared receipts in parent-first
order ending with the actual serve record. Use an independently trusted
actor and a private observation store for the same evidence scope. Only
an authorized host should inspect or transfer receipt records. The helper
reports an unsigned sender, gaps and incomplete ancestry separately. The
receiver signs its own pull and signs a hold only after checked readback.
If the readback fails, a local copy may exist without a verified hold.
Authorization and freshness must be checked anew before use.

The private [receipt adapter](../src/replica-receipts.mjs) transfers up
to 32 signed observations over an authenticated HTTPS channel. The
local command leaves the route disabled. A trusted local host can pass
`receipts: replicaReceiptService({ session, tip, store, policy, actor, allow })`
to `launchLocal`. The listener remains on loopback. On a separately
provisioned private HTTPS transport the same handler accepts POST at
`/private/replica/receipts`. Keep the public Worker and browser sessions
separate from this channel.

- Authenticate the channel in `session(request)`. Return a reader whose
  synchronous `current()` tracks revocation. Use `tip(reader, subject)`
  to select an already recorded serve for that recipient and exact
  subject. An evidence request must never create a serve.
- Check the whole subject and every receipt ID in the synchronous
  `allow(reader, subject, id)`. The null ID means the whole subject.
  A hidden ancestor prevents export. An absent ancestor leaves a
  visible gap. The sender requires an explicit disclosure decision
  even for records the reader can view locally.
- Set the receiving source's `receipts` to
  `replicaReceipts({ origin, dispatch, actor, policy, current, signal })`.
  The trusted channel supplies authentication in `dispatch(request)`,
  honors the abort signal and rejects redirects. Pin the sender and
  origin independently. Use a separate receiver policy and synchronous
  `current(subject)` check. The receiver verifies the full response
  before returning the signed packets to the private store.

### Observe a private delivery

Use [replicaSender](../src/replica-sender.mjs) to connect the pack and
receipt handlers. Pass its `serve` and `receipts` functions to
`launchLocal` as `servePack` and `receipts`. Neither handler is enabled by
the CLI. The pack endpoint accepts a private POST at `/private/replica/pack`.
The receiver uses `replicaPackReader({ origin, dispatch, signal })` as
its source read and the existing receipt adapter on the same channel.

- Return the same live reader object from `session` for each request on
  one authenticated channel. Use separate readers for concurrent copies.
  Starting a new transfer replaces the prior lookup for that channel.
  On restart, establish a new channel and transfer again. The signed
  observations remain in the private store after the session ends.
- Supply `select(reader, root)` from the approved public inventory. Return
  the exact `object`, `hash` and known `previous` receipt IDs. Use an empty
  array when there is no history. Pin `read` to the local graph service.
  The synchronous `permit(reader, subject, root)` controls pack delivery.
  Keep `allow` for independently authorized receipt disclosure.
- The host checks the complete pack before emitting bytes. Only after
  the transport consumes that packet and asks for the end of the stream
  does the sender sign and retain a serve. The signed statement covers
  emission by the sender. A failed connection can leave the receiver
  without any bytes. Its own pull and hold still require verification.

The two-instance test sends app bytes and signed records through the
loopback HTTPS listener. It checks a disabled endpoint and withdrawn
access, then reopens the receiver's R2 store before auditing all four
operations. It uses a temporary channel for this test. Physical device
transport and production trust provisioning still need verification.

## Compare an approved replay across transports

The default exchange test still transfers Bricks without executing it.
To check replay identity in Fleet, stage the exact Reversi module listed
in [the browser inventory](browser-census-6100d311/modules.tsv) alongside
the release assets. The test pins that first-party build independently
of all network replies. Run one of the following commands.

```sh
ID_EXCHANGE_REPLAY=local node test/local-launchpad-exchange.mjs
ID_EXCHANGE_REPLAY=cloudflare node test/local-launchpad-exchange.mjs
```

The default pin always means the historical 184,139-byte release.
For the 185,295-byte first-party build with an isolated compiler cache
verified on Fleet at `a741ccb750ef`, stage that module and select its
exact digest locally before starting the exchange.

```sh
ID_EXCHANGE_REPLAY_SHA256=70040c3eb6339248501986413d9ed0bab31d0a3e8458c4d758b9b5d9b2f6fbab \
  ID_EXCHANGE_REPLAY=local node test/local-launchpad-exchange.mjs
```

Only those two fixture digests are recognized. A mismatched local file
or remote catalog fails the test. A digest cannot be chosen by a peer
or inferred from downloaded bytes. Each build has a separate demo ID.

Both modes exercise disk, direct HTTPS, receiver restart with the sender
absent and sender rejoin. They compare the board with the app's recorded
opening, verify one content-addressed demo, and check fuel, memory,
offline replay and save restoration at every step. Invalid signatures
fail before a worker starts. The worker checks the module digest before
guest instantiation. The admission
key exists only for this test. The two authorities use distinct storage
and local loopback listeners on a single machine.

Cloudflare mode also reads the public version, catalog and module without
credentials or redirects. It requires the same revision before and after
the download. An updated module fails this pinned comparison until its
independent review and fixture are updated together. This checks hosted
distribution only. It performs no hosted writes, name registration,
private receipt exchange or public score submission.

## Verify and repair an entire release across two local stores

From `pkgs/id-explorer` in Fleet, use the approved player directory that
contains `catalog.json` and `apps/checklist-web.wasm`.

```sh
ID_OWNED_PLAYER=/path/to/player node --test test/ordered-peer-closure.mjs
```

The [private exchange test](../test/ordered-peer-closure.mjs) checks the
compiled Checklist digest before creating an isolated first-party admission.
It uses the signed namespace fixture and sends individually verified graph
members and signed upload records between two workerd homes. Small reads
use the ordered reader. The larger payloads use its underlying bounded batch
protocol, keeping the guest's scalar answer limit unchanged.

Both R2 directories persist across runtime restarts. With the sender stopped,
a fresh receiver opens the retained boot members, rechecks the closure and
replays the exact demo. Removing just the platform file invalidates the
closure even with its signed hold. The receiver rejects damaged replacement
bytes, repairs only that member after rejoin and rechecks the original
evidence. Withdrawing the catalog entry invalidates the proof.

This exercise runs on one machine. The signed namespace ledger, review
decisions and admission keys remain local test authorities. The private
Worker has no public route. Hosted distribution and a physical device
exchange need separate evidence.
