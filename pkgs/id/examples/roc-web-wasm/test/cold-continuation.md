# Cold continuation on a different ID host

This optional companion to the Midway suite exercises [#22088](https://github.com/developing-today/code/issues/22088). From the repository root, dispatch the following command through Fleet on a Linux GitHub runner.

```bash
cd pkgs/id
nix-shell ../id-explorer/starter-tools.nix --run 'set -eu
for app in loomdeep tide-lines glass-orchard delta-works; do
  bash apps/$app/web/build.sh
  bash apps/$app/program/build.sh
done
node examples/roc-web-wasm/test/cold-continuation.mjs'
```

Each game runs 4,096 commands against an uninterrupted [roc-web-wasm ABI v1](../ABI.md) guest and a second guest that alternates between the compiled [Plaza ABI v1](../../roc-world/ABI.md) (`plaza_snapshot`/`plaza_restore`) and web (`web_snapshot`/`web_restore`) targets. At each cut a new instance starts with seed 91 and receives only the snapshot. The two guests must agree immediately and after every later command on the snapshot bytes, text view, structured records and subscriptions. Cuts include the boundaries after commands 255, 256 and 257 and the final command before the end.

- Loomdeep keeps the same two owners for 80 full expedition years. An independent schedule checks the pending order, the spectator, subscribed clock and exact day at every step.
- Tide Lines and Glass Orchard alternate ownership between matches. The spectator cannot modify the first move. Each complete match must reach its known result.
- Delta Works repeats a hand-authored irrigation route and checks the two filled ponds and turn count before every reset.

The JSON rows report update time separately from instantiation plus restore. The latter starts with bytes already in Node memory and can benefit from engine caching. Times are observations on one runner. Linear memory is the maximum sampled length of the active guest memory in bytes. It excludes the reference instance, Node, the browser and any host process overhead. The save limit is the existing Midway sample budget of fewer than 2,048 bytes.

These are fresh Wasm instances in a single process. The host supplies ordered participant IDs and ticks. The [multi-room experiment](room-continuation.md) adds a separate SQLite process, lost acknowledgements and deduplication. Device restarts, production admission, network partitions and authority transfer still need separate trials.

## Host ABI & Platform Contract

- **Cross-ABI equivalence surface:** Compares the 14-export [`roc-web-wasm` ABI v1](../ABI.md) (`web_abi_version() -> 1`, `web_snapshot`/`web_restore`, `web_view`, `web_records`, `web_wants`) against the 16-export [Plaza ABI v1](../../roc-world/ABI.md) (`plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1`, `plaza_state_codec_version() -> 1`, `plaza_snapshot`/`plaza_restore`).
- **Capability & wants governance:** Subscription and capability payloads checked across cuts conform to [`WANTS_PROTOCOL.md`](../../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../roc-world/ABI.md#capability-protocol).
- **Peer stdio contract:** Distinct from the 3-callback native `x64musl` and `arm64musl` stdio platform ([`../../roc-stdio/platform.roc`](../../roc-stdio/platform.roc)), which does not emit browser records or Wasm snapshots.

## Fleet Schedule & CI References

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [ID Workspace Checks](../../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (`08:41 UTC`) plus `workflow_dispatch`.
- [ID Roc Game Checks](../../../../../.github/workflows/id-roc-game.yml) — scheduled daily at `17 7 * * *` (`07:17 UTC`) plus `workflow_dispatch`.
- [Patch-Series Exchange Contract](../../../../../doc/living/patch-series-exchange.md) — flat `r3` Drive patch-series publication and verification contract.
