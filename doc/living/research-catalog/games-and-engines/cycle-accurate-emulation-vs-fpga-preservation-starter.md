# Cycle-Accurate Software Emulation (`ares`) vs. FPGA Hardware Preservation (MiSTer / Analogue)

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `games-and-engines` (Lane 1)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epics**: `Refs #20785`, `Refs #28437`
- **Related**:
  - [Ares Emulator (v142–v148): Multi-System Preservation & `libco`](./ares-multi-system-preservation-emulator-2026.md)

## Scope & Research Questions

1. Compare input latency, bus-timing fidelity, audio/video sync, and preservation longevity between `libco`-based cycle-accurate software emulators (`ares`, `bsnes`) and Verilog/SystemVerilog FPGA cores (MiSTer / Jotego `jtcores`).
2. Analyze where software emulation with run-ahead + `librashader` CRT shaders matches or surpasses FPGA setups (save states, debugging, accessibility, cost) vs. where FPGA analog RGB/15kHz CRT output remains superior.
3. Extract timing/latency lessons (frame pacing, VRR/FreeSync, input polling) applicable to **ROC Arcade (`#28437`)**.

## Initial Takeaways & Gaps

- **Takeaway**: Cycle-accurate C++ emulators like `ares` are easier to inspect, test, and port across generations of CPUs, whereas FPGA cores excel at zero-buffer analog CRT output and deterministic parallel hardware timing.
- **Gap**: Needs `r2` measured glass-to-glass input-latency comparison (120Hz VRR + `ares` vs. MiSTer direct video).
