# Hosted x86-64 measurements from run 53091288933

[Job 164403195207](https://github.com/developing-today/code/actions/runs/53091288933/job/164403195207) measured revision `1f5a24b56a728db886a8e6bef1ab246fdf32873a` before the ZZT optimization. The Intel Xeon 6975P-C runner used Node 24.24.0. These measurements cover 25 adapters and three native engines. They leave the physical Android and desktop ARM64 entries pending.

The [original ZIP](https://github.com/developing-today/code/actions/runs/53091288933/artifacts/18382642618) has SHA-256 `94684fb4e72562b2a7de21fe34ff98fff74bceba5b6e0c3b3f0a686a9909661e`. Both JSON files are byte copies. The existing five Node and Roc host references remain unchanged. The new ZZT result preserves the f39edb final state digest for comparison with later builds. Earlier hardware and digest combinations stay available.

Run `sha256sum -c SHA256SUMS` here and `python3 -m unittest pkgs/id/benchmarks/vm/test_vm_bench.py` at the repository root in CI.
