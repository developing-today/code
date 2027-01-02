# id-search-launchpad — prototype

Launchpad: instant local search (web/APK) + graph-query notebooks → Atlas files.
Design: [DESIGN.md](DESIGN.md).

## Run

```sh
PYTHONPATH=python python3 -m launchpad.server   # http://127.0.0.1:8765/web/
python3 notebooks/run_notebook.py               # graph query -> out/atlas/
python3 -m unittest discover -s tests -v        # Python tests
node --test tests/test_core.mjs                 # JS tests
```

## Layout

- `web/` — PWA: `search-core.js` (index+ranking+escalator, pure),
  `stable-stack.js` (scroll-stable streaming merge, pure), `index-worker.js`,
  `sw.js` (precache + background catalog sync), `app.js`, `index.html`, manifest
- `apk/` — Capacitor/TWA shell notes + config (same web core)
- `python/launchpad/` — ranking mirror, `summarize.py` (graph→Atlas), server stub
- `notebooks/` — `graph_query_to_atlas.ipynb` (executed) + headless runner
- `data/sample.json` — sample docs (all 5 sources) + sample graph
- `out/atlas/` — generated `atlas.jsonl`, per-entity `.md`, `manifest.json`
- `tests/` — Python (6) + JS (`test_core.mjs`, `test_stable_stack.mjs`)
