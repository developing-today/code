# Cloud Cobbler

A deterministic Roc platform puzzle on a six-tile route. Stitch a temporary bridge over the gap, then reach the perch before the bridge expires.

- `stitch` lays the loose bridge; it expires four ticks after placement.
- `east` moves one tile; `wait` advances the tick without moving; `reset` restarts.
- The same pure `Game` package backs the `roc-world`, `roc-web-wasm`, and `roc-stdio` hosts.
- The browser Games entry exposes a command field for keyboard and touch input.
- `snapshot` is a bounded version-1 save; the bridge keeps its absolute expiry tick across restore.
- `records` emits deterministic progress and completion results.

The regression oracle saves one tick before expiry and checks that the restored bridge expires on the same tick, rather than receiving a fresh lifetime.
