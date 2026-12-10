# `pkgs/id` unit suite profile — #15142

## Measurement

- Target: `developing-today/code` `main` at `9bcfba28f96151fa428d138dfc248633653a59ae`.
- Run: [46932875432](https://github.com/developing-today/fleet/actions/runs/46932875432), GitHub-hosted Linux (`developing-today/fleet`, Ubuntu 24.04).
- Command: `cd pkgs/id && ./scripts/build.sh assets debug >/dev/null 2>&1 && CARGO_BUILD_JOBS=2 nix shell nixpkgs#cargo-nextest -c cargo nextest run --all-features --lib --no-fail-fast --profile ci`.
- Result: nextest execution wall **295.829s**; **6,984 passed, 0 failed, 19 skipped**. The ≤120s target remains unmet.
- Summed per-test duration: **1,176.611s** across 6,984 tests (3.98× the wall time).

The per-crate totals below are sums of the individual durations printed by nextest, not exclusive CPU time. All 6,984 result lines were parsed from the run log. The workflow did not retain an artifact for this manual dispatch, so the run log is the raw per-test record.

## Per-crate timings

| Crate                | Tests | Summed test time |
| -------------------- | ----: | ---------------: |
| `id-worlds`          | 1,660 |         325.230s |
| `id-events`          |   455 |         149.766s |
| `id-groups`          |   123 |         133.952s |
| `id`                 |   773 |         133.815s |
| `id-directory`       |   312 |         106.820s |
| `id-cli`             |   817 |          93.737s |
| `id-core`            |   715 |          79.407s |
| `id-sync`            |   351 |          77.367s |
| `id-web`             |   847 |          47.959s |
| `id-store`           |   383 |          18.596s |
| `id-caps`            |   404 |           8.664s |
| `id-import-atproto`  |    52 |           0.632s |
| `id-pg`              |    45 |           0.298s |
| `id-import-notion`   |    34 |           0.244s |
| `id-client`          |     3 |           0.047s |
| `id-config`          |     4 |           0.029s |
| `id-platform-gemini` |     2 |           0.015s |
| `id-render`          |     2 |           0.015s |
| `id-platform-html`   |     1 |           0.010s |
| `id-platform-gopher` |     1 |           0.008s |

`id-worlds` accounts for the largest summed time (325.230s); `id-events`, `id-groups`, and the root `id` crate follow. The crate totals point to several independent costs rather than one dominant crate.

## Slowest tests

|    Time | Crate          | Test                                                                                   |
| ------: | -------------- | -------------------------------------------------------------------------------------- |
| 38.670s | `id-cli`       | `commands::serve::tests::serve_group_warnings_fire_once_at_each_size_threshold`        |
| 27.974s | `id-events`    | `event_store::sync::tests::test_an_interrupted_session_restarts_without_duplicates`    |
| 27.795s | `id-worlds`    | `sandbox::tests::bytes_per_frame_baseline_for_checked_in_examples`                     |
| 26.764s | `id-directory` | `keyset::tests::generated_histories_fold_to_the_model_state`                           |
| 23.865s | `id-events`    | `event_store::sync::tests::test_loopback_converges_for_mixed_k_and_t`                  |
| 23.116s | `id-worlds`    | `world_replication_net::tests::writer_outage_and_restart_resync_without_journal_drift` |
| 19.146s | `id-worlds`    | `sandbox::tests::checked_in_examples_stay_within_fuel_budgets`                         |
| 18.898s | `id-groups`    | `encryption::tests::test_a_refused_change_above_the_cap_loses_no_merge`                |
| 18.639s | `id`           | `artifact::tests::a_pull_of_maximum_size_documents_takes_several_pages`                |
| 18.247s | `id-cli`       | `commands::serve::tests::serve_group_warnings_evaluate_custom_groups_log`              |
| 17.584s | `id-groups`    | `encryption::tests::test_a_group_above_32_heads_merges_and_publishes_again`            |
| 17.007s | `id-sync`      | `federation::record_store::tests::restart_matches_the_in_memory_model`                 |

## Comparison and next slice

The previous full-suite measurement, run 46709392062, reported 179.599s for 6,973 tests on another Fleet runner, with one failure. This run used a different runner surface and a different nextest profile; it is not a hardware-matched before/after comparison. The previously failing `checked_in_session_snapshot_hashes_are_stable` test passed in this run; no failures appeared.

Next measured cut: profile and reduce `id-cli::commands::serve::tests::serve_group_warnings_fire_once_at_each_size_threshold` (38.670s), preserving its threshold assertions, then remeasure on the same runner surface. Keep the ≥6,984 passing-test coverage intact.
