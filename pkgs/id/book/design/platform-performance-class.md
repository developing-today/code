# Design: signed platform performance evidence

## Decision

Measured workload performance is a separately versioned, domain-separated signed
extension bound to the SHA-256 digest of an existing `PlatformDeclaration` v1.
The platform identity signs the extension. The extension does not add fields to
the v1 declaration, alter its reserved extension set, or change its canonical
bytes or signatures.

The v1 extension uses the domain `id.platform-performance-evidence.v1` and an
explicit `format_version`. Its canonical bytes bind:

- the exact base declaration digest;
- the guest identity and pinned guest and runtime versions;
- a deterministic workload fixture name, version and digest, with entity and
  update counts;
- the query and component access profiles exercised by that fixture;
- the measured host profile, CPU model, core count, memory and OS release; and
- the minimum observed updates per second, sample count and measurement window.

Presentation cadence is deliberately absent. Refresh rate describes how a
result is displayed; it does not change the guest's canonical state or measured
update throughput.

## Verification and meaning

An absent sidecar is `Unknown`. A reader must not infer a performance class or
guarantee from functional capability compatibility alone. A present sidecar is
usable only when the base declaration's v1 shape and signature validate, its
typed fields validate, its base digest matches the exact declaration, and the
sidecar signature verifies against that declaration's platform identity. The
measured bound applies only to the named guest/runtime, fixture, access profile
and host profile.

The first implementation slice defines and verifies this wire boundary. The
preflight integration keeps its functional `PreflightReport` separate from a
`PerformanceBudgetStatus`: absent evidence is `Unknown`; verified evidence on
the requested host is `MeetsBudget` when its signed minimum updates/second
reaches the requested rate, otherwise `BelowBudget` names `update_throughput`
and reports required and observed rates. Invalid signatures, base-declaration
mismatches, and host-profile mismatches are `Refused` and cannot pass the
budget check. Functional compatibility can therefore remain true while the
measured budget is unknown or below threshold. Presentation cadence is not an
input to this check, and the sidecar never changes PlatformDeclaration v1.

This slice does not select a universal performance class or benchmark multiple
hosts. Results remain host/workload-specific until each additional profile is
measured and signed.

## Reference fixture

The deterministic `entity-iteration-query` fixture models one query that reads
velocity and writes position across a fixed entity set. Its versioned digest
binds the entity count, update steps, query profile and component access profile.
The measurement runner repeats the same batch for each minimum-duration sample
window and signs the lowest observed updates/second with the named guest/runtime
and host profile. These observations apply to that fixture and host profile;
they do not imply a bound for other ECS workloads.

## Reproducible measured-profile evidence (slice 4)

The existing repeated-sample runner was run with identical fixture/build settings
on the Fleet laptop and an automatically placed GitHub Actions runner. The
example signing identity is public and explicitly nonproduction. Each retained
JSON record contains the complete signed PlatformDeclaration v1, signed evidence
fields, profile metadata, signature, and preflight result. The runner signs the
lowest throughput across three sample windows; it does not retain each sample's
individual rate. `memory_bytes` below is `/proc/meminfo` `MemTotal` as visible to
the process, not a measured cgroup memory quota or available-memory figure. CPU
count is `available_parallelism()` as visible to the process. We make no claim
about unobserved container quotas. These are workload- and host-specific
observations, not production trust, a universal performance class, or a
cross-workload guarantee.

Shared workload/build settings: 256 entities, 16 updates per batch (4,096 update
operations), 3 samples of at least 100 ms each, debug/dev profile, 1 update/s
preflight budget. Both profile assessments verified the signed sidecar against
base declaration digest `d41e5bf12fc06cf055218bd75a2df4c6b0e33e50ca873e83fd9134a7640197b7`, required the exact named host, and returned `MeetsBudget`.

