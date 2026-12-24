// Run with node browser-oracle.mjs from this directory. No arguments.
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("usage: node browser-oracle.mjs");
const app = await WebWasmApp.instantiate(await readFile("../../apps/study/web/study-web.wasm"), 0n);
const deck = (await readFile("../../apps/study/examples/si-prefixes.json", "utf8")).trim();
const commands = ["import " + deck, "next", "show", "remember", "next", "show", "miss", "day 1", "next"];
const records = commands.map(command => {
  app.update(1, command);
  return app.records();
});
process.stdout.write(JSON.stringify(records));
