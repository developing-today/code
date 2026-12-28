// Private release review. Read one immutable, trusted pkgs/id build tree.
// Never execute a build script or turn the files into a publication approval.
import { createHash } from "node:crypto";
import { lstat, readdir, readFile, realpath } from "node:fs/promises";
import { posix as path } from "node:path";
import { digest, descriptor, MAX_PACK } from "../graph/pack.mjs";
import { defaultBudget } from "../player/isolation/sandbox.mjs";

const sha = data => createHash("sha256").update(data).digest("hex");
export const browserFolder = slug => slug === "notes-wall" ? "examples/tutorials/notes-wall" : "apps/" + slug;
const web = "examples/roc-web-wasm";
const platform = web + "/platform.roc";
const compactBuilder = web + "/build-compact.sh";
const compactApps = new Set([
  "boids-flock", "brass-lantern-if", "core-arena", "dragon-inn-door", "drive-time",
  "fifteen-puzzle", "file-explorer", "fillomino", "pet-feeding-calc", "race-pace-splits", "whiteboard",
]);
const host = web + "/targets/wasm32/host.wasm";
const utf8 = new TextDecoder("utf-8", { fatal: true });
const app = /^(?:apps\/[a-z0-9-]+|examples\/tutorials\/notes-wall)\/(?:core|game)\/main\.roc$/;
const library = /^(?:packages\/id-[a-z0-9-]+|examples\/roc-world)\/package\.roc$/;
function check(ok, file) {
  if (!ok) throw Error("builtin-source: " + file);
}

