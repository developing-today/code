# Pull a public HTTPS mirror into ID

The central mirror option for #28058 extends `id-replay fetch` with explicit
inventory mode. It uses the same isolated graph, signature checks, storage
budgets and fail-closed HTTPS origin rules as the single-object path. Start
with a pin obtained independently of the listing. No background job runs.

```sh
id-replay --store public --pin "$PIN" fetch --origin "$ORIGIN" --mirror --pages 4
id-replay --store public --pin "$PIN" fetch --origin "$ORIGIN" --mirror --cursor="$NEXT"
```

Set ORIGIN to a bare HTTPS origin. Stop the local replay server first because
the graph is exclusive. Each successful page prints one JSON line including
`copied`, `quarantined` and `next`. Continue with the last non-null `next` as
an opaque cursor until it is null. Keep the origin, pins and scope unchanged
during a scan. An empty page can still have a continuation. Retry the previous
cursor after interruption. Already stored hashes are skipped. Restart at the
first page to catch objects inserted behind the cursor or after a pin change.

The default is one page. Each invocation supports up to eight sequential pages,
100 IDs per page, 64 KiB per listing, 4 MiB per envelope and a two-minute
deadline per page. Every GET has a 30-second timeout. No redirects, uploads,
credentials or provider-supplied object URLs are supported. The graph's finite
capacity still applies. Stop on error and plan additional capacity before
resuming. Removing the replica directory from the serving configuration
rolls back publication without deleting evidence.

The global `--include-untrusted` flag before `fetch` explicitly requests
quarantined inventory. Even a provider's official label is advisory. The
reader independently verifies each exact object and quarantines signatures
that its pins do not authenticate. No object is executed or scored.

Verified when deterministic endpoint fixtures demonstrate exclusive cursor
handling, scope filtering, same-origin path construction, bounded listings,
retry without duplicate reads and failure on digest mismatch. The fixture
does not establish availability of a public deployment.
