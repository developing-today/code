# Toolroom

A local presenter for the existing [Lending Desk](../../apps/lending/core/App.roc) Wasm module. Open the generated file in a browser with local JavaScript and WebAssembly enabled. Choose a sample member, pick an item, then check it out or return it. Reload to clear the desk. Nothing is sent or persisted by this page.

**Save availability** asks Roc for its public glance records and builds a fresh, script-free snapshot. Only the equipment code, name and availability leave the desk. A status can change after export. The interactive demo contains the sample roster and is not a public status snapshot.

From this directory in the ID shell use the existing toolchains.

```sh
bash ../../apps/lending/web/build.sh
bash ../../apps/lending/stdio/build.sh
bun build.mjs /tmp/Toolroom.html
bun check.cjs /tmp/Toolroom.html
```

The check needs the project's e2e Playwright and Chromium. It runs offline at desktop and touch widths, compares the export with the native CSV, and opens the downloaded card. It tests a fixed synthetic catalog. Persistence, offline conflicts between independent writers and physical readers remain under [#22588](https://github.com/developing-today/code/issues/22588).
