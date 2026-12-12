# notes-wall — App development tutorial app

A pure Roc app written once (`core/`) and bound to three platforms by thin
shims (`program/` roc-world, `web/` roc-web-wasm, `stdio/` roc-stdio), with one
declared platform specialization in the sidecar `specializations.toml`
(designed Track D format, validated here, not yet read by any host — IDEA-0447).

Walk-through: `pkgs/id/book/development/app-development.md`
("App development: one app on web, terminal, HTTP and Gemini").

```sh
bash verify.sh   # roc test, three builds, specialization check, run on
                 # stdio, web Wasm and a live `id serve` (HTTP, Gemini, telnet)
```

Commands: `add <text>`, `clear`, `export`. Build outputs (`*.wasm`, `*-stdio`)
are gitignored. The app is kept out of `apps/` so it does not change the app
set `id serve` loads by default or the counts host tests assert.
