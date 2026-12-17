# Deterministic network and storage simulator example

This dependency-free example simulates delivery timing, loss windows and
journal recovery in memory. It neither runs a live ID peer nor opens sockets
or writes a real journal. The script compiles the test harness into a temporary
directory and removes it even when a test fails.

Run via Fleet against a pushed ref, not on the laptop or sandbox:

```sh
fleet queue dispatch --repo developing-today/code --ref "$ref" \
  --command 'nix develop ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh' \
  --dispatch --json
```

Omit the argument to run all suites. To reproduce one failure, append its
fully qualified test name to the script invocation:

```text
nix develop ./pkgs/id --command bash pkgs/id/examples/id-netsim/verify.sh tests::partition_is_directional_and_heals_at_its_end
```

A misspelled test is an error, not a successful empty run. This verifies the
synthetic example only; it is not evidence of live-peer or cross-platform
conformance.
