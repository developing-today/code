# World transport S1 loopback run (CI runner)

- Run: [47179398320](https://github.com/developing-today/code/actions/runs/47179398320) (`id-bench`, manual `transport_session_roundtrip=true`)
- Source SHA: `66a80376029394229b3e492d1c2147ee77db405e`
- Started: 2026-12-03T19:31:48Z
- Machine class: `ci-runner`, Linux x86_64, 4 CPU threads, optimized release profile; the manifest reports the toolchain as `unknown`.
- Scale: S1, 5 joins per carrier and 100 chat round trips per join (500 RTT samples per carrier).
- Chat pacing: 250 ms between frames, outside the measured RTT, derived from the default per-participant 50/10s abuse term with 25% headroom.
- Preparation: `nix develop --command just web`
- Measurement: `nix develop --command cargo bench --bench world_bench --features web,ssh -- --only session_roundtrip`

| Carrier/configuration        | Join median (5 reps) | RTT median (500 samples) | RTT minimum |
| ---------------------------- | -------------------: | -----------------------: | ----------: |
| iroh / standard-default      |             1,654 us |                 1,137 us |      639 us |
| iroh / standard-relay-local  |             1,839 us |                 1,312 us |      785 us |
| WebSocket / standard-default |               362 us |                 1,008 us |      521 us |
| SSH exec / standard-default  |               723 us |                 1,056 us |      642 us |

`results.jsonl` is the raw matrix record with all 500 RTT samples per carrier; `join-summary.txt` preserves the exact join and RTT summary lines. The full benchmark log and compare report remain in the linked Actions artifact. The in-process cell is intentionally unsupported for this transport-only workload.

These are loopback measurements on a CI runner, not a fleet-laptop reference baseline or a two-machine WAN run. The committed `baseline.jsonl` remains the fleet-laptop reference class; the two-machine criterion on #18619 remains open.

## Fleet Schedule & CI References

Automated benchmark and verification schedules for `pkgs/id` are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-bench.yml](../../../../../.github/workflows/id-bench.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
