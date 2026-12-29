# Midway • Harbor collection

[Implementation plan](../../.opencode/plans/midway-harbor.md)

Six new titles use the existing Roc world contract and expose one keyboard command per event. The same model, legal moves, results and versioned saves must work in Plaza, standalone browser WASM and line play. Hosts are responsible for controller input and clocks. A player on a line host can manually step time. Shared-screen games state the limits of their seat model.

The browser can add artwork without changing game rules. Keep every essential cue available in text and support a narrow touch screen. Use only self-contained art and avoid network requirements for the offline edition.

## First moves

The [player](https://id-launchpad.developing-today.workers.dev/try/player/?app=night-ferryman) serves one game at a time. The [offline download](https://id-launchpad.developing-today.workers.dev/try/midway.download) embeds fifteen. Open the downloaded HTML in a browser with WebAssembly enabled. If browser storage is disabled, a checkpoint survives only within the open page. Save and Load are local to the current device.

| Game                                                          | First moves                                                                                               | Mode                                      | Series                                                               |
| ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- | ----------------------------------------- | -------------------------------------------------------------------- |
| [Night Ferryman](../../pkgs/id/apps/night-ferryman/README.md) | Tap Ferry on two separate beats. Row north through the gap to the left of the island.                     | Solo, 500 ms per beat                     | [Arcade](https://github.com/developing-today/code/issues/23598)      |
| [Dockyard Dash](../../pkgs/id/apps/dockyard-dash/README.md)   | Start with W, then turn left on the second beat. Replay with the winch to see the barge clear the piling. | Two simultaneous players, 600 ms per beat | [Races](https://github.com/developing-today/code/issues/23599)       |
| [Cistern Keep](../../pkgs/id/apps/cistern-keep/README.md)     | Open three gates before committing the first night. Compare the flow forecast with the next double draw.  | Solo                                      | [Settlements](https://github.com/developing-today/code/issues/23600) |
| [Glass Orchard](../../pkgs/id/apps/glass-orchard/README.md)   | Amber plays X. Blue plays Z on the same cell, covering Amber’s first fruit.                               | Hotseat or paired seats in a shared world | [Boards](https://github.com/developing-today/code/issues/23601)      |
| [Tidal Abbey](../../pkgs/id/apps/tidal-abbey/README.md)       | Move right twice, up twice and ring the first bell. Backtrack to find the new causeway.                   | Solo                                      | [Adventures](https://github.com/developing-today/code/issues/23602)  |
| [Delta Works](../../pkgs/id/apps/delta-works/README.md)       | Dig at the starting cursor. Build a bank to guard the village before the dam opens.                       | Solo                                      | [Simulation](https://github.com/developing-today/code/issues/23605)  |

## Host contract

- The player reads the Roc text view. It draws terrain, pieces and the selection on a reusable Canvas 2D surface. Text remains available to assistive technology. Use **Text** to see the original map, **Art** to switch back. A browser without a 2D context uses text automatically. Standalone world and line hosts keep their own text views.
- Tap a cell in Cistern Keep, Delta Works, Glass Orchard, Cairn, Prism Quay or Tide Lines to move the cursor. The browser emits ordinary directional commands, then paints once. Selection is free. Only a separate action button can commit the turn.
- Focus the board to use a keyboard or standard gamepad. Dockyard Dash and Lantern Karts map the second pad to IJKL and M. Turn-based games can pass one controller. On a clocked game, use Pause and Step to plan individual beats.
- Glass Orchard accepts numbered moves such as `1x0` through the command field. A stale turn has no effect. Seat IDs come from the host. The Launchpad player is a local session and supplies its own seat selector. Nothing in this change provides Internet matchmaking.
- Keep the line layout, legends and board coordinates synchronized with `player/tiles.mjs`. A new display theme must preserve the text and controls. It must never infer a score, advance time or authorize a move.

## Verification

Compare seed-zero playthroughs on compiled hosts and check snapshot transport after partial moves. Give each title its own edge-case oracle. Verify mobile input, focus, display modes and a complete disconnected session in the compiled browser bundle. Distinguish browser presentation performance from guest update cost.

## References

- [Plan](../../.opencode/plans/midway-harbor.md)
- [First collection](../2026-12-12T10-22-00Z_design_midway/2026-12-12T10-22-00Z_design_midway.md)
