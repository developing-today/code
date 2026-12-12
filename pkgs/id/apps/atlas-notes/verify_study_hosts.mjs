#!/usr/bin/env node
// From pkgs/id/apps/atlas-notes after building Study Cards web and stdio.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

const cwd = fileURLToPath(new URL("./", import.meta.url));
const fixtures = JSON.parse(execFileSync("python3", ["-B", "-c", [
  "import tempfile, json",
  "from pathlib import Path",
  "from verify_study import Notebook",
  "from study_transfer import Study, MAX_CARDS",
  "from citation import create",
  "with tempfile.TemporaryDirectory() as tmp:",
  "    service = Study(Path(tmp) / 'fixture')",
  "    notebook = Notebook()",
  "    record = create(notebook.doc, dict(type='TextQuoteSelector', exact='Café', prefix='adjacent to ', suffix=' secret🍏'))",
  "    def send(op, **fields):",
  "        return service.handle(dict(session='a', op=op, **fields), notebook)",
  "    for i in range(MAX_CARDS):",
  "        key = send('preview', citation=record, question='🍏'*64)['id']",
  "        send('confirm', id=key)",
  "        if i == 0: first = send('deck')",
  "    print(json.dumps([first, send('copy', id=key), send('deck')]))",
].join("\n")], { cwd, encoding: "utf8" }));
const wasm = readFileSync(new URL("../study/web/study-web.wasm", import.meta.url));
for (const deck of fixtures) {
  const encoded = JSON.stringify(deck);
  const browser = await WebWasmApp.instantiate(wasm, 0n);
  browser.update(1, JSON.stringify({ kind: "submit", action_id: "import_deck", values: { deck: encoded } }));
  assert.deepEqual(JSON.parse(browser.records().deck_export), deck);
  const terminal = execFileSync("../study/stdio/study-stdio", [], {
    input: "import " + encoded + "\ndeck\nquit\n", cwd, encoding: "utf8", timeout: 20000,
  });
  const line = terminal.split("\n").find(row => row.includes("DECK_JSON "));
  assert.ok(line, "terminal should return a portable deck");
  assert.deepEqual(JSON.parse(line.slice(line.indexOf("DECK_JSON ") + 10)), deck);
  console.log("PASS Atlas → Study web and terminal", deck.cards.length, deck.cards[0].answer_mode, Buffer.byteLength(encoded), "bytes");
}
