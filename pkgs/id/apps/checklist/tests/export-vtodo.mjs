// Exercise the compiled terminal executable and the browser's actual wasm runtime.
// Usage: node export-vtodo.mjs 'EXPORT COMMAND' OUTPUT_DIRECTORY
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { WebWasmApp } from "../../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 4) throw new Error("Expected an export command and an existing output directory");
const [command, directory] = process.argv.slice(2);
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const title = "Call Zoë; " + "café, ".repeat(12) + "tomorrow";
const commands = [
  "list other", "add other-do-not-export Unrelated private task",
  "list errands", "add remove-me Obsolete task", "delete remove-me",
  "add open-task " + title, "add completed-task Buy milk", "check completed-task",
  "filter open", command, command,
];

const frame = /(?:^|\n)(BEGIN:VCALENDAR\r\n[\s\S]*?\r\nEND:VCALENDAR\r\n)/g;
function calendars(text) {
  return [...text.matchAll(frame)].map((m) => m[1]);
}

const native = spawnSync(join(root, "stdio/checklist-stdio"), [], {
  input: commands.join("\n") + "\n",
  encoding: "utf8",
});
if (native.error) throw native.error;
assert.equal(native.status, 0, native.stderr);
const terminal = calendars(native.stdout);
assert.equal(terminal.length, 2, "terminal must emit both complete exports");
assert.equal(terminal[0], terminal[1], "export changed without an intervening edit");

const bytes = await readFile(join(root, "web/checklist-web.wasm"));
const browser = await WebWasmApp.instantiate(bytes, 0n);
for (const line of commands) browser.update(1, line);
function viewStrings(value) {
  if (typeof value === "string") return [value];
  if (typeof value !== "object" || value === null) return [];
  return Object.values(value).flatMap(viewStrings);
}
const raw = browser.view();
const strings = raw.startsWith("{") ? viewStrings(JSON.parse(raw)) : [raw];
const visible = [...new Set(strings.flatMap(calendars))];
assert.equal(visible.length, 1, "browser view must expose the complete export");
assert.equal(visible[0], terminal[0], "browser and terminal export bytes differ");
await writeFile(join(directory, "web.ics"), visible[0]);
await writeFile(join(directory, "terminal.ics"), terminal[0]);
