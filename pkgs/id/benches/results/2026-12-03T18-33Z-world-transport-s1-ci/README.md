# World transport S1 loopback run (CI runner)

- Run: [47168222064](https://github.com/developing-today/code/actions/runs/47168222064) (`id-bench`, manual `transport_session_roundtrip=true`)
- Source SHA: `26b4d77b472bce7c927bceff98663dfcf0c0aa4c`
- Started: 2026-12-03T18:33:17Z
- Machine class: `ci-runner`, Linux x86_64, 4 CPU threads, optimized release profile; the manifest reports the toolchain as `unknown`.
- Scale: S1, 5 joins per carrier and 100 chat round trips per join (500 RTT samples per carrier).
- Chat pacing: 250 ms between frames, outside the measured RTT, derived from the default per-participant 50/10s abuse term with 25% headroom.
- Preparation: `nix develop --command just web`
- Measurement: `nix develop --command cargo bench --bench world_bench --features web,ssh -- --only session_roundtrip`

| Carrier/configuration | Join median (5 reps) | RTT median (500 samples) | RTT min |
| --- | ---: | ---: | ---: |
| iroh / standard-default | 1,437 us | 1,082 us | 631 us |
| iroh / standard-relay-local | 2,162 us | 1,222 us | 764 us |
| WebSocket / standard-default | 461 us | 1,007 us | 547 us |
| SSH exec / standard-default | 598 us | 1,022 us | 619 us |

`results.jsonl` is the raw matrix record, including every sample. `bench-output.txt` records the join and RTT summaries; `bench-report.md` records the workflow's comparison result. The in-process cell is intentionally unsupported for this transport-only workload.

These are loopback measurements on the CI runner, not a fleet-laptop reference baseline or a two-machine WAN run. The committed `baseline.jsonl` remains the fleet-laptop reference class; the two-machine criterion on #18619 remains open.
