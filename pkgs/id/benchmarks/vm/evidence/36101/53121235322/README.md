# Hosted ARM64 measurements from run 53121235322

[Job 164496749399](https://github.com/developing-today/code/actions/runs/53121235322/job/164496749399) ran on ARM model `0x41/0xd84` with Node 22.24.0 at revision `f62cae216494ce2ca7f4c90cc6a6151c9be37fc3`. The six suites contain 25 adapter profiles, two built-in workloads, three native engines and three Roc host workloads. Each executed 120 ticks without a skipped tick. These are independent repetitions of the [earlier main measurements](../53115515737/) on the same model. Only the earlier rows are included in the baseline. The earlier `0xd49` rows and all three physical-device requests are retained.

The [ARM64 artifact](https://github.com/developing-today/code/actions/runs/53121235322/artifacts/18395015666) has ZIP SHA-256 `bf5fc9c1acb74f7ca8c76620abb0faa122060e5d40a72dd47c4031702400702a`. The selected files are byte copies. Use `sha256sum -c SHA256SUMS` here and `python3 -m unittest pkgs/id/benchmarks/vm/test_vm_bench.py` at repository root in CI.

## Hosted x86-64 measurements

[Job 164496749748](https://github.com/developing-today/code/actions/runs/53121235322/job/164496749748) used an Intel Xeon Platinum 8370C and Node 24.24.0 at the same revision as the ARM job. The [x86-64 ZIP](https://github.com/developing-today/code/actions/runs/53121235322/artifacts/18395960362) has SHA-256 `87acde433781a41b7b75466c46a20e7a7cc8ce24709a8b74a45dda0ed9726551`. The six benchmark suites are byte copies.

The two built-in and three Roc host workloads repeat the [earlier 8370C run](../53077266250/). Only the earlier five rows enter the baseline. The 25 adapter profiles and three native engines are first measurements on this model. They provide references for future runs and have no independent repeat here. The 6975P-C, AMD and ARM references and all three physical-device requests remain in place.
