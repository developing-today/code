# Hosted ARM64 measurements from run 53121235322

[Job 164496749399](https://github.com/developing-today/code/actions/runs/53121235322/job/164496749399) ran on ARM model `0x41/0xd84` with Node 22.24.0 at revision `f62cae216494ce2ca7f4c90cc6a6151c9be37fc3`. The six suites contain 25 adapter profiles, two built-in workloads, three native engines and three Roc host workloads. Each executed 120 ticks without a skipped tick. These are the first references for this hosted model. A repeat on matching hardware is still needed to assess changes. The earlier `0xd49` rows and all three physical-device requests are retained.

The [ARM64 artifact](https://github.com/developing-today/code/actions/runs/53121235322/artifacts/18395015666) has ZIP SHA-256 `bf5fc9c1acb74f7ca8c76620abb0faa122060e5d40a72dd47c4031702400702a`. The selected files are byte copies. Use `sha256sum -c SHA256SUMS` here and `python3 -m unittest pkgs/id/benchmarks/vm/test_vm_bench.py` at repository root in CI.
