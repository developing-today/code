# Toolroom

A local presenter for the existing [Lending Desk](../../apps/lending/core/App.roc) Wasm module. Open the generated file in a browser with local JavaScript and WebAssembly enabled. Choose a sample member, pick an item, then check it out or return it. Use **Show** to filter by availability or see only loans for the selected member. **Find equipment** searches by code and name, and combines with that filter without changing the desk. Press Enter on an exact equipment code to focus the matching card, without changing any loan. Hidden cards respect the current filter. The availability download always includes the whole catalog. Reload clears the desk unless you explicitly restore a private desk file. **Save private desk file** stores only the active sample loans; **Review private desk file** shows added or removed loans and changed borrowers without listing their codes. Choose **Replace desk** to apply the file exactly, **Add loans only** to keep existing loans and import new ones, or **Keep current loans** to cancel. Add-only import is unavailable when an equipment code is checked out to different borrowers in the two files. It does not import returns or resolve conflicts. If the desk changes during review, choose the file again. Keep these files private because they contain sample borrower codes. The page never uploads or automatically saves them.

**Save availability** asks Roc for its public glance records and builds a fresh, script-free snapshot. Only the equipment code, name and availability leave the desk. A status can change after export. The interactive demo contains the sample roster and is not a public status snapshot.

From this directory in the ID shell use the existing toolchains.

```sh
bash ../../apps/lending/web/build.sh
bash ../../apps/lending/stdio/build.sh
bun build.mjs /tmp/Toolroom.html
bun check.cjs /tmp/Toolroom.html
```

The check needs the project's e2e Playwright and Chromium. It runs offline at desktop and touch widths, compares the export with the native CSV, and opens the downloaded card. It tests a fixed synthetic catalog, including explicit save/reload/restore and refusal of a damaged file without changing open loans. Automatic host persistence, offline conflicts between independent writers and physical readers remain under [#22588](https://github.com/developing-today/code/issues/22588).
