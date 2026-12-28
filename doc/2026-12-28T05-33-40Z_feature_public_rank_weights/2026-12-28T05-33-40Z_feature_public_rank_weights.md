# Public readback of a ranking decision's weights

[#32463](https://github.com/developing-today/code/issues/32463) requires effective ranking weights to be publicly readable. The existing [policy service](../../pkgs/id-explorer/src/namespace-weights.mjs) publishes immutable numeric records when preparing a typed search. The worker has no HTTP path from a trace version to that document.

Allow a reader to retrieve one already published vector from the global catalog by its full graph ID. Advertise the path in graph discovery. Validate at both boundaries and forward no cookies, actor assertions, query parameters, signing keys or social data. Never create a policy, select a reader or initiate a search on this path. Only a verified positive response is immutable. Keep policy history, raw ranking traces and account membership private.

## Verified when

Use the deployed worker entry point in an isolated local workerd environment. Prepare signed generic and per-reader weights using the existing catalog. Retrieve an old and new version without an account and independently recompute each graph ID. Check unsupported methods, malformed and missing IDs, corrupt rows, private policy IDs and extra query selectors. Verify empty catalogs and read-only lookup. Do not release the worker as part of this change.
