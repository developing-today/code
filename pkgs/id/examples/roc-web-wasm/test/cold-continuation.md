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