| Named host profile               | Observed CPU / OS                                        | Process-visible CPUs |      `/proc` MemTotal | Signed minimum updates/s | Evidence / run                                                                                                                                                                                       |
| -------------------------------- | -------------------------------------------------------- | -------------------: | --------------------: | -----------------------: | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `fleet-laptop-amd-ryzen-7-7840u` | AMD Ryzen 7 7840U with Radeon 780M / NixOS 26.11 (Zokor) |                   16 | 132,749,258,752 bytes |               54,329,091 | [`fleet-laptop-amd-ryzen-7-7840u.json`](platform-performance-evidence/fleet-laptop-amd-ryzen-7-7840u.json); laptop job `652ffa3fefe8`                                                                |
| `fleet-actions-linux-x86_64`     | Intel Xeon 6975P-C / Ubuntu 24.04.3 LTS                  |                    4 |  16,464,273,408 bytes |               88,197,207 | [`fleet-actions-linux-x86_64.json`](platform-performance-evidence/fleet-actions-linux-x86_64.json); `dezren39/fleet#48831877609` ([run](https://github.com/dezren39/fleet/actions/runs/48831877609)) |

Reproduce either profile with the same command and replace only `--profile` with
the exact profile name (run on that host):

```sh
cd pkgs/id && cargo run -p id-caps --example platform_performance_measure -- \
  --profile fleet-laptop-amd-ryzen-7-7840u --samples 3 --window-ms 100 \
  --entities 256 --updates 16 --budget 1
```

The Actions measurement was dispatched against branch
`oc-code-04/21853-profile-evidence`; its portable run ID is
`dezren39/fleet#48831877609`. The laptop measurement used the same source commit
and command from an isolated shallow clone, under `fleet shell --build`; the
remote job exited 0. The evidence files preserve each record's actual host view
and do not substitute host names for measured metadata.

## Compare the retained profiles at one budget

The retained signed observations can be replayed without measuring the current
host. At a shared budget of 70,000,000 updates/s for this fixture, the laptop
profile is functionally compatible but reports `BelowBudget` for
`update_throughput` (54,329,091 observed), while the Actions profile also remains
functionally compatible and reports `MeetsBudget` (88,197,207 observed).
The regression uses the original signatures and exact named hosts, not newly
signed samples. Run it on a Fleet runner:

```sh
cd pkgs/id && cargo test --locked -p id-caps --test measured_profile_budget
```

The profiles were built with different signed compiler versions (Rust 1.99.0
and 1.99.1). This is a comparison of the retained profiles, not a controlled
CPU comparison or a prediction for another workload or a future runner.

## Startup and steady updates need separate evidence

A throughput pass says nothing about how long a user waits to start or resume.
Keep these timing intervals separate, even when they use the same guest and
recording:

| Interval                     | Start and end                                                                         | Record alongside it                                                                        |
| ---------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Cold session startup         | Launch a fresh process to its first completed logical tick                            | Whether artifacts were already built, which caches were warm, and the process CPU limit    |
| Warm route or engine handoff | Accept a switch from an active session to the first completed tick on the destination | Source and destination names, state size, and the boundary tick or state digest            |
| Steady updates               | First measured post-start sample to last sample, excluding startup and handoff        | Workload identity, sample range, entity count, input trace, and minimum observed updates/s |

Compare each interval only against its own budget. A run may meet the steady
rate and still miss the startup budget. Missing startup or handoff evidence is
unknown, not zero and not inferred from v1's signed throughput. If resuming
changes the recorded state or drops a tick, report that separately from timing.
The [matched flock experiment](https://github.com/developing-today/code/blob/d040abb1f513d181f2817bb1597f02a9795769b0/pkgs/id/examples/flock-lab/MATCHED.md) demonstrates
an engine switch to first completed tick from a running source; it does not
measure cold startup, actual display cadence, or a signed v1 performance bound.

## Compatibility

`PlatformDeclaration::canonical_bytes()` and all v1 signatures remain unchanged.
The stable Gemini declaration digest and signature are pinned by the
`existing_platform_declaration_v1_fixture_stays_byte_stable` test. Future
changes to the sidecar's signed fields require a new evidence format version and
domain separator.

## Host ABI & Platform Contract

Signed platform performance evidence (`id.platform-performance-evidence.v1`) sits alongside the living Roc host ABI contracts without altering any v1 wire export or `PlatformDeclaration::canonical_bytes()`:

- **Plaza ABI v1 (`roc-world`):** 16 `plaza_*` exports + linear `memory` (`plaza_abi_version() -> 1`, paired profile getters `plaza_compiler_dialect_version() -> 1` for `roc-v1` and `plaza_state_codec_version() -> 1` for `utf8-text-v1`) and 8 `roc_*` guest callbacks (`roc_init`, `roc_update`, `roc_view`, `roc_layout`, `roc_records`, `roc_wants`, `roc_snapshot`, `roc_restore`), verified in [`ABI.md`](../../examples/roc-world/ABI.md), [`host.zig`](../../examples/roc-world/host/src/host.zig), and [`sandbox.rs`](../../crates/id-worlds/src/sandbox.rs).
- **Web Wasm ABI v1 (`roc-web-wasm`):** 14 `web_*` exports (`12` required plus `2` optional diagnostic exports `web_error_ptr`/`web_error_len`) + linear `memory` (`web_abi_version() -> 1`) and the same 8 `roc_*` guest callbacks, verified in [`ABI.md`](../../examples/roc-web-wasm/ABI.md) and [`host.zig`](../../examples/roc-web-wasm/host/src/host.zig).
- **Native stdio (`roc-stdio`):** 3-callback native `x64musl` and `arm64musl` platform (`roc_init`, `roc_update`, `roc_view`) in [`platform.roc`](../../examples/roc-stdio/platform.roc), omitting `layout`, `records`, `wants`, `snapshot`, and `restore`.
- **Capability governance:** Runtime capability negotiation (`roc_wants`) is governed by [`WANTS_PROTOCOL.md`](../../crates/id-caps/WANTS_PROTOCOL.md) and [`ABI.md#capability-protocol`](../../examples/roc-world/ABI.md#capability-protocol).
- **Measurement runner & regression test:** [`platform_performance_measure.rs`](../../crates/id-caps/examples/platform_performance_measure.rs) produces the signed sidecars and [`measured_profile_budget.rs`](../../crates/id-caps/tests/measured_profile_budget.rs) replays the retained profile evidence offline.
- **Scheduled CI & patch-series exchange:** [`doc/fleet-schedule-registry.md`](../../../../doc/fleet-schedule-registry.md) tracks scheduled workflows including [`.github/workflows/id-check.yml`](../../../../.github/workflows/id-check.yml) (`41 8 * * *` UTC daily + `workflow_dispatch`, `5`–`60` min per-job timeouts) and [`.github/workflows/id-roc-game.yml`](../../../../.github/workflows/id-roc-game.yml) (`17 7 * * *` UTC daily + `workflow_dispatch`); patch bundles follow [`doc/living/patch-series-exchange.md`](../../../../doc/living/patch-series-exchange.md).
