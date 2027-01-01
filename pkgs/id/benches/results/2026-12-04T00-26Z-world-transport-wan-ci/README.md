# session_roundtrip between two machines over the internet (#18619)

- **Run:** `id bench` manual dispatch with `transport_session_roundtrip_wan`, run 47232823869, commit `44c061b100c3`.
- **Machines:** two GitHub-hosted `ubuntu-latest` runners (Linux 7.0.0-1020-azure x86_64, 4 CPUs each), one job each. Machine class `ci-runner`: relative-only, never compared with the fleet-laptop baselines.
- **Path:** iroh endpoints built with the `N0` preset (n0 public relays and address discovery). The host published its endpoint address and five guest capabilities as a run artifact; the client dialled it. The run does not record whether the connection ended direct or relayed.
- **Workload:** S1 `session_roundtrip`: 5 joins, 100 paced chat frames per join (250 ms pacing outside the sample), release build.

```
bench session_roundtrip_join_iroh_wan unit=us_per_join median=76367.000 min=34654.000 reps=5
bench session_roundtrip_iroh_wan unit=us_per_roundtrip median=30723.000 min=24045.000 p95=30999.000 reps=500
```

## Fleet Schedule & CI References

Automated benchmark and verification schedules for `pkgs/id` are tracked in the central schedule registry and GitHub Actions workflows:

- [Fleet Schedule Registry](../../../../../doc/fleet-schedule-registry.md) — canonical inventory of scheduled CI workflows and fleet automation cadences.
- [id-bench.yml](../../../../../.github/workflows/id-bench.yml) — scheduled daily at `17 7 * * *` (UTC).
- [id-check.yml](../../../../../.github/workflows/id-check.yml) — scheduled daily at `41 8 * * *` (UTC).