// Only the first-party web and package headers used by the browser build.
// A new layout needs explicit review. Reject unsupported fields or imports
// instead of silently truncating the inventory.
function imports(text, name, entry) {
  const code = text.replace(/^\s*#.*$/gm, "").trimStart();
  const header = /^(app|package)\s+\[([\w,\s]+)\]\s*(?:\{([^{}]*)\})?/.exec(code);
  check(header && header[1] === (entry ? "app" : "package"), name);
  const rest = code.slice(header[0].length).trim();
  const exposed = header[2].split(",").map(x => x.trim()).filter(Boolean);
  // Some package roots import one of their own exposed modules.
  const local = /^import\s+([A-Z]\w*)$/.exec(rest);
  check(entry ? !rest.startsWith("{") : !rest || (local && exposed.includes(local[1])), name);
  const edges = new Map();
  for (const item of (header[3] ?? "").split(",")) {
    if (!item.trim()) continue;
    const field = /^\s*([a-z][\w]*)\s*:\s*(platform\s+)?"((?:\.\.\/|[a-z0-9-]+\/)+[a-z]+\.roc)"\s*$/.exec(item);
    check(field && !edges.has(field[1]), name);
    const target = path.join(path.dirname(name), field[3]);
    check(field[2] ? entry && target === platform : app.test(target) || library.test(target), name);
    edges.set(field[1], target);
  }
  if (entry) check(edges.get("pf") === platform && [...edges.values()].some(file => app.test(file)), name);
  return { exposed, edges: [...new Set(edges.values())] };
}

export async function browserSources(root) {
  const base = await realpath(root);
  const cache = new Map();
  async function local(name, directory = false, limit = MAX_PACK) {
    const full = path.join(base, name);
    check(full.startsWith(base + "/") && await realpath(full) === full, name);
    const info = await lstat(full);
    check(directory ? info.isDirectory() : info.isFile() && info.size > 0 && info.size <= limit, name);
    return full;
  }
  async function read(name) {
    if (!cache.has(name)) {
      const bytes = new Uint8Array(await readFile(await local(name)));
      const format = name.endsWith(".wasm") ? "bytes" : "text";
      const file = { kind: "file", format, label: name, size: bytes.length, hash: digest(bytes), sources: [] };
      if (name.endsWith(".roc")) check(!/^\s*import\s+"/m.test(utf8.decode(bytes)), name);
      cache.set(name, { file, bytes });
    }
    return cache.get(name);
  }

  // The admission record can label the entry source by the Store UUID.
  // It never selects the filesystem path or any of the source bytes.
  return async function inventory(slug, storeId, expectedBuild) {
    check(typeof slug === "string" && /^[a-z0-9-]{1,128}$/.test(slug), "app");
    check(storeId === undefined || typeof storeId === "string" &&
      /^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/.test(storeId), "store");
    const dir = browserFolder(slug);
    const main = dir + "/web/main.roc";
    const compact = compactApps.has(slug) || slug === "rain-harvest-calc" || slug === "launchpad";
    let linkedHost = host;
    if (expectedBuild !== undefined || compact) {
      // The output is an admitted module and can exceed one graph pack.
      // Do not cache module buffers across a full registry.
      const output = dir + "/web/" + slug + "-web.wasm";
      const build = sha(await readFile(await local(output, false, defaultBudget.moduleBytes)));
      if (expectedBuild !== undefined) check(expectedBuild === build, output);
      // Only the final module digest selects the compact linked host.
      if (compact) linkedHost = dir + "/web/.review-host-" + build + ".wasm";
    }
    const records = new Map(), visiting = new Set();
    async function visit(name) {
      if (records.has(name)) return records.get(name).id;
      check(!visiting.has(name) && visiting.size + records.size < 256, name);
      visiting.add(name);
      const { file, bytes } = await read(name);
      const children = [];
      if (name === main || app.test(name) || library.test(name)) {
        const { exposed, edges } = imports(utf8.decode(bytes), name, name === main);
        children.push(...edges);
        const parent = path.dirname(name);
        const siblings = (await readdir(await local(parent, true))).filter(x => /^[A-Z]\w*\.roc$/.test(x)).sort();
        if (name !== main) check(exposed.every(x => siblings.includes(x + ".roc")), name);
        for (const sibling of siblings) children.push(path.join(parent, sibling));
        if (name === main) {
          children.push(dir + "/app.toml", dir + "/web/build.sh");
          // The catalog driver selects a fresh compiler cache per attempt.
          // Notes Wall is built separately by the player staging script.
          if (slug !== "notes-wall") children.push(web + "/build-apps.sh");
        }
      } else if (name === dir + "/app.toml") {
        // catalog.py also reads this app-local manifest for upstream
        // and vendor provenance. Do not follow links from the checkout.
        const cartridges = dir + "/cartridges";
        if ((await readdir(await local(dir, true))).includes("cartridges") &&
          (await readdir(await local(cartridges, true))).includes("manifest.json"))
          children.push(cartridges + "/manifest.json");
      } else if (name === dir + "/web/build.sh" && compactApps.has(slug)) {
        check(utf8.decode(bytes).trimEnd().endsWith("exec bash ../../../" + compactBuilder + " " + slug), name);
        children.push(compactBuilder);
      } else if (name === dir + "/web/build.sh" || name === "scripts/build-midway.sh" || name === compactBuilder) {
        if (name === dir + "/web/build.sh") check(!utf8.decode(bytes).includes(compactBuilder), name);
        if (name !== "scripts/build-midway.sh" && utf8.decode(bytes).includes("/scripts/build-midway.sh")) children.push("scripts/build-midway.sh");
        else {
          children.push("nix/roc-version", "examples/roc-toolchain.sh");
          if (slug !== "notes-wall") children.push("examples/wasm-size-budget.sh", "examples/wasm-size-budgets.txt");
        }
      } else if (name === "packages/id-sprites/Gallery.roc") {
        children.push(...["ensure-gallery.sh", "generate.mjs", "web/art.mjs", "web/assets.mjs", "web/codec.mjs"]
          .map(child => "packages/id-sprites/" + child));
      } else if (name === platform) children.push(linkedHost);
      else if (name === linkedHost) {
        if (linkedHost === host) children.push(web + "/build-host.sh");
        children.push(...["host/build.zig", "host/build.zig.zon", "host/src/host.zig", "host/src/roc_platform_abi.zig"]
          .map(child => web + "/" + child));
      }
      check(children.length <= 64, name);
      const dependencies = [];
      for (const child of children.sort()) dependencies.push(await visit(child));
      const object = structuredClone(file);
      if (name === main && storeId) object.label = "apps/" + storeId + "/web/main.roc";
      if (linkedHost !== host) {
        if (name === linkedHost) object.label = host;
        // Same Roc source, different platform dependency and identity.
        if (name === platform) object.sources = [...dependencies];
      }
      const id = descriptor(object);
      records.set(name, { id, path: name, file: object, bytes: bytes.slice(), dependencies: dependencies.sort() });
      visiting.delete(name);
      return id;
    }
    const source = await visit(main);
    const files = [...records.values()];
    const inputs = files.map(({ id, dependencies }) => ({ id, dependencies: [...dependencies] }));
    return { source, platform: records.get(platform).id, files, inputs };
  };
}

// Private release host only. Reproduce build-starter.sh's exact player index
// from a separately regenerated catalog.py roster and the approved build pins.
// Each pin still has to match a real output and its complete reviewed graph.
export async function browserRebuild({ root, registry }, pins, catalogSha256) {
  check(Array.isArray(registry), "registry");
  const ids = new Set(), entries = [];
  for (const row of registry) {
    const { id, service, version, sourcePath, sourceCommit } = row;
    check(typeof id === "string" && !ids.has(id) && typeof service === "boolean" &&
      !Object.hasOwn(row, "wasmSha256"), "registry");
    ids.add(id);
    if (service) continue;
    const pin = pins.get(id);
    check(pin && pin.id === id && pin.version === version && pin.revision === sourceCommit &&
      sourcePath === "pkgs/id/" + browserFolder(id) && typeof pin.app === "string" &&
      typeof pin.wasmSha256 === "string" && /^[a-f0-9]{64}$/.test(pin.wasmSha256), "registry");
    entries.push({ ...row, wasmSha256: pin.wasmSha256 });
  }
  check(entries.length > 0 && entries.length === pins.size && sha(JSON.stringify(entries)) === catalogSha256, "registry");
  const inventory = await browserSources(root);
  return async function verify(id, inputs) {
    const pin = pins.get(id);
    check(pin, "registry");
    const actual = await inventory(pin.id, pin.app, pin.wasmSha256);
    check(actual.source === pin.source && actual.platform === pin.platform &&
      actual.inputs.length === inputs.length, pin.id);
    // The publisher has already checked uniqueness and sorted each reviewed
    // edge list. The independent walk need not visit files in review order.
    const edges = new Map(inputs.map(item => [item.id, item.dependencies]));
    for (const { id, dependencies } of actual.inputs) {
      const expected = edges.get(id);
      check(expected?.length === dependencies.length &&
        dependencies.every((child, i) => child === expected[i]), pin.id);
    }
  };
}
