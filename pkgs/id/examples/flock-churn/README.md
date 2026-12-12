# Flock churn

This standalone experiment for [#22771](https://github.com/developing-today/code/issues/22771)
compares structural changes and membership queries. [Flock Lab](../flock-lab/README.md)
measures a fixed population. No viewer, network or CLI dependency is required here.

A deterministic synthetic tape replaces one generation at a time, reassigns
groups and changes tags. Each host must match the sorted-map reference for every
exported row and every query result. Run one worker per process to separate
per-engine peak memory and execution time. Keep the simpler option when ranges
overlap.
