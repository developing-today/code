# VM benchmark reference runs for #36101

The two GitHub-hosted Linux jobs in [run 53075761273](https://github.com/developing-today/code/actions/runs/53075761273) ran checkout `89144d77dd26da0b3153d9e28c8deba340bf9104` on 2027-01-01 UTC. PR #36108 merged that change as `3bceaabc1bd2ddb265d72d9fa11f205c9c99fbcc`. The JSON files preserve the extracted artifact bytes. SHA-256 values below cover the original ZIP archives.

| Runner | Job                                                                                                | Artifact    | SHA-256                                                            |
| ------ | -------------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------ |
| x86_64 | [164353651009](https://github.com/developing-today/code/actions/runs/53075761273/job/164353651009) | 18375757153 | `8a4604cb374c112414b9593e1f0211426786516e5214e2b70add46266f3f5223` |
| ARM64  | [164353650710](https://github.com/developing-today/code/actions/runs/53075761273/job/164353650710) | 18376120862 | `1256ed8005717f77df12b59a2b799206c8c920d4337d79394750efd947d19413` |

The [SHA256SUMS](SHA256SUMS) file lists the extracted JSON files from this run. From this directory, run `sha256sum --check --strict SHA256SUMS` to verify those files. Additional run directories carry their own manifests. The ID `biome-check` derivation compares the complete JSON inventory with all manifests before formatting project sources.

## What these runs measure

The `browser-wasm` rows use Node/V8. The three `native` profiles per architecture use the Roc stdio host. Each ran three repetitions of 120 frames. The ARM64 native comparison also ran five repetitions per engine with Wasmtime AOT and Wasmi. All twelve records report 120 executed ticks, no skipped ticks and matching final digests. The x86_64 CHIP-8 stdio sample missed one 16.7 ms frame deadline. Its maximum frame took 40.372277 ms. The p95 budget passed and simulation advanced every tick. Recheck the outlier before interpreting this as sustained 60 Hz performance.

These isolated runs give CI baselines only. Keep them separate from the developer machine and the three physical targets on #32784. The ARM64 runner reported an unknown CPU model. Do not use that label alone to infer equal hardware. There is no physical WebView, presenter, power, thermal or hosted-request measurement here.

## Replay the budget checks from the repository root

```bash
set -euo pipefail
vm=pkgs/id/benchmarks/vm
for result in "$vm"/evidence/36101/{arm64,x86_64}/{vm-bench*.json,vm-bench-stdio/*.json}; do
  case "$result" in *-summary.json) continue ;; esac
  python3 "$vm/check_regression.py" --results "$result" \
    --baseline "$vm/baselines.json" --thresholds "$vm/alerting-thresholds.json" --strict-budgets
done
```

A missing or incomparable reference still requires follow-up. The strict budget check applies separately from a relative comparison.
