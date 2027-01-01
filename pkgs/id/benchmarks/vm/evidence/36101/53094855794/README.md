# Hosted AMD EPYC measurements from run 53094855794

[Job 164414431872](https://github.com/developing-today/code/actions/runs/53094855794/job/164414431872) passed on an AMD EPYC 7763 64-Core Processor with Node 24.24.0 at revision `faa5c1f9a947c76bdb00fa77a22ef31545e5bc4c`. The ARM job failed on ZZT and supplies no rows here. These six files contain 25 adapter profiles, two built-in workloads, three native engines and three Roc host workloads. The hardware, runner version and isolation are part of the comparison. The three physical targets remain pending.

The [original x86 ZIP](https://github.com/developing-today/code/actions/runs/53094855794/artifacts/18385366066) has SHA-256 `f218fc278fbf5d9cd109026ef89dcffbd2490410378ea54526c4bdf7bb4a3883`. The suite files are byte copies. All 33 workload identities match the [earlier Intel artifact](https://github.com/developing-today/code/actions/runs/53091288933/artifacts/18382642618), including the metered WASM-4 guest with 145 fuel units. ZZT ran before the incremental rendering change in #36337.

Verify the files with `sha256sum -c SHA256SUMS` here. Run `python3 -m unittest pkgs/id/benchmarks/vm/test_vm_bench.py` at the repository root in CI.
