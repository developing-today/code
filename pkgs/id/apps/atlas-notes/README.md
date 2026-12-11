# Atlas Notes

Find a remembered note, inspect its match and permitted one-hop links, and open its exact revision. The browser and terminal read one unpacked app manifest and call the same local service. The bundled notebook is synthetic and the service has one synthetic reader. The manifest declares its CLI and direct HTTP interfaces. The app uses the local-service launcher; the roster’s Roc platform column consequently has no declared Roc hosts.

## Run the app

Use Python 3.11+, the `id-atlas-notes` executable from the ID workspace's `id-core` package, and an `atlas-search` executable with `serve --local-db`. Put both on PATH. Run from the repository root or `pkgs/id`, or set `ID_APPS_DIR` to the directory containing the unpacked app.

```sh
id-atlas-notes --port 18690
```

Open [Atlas Notes](http://127.0.0.1:18690/atlas-notes) in a browser. In a second terminal, run the following command.

```sh
id-atlas-notes text --port 18690
```

Search for `orchard`. In the terminal, enter `search orchard`, `inspect 1` and `open 1`. In the browser, enter the same words, inspect the first hit, then open it. Both show `note-a` at revision `r2`, published as `pub-a2`. The note reads “The orchard ledger records spring grafts.” Searching for `quasarzz` returns an empty list.

The ID workspace builds the launcher with `cargo build --locked -p id-core --bin id-atlas-notes`. The Atlas workspace builds the service with `cargo build --locked -p atlas-search --bin atlas-search`. To install the launcher from a source checkout, use `cargo install --locked --path pkgs/id/crates/id-core --bin id-atlas-notes` and retain the unpacked app directory. Run the builds through Fleet when working in this repository.

## Retrieval and authority

The default launches an isolated real Atlas HTTP service, using a fresh SQLite FTS index of the permitted current revisions, a temporary service config and a process-local credential. The client calls Atlas's synchronous `POST /v1/search` endpoint with FTS mode. For an explicitly chosen binary, pass `--atlas-binary /path/to/atlas-search`. The optional `--fixture` mode exercises ID's exact Rust reference with no Atlas process. The terminal and browser use the same Rust open check in both modes.

`notebook.json` supplies the example source revisions and their publication IDs. Both the physically indexed rows and the individually disclosed links are checked against the reader policy. Browser and terminal may submit search text, an opaque receipt and a result index. The service owns source records, reader membership and policy. A policy file supplied with `--policy PATH` can narrow the synthetic reader's revision and edge lists. Replace it atomically and advance its epoch when permissions change. A stale receipt is rejected before returning note text. After a change, restart the real service to regenerate its physical index.

The app binds to loopback and serves a single synthetic reader. Connecting a private notebook requires a real authenticated ID reader binding. Authenticated user-owned notebooks and recovery after a grant change are tracked in [#21887](https://github.com/developing-today/code/issues/21887).

## Verification

Run from the repo root with absolute executable paths. The policy oracle starts the real launcher, checks exact text access and links, rejects a forged receipt, changes reader policy, and proves that opening the previous hit fails.

```sh
python3 pkgs/id/apps/atlas-notes/verify_policy.py --binary /path/to/id-atlas-notes --atlas-binary /path/to/atlas-search
python3 pkgs/id/apps/atlas-notes/verify_policy.py --binary /path/to/id-atlas-notes
python3 pkgs/id/apps/atlas-notes/stdio/verify_session.py --port 18690 --binary /path/to/id-atlas-notes
```

With the app listening, the browser smoke runs from `pkgs/id/e2e` with `ATLAS_NOTES_BASE_URL=http://127.0.0.1:18690 npx playwright test -c atlas-notes.config.ts`.
