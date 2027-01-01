# Hosted ARM64 references for #36101

[Job 164394559081](https://github.com/developing-today/code/actions/runs/53088560192/job/164394559081) ran revision `92fba70582ef1cebfaa50bd600de2f70fe34ae5b` on 2027-01-01 UTC. The ZIP for [artifact 18381352915](https://github.com/developing-today/code/actions/runs/53088560192/artifacts/18381352915) has SHA-256 `dcf11b1981f5bc9bfdb28d65967edfd4daff2eaa874bff800de921fcb413e89c`. The six result files under `arm64/` preserve the original JSON. The archive also contains diagnostics, sensor samples and a derived summary, which do not serve as timing references.

This was an isolated GitHub-hosted Linux runner with four CPUs reporting `arm64 0x41/0xd49`, running Node 22.24.0. It supplies 25 Node adapter rows, two Node/V8 microbenchmarks, three native Roc stdio profiles and three native engines. Each row records 120 executed ticks, zero skipped ticks and matching final digests. The native engines ran five repetitions. All other measurements used three. The PSX restore took 23.6946 ms against a 25 ms ceiling. Repeat on an equivalent runner to check headroom.

The proposed references retain the existing CPU, architecture, runtime, workload and digest comparisons. Keep all three physical targets pending on #32784. No hosted measurement describes a physical desktop, WebView, browser presenter or power usage.

Run the archive and baseline checks in CI from the repository root.

```sh
python3 -m unittest pkgs/id/benchmarks/vm/test_vm_bench.py
```
