# Midway • Harbor collection

[Implementation plan](../../.opencode/plans/midway-harbor.md)

Six new titles use the existing Roc world contract and expose one keyboard command per event. The same model, legal moves, results and versioned saves must work in Plaza, standalone browser WASM and line play. Hosts are responsible for controller input and clocks. A player on a line host can manually step time. Shared-screen games state the limits of their seat model.

The browser can add artwork without changing game rules. Keep every essential cue available in text and support a narrow touch screen. Use only self-contained art and avoid network requirements for the offline edition.

## Verification

Compare seed-zero playthroughs on compiled hosts and check snapshot transport after partial moves. Give each title its own edge-case oracle. Verify mobile input, focus, display modes and a complete disconnected session in the compiled browser bundle. Distinguish browser presentation performance from guest update cost.

## References

- [Plan](../../.opencode/plans/midway-harbor.md)
- [First collection](../2026-12-12T10-22-00Z_design_midway/2026-12-12T10-22-00Z_design_midway.md)
