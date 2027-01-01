// Invoked only by the local shell cartridge mode, using Node 24 --permission.
// stdin: u32be length + UTF-8 JSON command, optionally followed by ROM bytes.
// stdout: u32be length + JSON metadata, then width * height * 4 RGBA bytes.
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, readSync, writeSync } from "node:fs";
import { pathToFileURL } from "node:url";

if (process.argv.length !== 3 || !process.permission ||
    process.permission.has("child") || process.permission.has("worker")) {
  throw Error("Expected restricted cartridge host with bundle root and system ID");
}
const root = pathToFileURL(process.argv[1] + "/");
const systemId = process.argv[2];
const read = path => readFileSync(new URL(path, root));
const json = path => JSON.parse(read(path).toString("utf8"));
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
globalThis.fetch = () => { throw Error("Offline cartridge host refused a network request"); };

function receive(length) {
  const buf = Buffer.alloc(length);
  for (let offset = 0; offset < length;) {
    const count = readSync(0, buf, offset, length - offset);
    if (!count) throw Error("Truncated cartridge request");
    offset += count;
  }
  return buf;
}

function send(bytes) {
  for (let offset = 0; offset < bytes.length;) {
    const count = writeSync(1, bytes, offset, bytes.length - offset);
    if (!count) throw Error("Closed cartridge presenter");
    offset += count;
  }
}

const { BUILTIN_SYSTEMS } = await import(new URL("platforms/system-registry.mjs", root));
const { loadLocalCartridgeWithAdapter, mapKeyboardEventToAdapterKey } =
  await import(new URL("system/system.mjs", root));
const sys = BUILTIN_SYSTEMS.find(s => s.systemId === systemId);
if (!sys) throw Error("Unknown machine");
const modulePath = sys.adapterModule.replace(/^pkgs\/id-explorer\//, "");
const family = /^platforms\/adapters\/([a-z0-9-]+)\.mjs$/.exec(modulePath)?.[1];
if (!family) throw Error("Invalid registry module");
const notice = json("platforms/notices/" + (family === "chip8" ? "chip8-archive" : family) + ".json");
if (!notice.spdx || !notice.attribution || !notice.evidence) throw Error("Incomplete attribution");
const dir = "platforms/fixtures/" + family + "/";
const options = {};
if (family === "chip8") options.profileId = sys.profileId;
if (systemId === "gbc") options.systemId = systemId;
if (family !== "wasm4" && family !== "microw8") {
  const key = family === "nes" ? "wasmBytes" : family === "gb" ? "coreWasm" : "coreWasmBytes";
  options[key] = new Uint8Array(read(dir + "core/" + family.replaceAll("-", "_") + "_core.wasm"));
}
const mod = await import(new URL(modulePath, root));
const adapter = mod.createAdapter(options);
const check = result => {
  if (result?.ok === false) throw Error(systemId + ": " + result.code);
  return result;
};
let saved;
let guestHash;
let paused = false;
let credit;

async function load(command) {
  if (!Number.isSafeInteger(command.size) || command.size < 0 || command.size > 16 * 1024 * 1024)
    throw Error("Invalid cartridge size");
  if (command.size > 0) {
    const bytes = new Uint8Array(receive(command.size));
    check(await loadLocalCartridgeWithAdapter({ adapter, bytes, filename: command.filename, sys }));
    guestHash = digest(bytes);
    credit = "Personal file. Keep the author's license with your copy.";
  } else {
    const entry = json(dir + "manifest.json").find(e =>
      e.systemId === systemId && e.quirks?.negativeFixture !== true);
    if (!entry) throw Error("Missing positive fixture");
    // Resolve only a positive, digest-pinned first-party fixture. The manifest
    // never supplies a filesystem path or a module name.
    const found = readdirSync(new URL(dir, root), { withFileTypes: true })
      .filter(file => file.isFile()).map(file => file.name).find(name =>
      /^[a-z0-9_.-]+$/i.test(name) &&
      digest(read(dir + name)) === entry.sha256);
    if (!found) throw Error("No approved fixture with matching digest for " + systemId);
    const bytes = new Uint8Array(read(dir + found));
    guestHash = digest(bytes);
    const identity = { cartId: entry.cartridgeId, profileId: sys.profileId };
    check(adapter.validate(bytes, identity));
    check(await adapter.load(bytes, identity));
    credit = entry.title + " · " + entry.creator + " · " + entry.spdx;
  }
  const result = check(adapter.runFrame());
  if (result?.completed === false) check(adapter.runFrame());
}

function present(first) {
  const { width, height, rgba, text } = adapter.getFrame();
  if (![width, height].every(v => Number.isInteger(v) && v > 0 && v <= 2048) ||
      !ArrayBuffer.isView(rgba) || rgba.byteLength !== width * height * 4)
    throw Error("Invalid framebuffer");
  const meta = Buffer.from(JSON.stringify({
    systemId, width, height, paused, saved: Boolean(saved),
    text: typeof text === "string" ? text.slice(-4096) : "",
    ...(first ? { profile: sys.profileId, guestHash, credit,
      notice: notice.attribution + " · " + notice.spdx } : {}),
  }));
  const header = Buffer.alloc(4);
  header.writeUInt32BE(meta.length);
  send(header);
  send(meta);
  send(Buffer.from(rgba.buffer, rgba.byteOffset, rgba.byteLength));
}

for (;;) {
  const length = receive(4).readUInt32BE();
  if (!length || length > 65536) throw Error("Invalid command size");
  const msg = JSON.parse(receive(length).toString("utf8"));
  if (msg.op === "quit") break;
  const first = !guestHash;
  if (first) {
    if (msg.op !== "load") throw Error("Missing initial cartridge");
    await load(msg);
  } else {
    switch (msg.op) {
      case "frame":
        for (const key of msg.down ?? []) {
          const mapped = mapKeyboardEventToAdapterKey({ key }, systemId);
          if (mapped) adapter.keyDown(mapped);
        }
        if (msg.line) check(adapter.sendText(msg.line));
        if (!paused || msg.step) check(adapter.runFrame({ force: true }));
        for (const key of msg.up ?? []) {
          const mapped = mapKeyboardEventToAdapterKey({ key }, systemId);
          if (mapped) adapter.keyUp(mapped);
        }
        break;
      case "pause": paused = !paused; break;
      case "save": {
        const result = check(adapter.snapshot());
        if (!result?.envelope) throw Error("Snapshot missing save envelope");
        saved = structuredClone(result.envelope);
        break;
      }
      case "restore":
        if (saved) check(adapter.restore(structuredClone(saved)));
        break;
      case "reset": check(adapter.resetSameRom()); break;
      default: throw Error("Invalid cartridge command");
    }
  }
  present(first);
}
adapter.eject();
