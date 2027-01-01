# Hosted EPYC 9V45 measurements from main

[Job 164515640383](https://github.com/developing-today/code/actions/runs/53127277452/job/164515640383) ran at `90cc609fdb09b143a36af52eb0a3b4d903687738` with Node 24.24.0 on an AMD EPYC 9V45 96-Core Processor. The [original x86-64 ZIP](https://github.com/developing-today/code/actions/runs/53127277452/artifacts/18397700620) has SHA-256 `76c57c197e0fadc49d307ed261a6062e82e0372882a927f597be1ce6300d4524`. Verify the six unmodified suites with `sha256sum -c SHA256SUMS` here.

The two built-ins and three Roc hosts independently repeat the [earlier measurements](../53083185148/). Those five original references remain in place. Only the 25 adapter profiles and three native engines enter the baseline from this run. They are first observations on this CPU. The WASM-4 adapter recorded a peak of 145 fuel units per frame. No physical-device measurements are inferred.
