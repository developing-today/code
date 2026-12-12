# Flock component experiment

This standalone crate stays outside the ID workspace and standard CLI dependency graph.
The optional replay feature adds Wasmtime's compiler to exercise a local typed component.
The normal contract tests use the same WIT bindings and need no dynamic compiler.

The experiment embeds the unchanged Roc web module next to an adapter with its own memory.
One batch of 1–256 observations crosses the component boundary. Compare its steering
against the normal web runtime without importing any WASI functions. Use trusted
synthetic data only. See [#22774](https://github.com/developing-today/code/issues/22774)
for qualification criteria.
