// Trusted packaging only. No network resolver, guest compiler, remote
// catalog, user state or app credentials are included in the payload.
import { readFile } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync, gunzipSync } from "node:zlib";
import { build } from "esbuild";
import { BUILTIN_SYSTEMS } from "./platforms/system-registry.mjs";

const root = dirname(fileURLToPath(import.meta.url));
const read = (path, encoding) => readFile(resolve(root, path), encoding);
const quote = value => JSON.stringify(value).replaceAll("<", "\\u003c");
const ids = BUILTIN_SYSTEMS.map(s => s.systemId);

// These two functions are serialized as reviewed inline code, with no eval
// or script creation. Re-entering the file drops any previous tasks, timers,
// unlocked library and active adapters before the new surface boots.
function offerConsole(privateShell) {
  const button = document.createElement("button");
  button.type = "button";
  button.id = "offline-cartridges";
  button.textContent = "Cartridges and notices";
  button.addEventListener("click", () => {
    // The private worker serves exactly the signed home URL. Keep the
    // selector in this history entry so reload requests that same URL.
    // A new document drops all unlocked state and any running guest.
    if (privateShell) history.replaceState({ offlineConsole: true }, "");
    else location.hash = "cartridges";
    location.reload();
  });
  document.body.append(button);
}

function openConsole(ids, files, markup, css, start, standalone) {
  const selected = location.hash.split("/")[1];
  let current = new URL("https://offline.invalid/try/system/" +
    (ids.includes(selected) ? selected : ids[0]) + "/");
  const cabinetLocation = current;
  const cabinetHistory = {
    pushState(_data, _label, url) {
      const next = new URL(url, current);
      if (next.origin !== current.origin || !next.pathname.startsWith("/try/system/"))
        throw Error("Outside the offline console");
      current.href = next.href;
    },
  };
  const preferences = new Map();
  const cabinetStorage = {
    getItem(key) { return preferences.get(key) ?? null; },
    setItem(key, value) { preferences.set(key, String(value)); },
    removeItem(key) { preferences.delete(key); },
  };
  const cabinetFetch = async (url, init) => {
    if (init?.method && init.method !== "GET" || !Object.hasOwn(files, url))
      return new Response(null, { status: 404 });
    const compressed = Uint8Array.from(atob(files[url]), c => c.charCodeAt(0));
    const stream = new Blob([compressed]).stream().pipeThrough(new DecompressionStream("gzip"));
    return new Response(stream);
  };
  document.title = "ID · Offline cartridges";
  document.head.querySelectorAll("style").forEach(node => node.remove());
  const style = document.createElement("style");
  style.textContent = css;
  document.head.append(style);
  document.body.removeAttribute("class");
  document.body.removeAttribute("style");
  document.body.dataset.state = "loading";
  document.body.innerHTML = markup;
  const back = document.getElementById("offline-return");
  back.hidden = standalone;
  back.addEventListener("click", () => {
    if (history.state?.offlineConsole === true) history.replaceState(null, "");
    else location.hash = "";
    location.reload();
  });
  const notices = document.getElementById("offline-notices");
  const source = document.getElementById("offline-source");
  const show = async url => {
    source.textContent = url ?? await (await cabinetFetch("/try/platforms/notices/THIRD_PARTY_NOTICES.md")).text();
    notices.showModal();
  };
  document.getElementById("offline-attribution").onclick = () => show();
  document.getElementById("offline-close").onclick = () => notices.close();
  const intercept = event => {
    const anchor = event.target.closest?.("a[href]");
    const link = anchor?.getAttribute("href");
    if (!link || link.startsWith("#") || link.startsWith("blob:") && anchor.hasAttribute("download")) return;
    event.preventDefault();
    if (link.startsWith("/try/system/")) {
      const id = link.split("/")[3];
      if (ids.includes(id)) {
        const select = document.getElementById("system-select");
        select.value = id;
        select.dispatchEvent(new Event("change", { bubbles: true }));
      }
    } else {
      // Retain source references as copyable text without opening a network tab.
      void show(link.endsWith("THIRD_PARTY_NOTICES.md") ? null : link);
    }
  };
  document.addEventListener("click", intercept, true);
  document.addEventListener("auxclick", intercept, true);
  start({ cabinetFetch, cabinetLocation, cabinetHistory, cabinetStorage });
}

async function makePayload() {
  const inventory = (await read("../id/cartridges/assets.txt", "utf8")).trim().split("\n");
  const files = Object.create(null);
  const adapters = new Set(BUILTIN_SYSTEMS.map(s => s.adapterModule.slice("pkgs/id-explorer/".length)));
  if (new Set(ids).size !== 25 || adapters.size !== 22 || ![...adapters].every(name => inventory.includes(name)))
    throw Error("Incomplete machine inventory");
  for (const path of inventory) {
    if (!/^platforms\/(?:notices|fixtures)\//.test(path)) continue;
    if (path.includes("..") || !/^[a-zA-Z0-9_./-]+$/.test(path)) throw Error("Bad machine asset path");
    const data = await read(path);
    const packed = gzipSync(data, { level: 9 });
    if (!data.length || !gunzipSync(packed).equals(data)) throw Error("Bad machine asset: " + path);
    files["/try/" + path] = packed.toString("base64");
  }
  const paths = Object.keys(files);
  if (paths.filter(p => p.endsWith("_core.wasm")).length !== 20 ||
      paths.filter(p => p.includes("/notices/") && p.endsWith(".json")).length !== 22 ||
      !files["/try/platforms/notices/THIRD_PARTY_NOTICES.md"])
    throw Error("Missing cartridge cores or licenses");

  const template = (await read("system/index.html", "utf8")).match(/<body[^>]*>([\s\S]*?)<\/body>/)?.[1];
  if (!template) throw Error("No console body");
  const markup = template
    .replace('<a class="nav-link" href="/try/super/">Super Arcade</a>',
      '<button id="offline-return" type="button">Return to library</button>')
    .replace('<a class="nav-link" href="/try/store/">Launchpad</a>',
      '<button id="offline-attribution" type="button">Licenses and sources</button>')
    .replace('href="/try/store/"', 'href="#"') +
    '<dialog id="offline-notices"><button type="button" id="offline-close">Close</button>' +
    '<pre style="max-width:80vw;white-space:pre-wrap;overflow-wrap:anywhere" id="offline-source"></pre></dialog>';
  const css = await read("system/system.css", "utf8");
  if (/\b(?:href|src)=["'](?!#)|<script\b/i.test(markup) || /@import|url\(/i.test(css) ||
      !markup.includes("offline-return") || !markup.includes("offline-attribution"))
    throw Error("Unexpected external machine resource");

  const adapterTable = [...adapters].map(path => {
    const relative = quote("../" + path);
    return "case " + relative + ": return import(" + relative + ");";
  }).join("\n");
  const result = await build({
    entryPoints: [resolve(root, "system/system.mjs")],
    platform: "browser", format: "iife", minify: true, metafile: true, write: false, bundle: true,
    define: {
      fetch: "cabinetFetch", "globalThis.fetch": "cabinetFetch",
      location: "cabinetLocation", history: "cabinetHistory",
      localStorage: "cabinetStorage", "globalThis.localStorage": "cabinetStorage",
      "import.meta.url": "undefined",
    },
    plugins: [{
      name: "offline-adapters",
      setup(builder) {
        // Diagnostic template strings in the cores spell the plural "import(s)".
        // Normalize just those messages *before* bundling. The final inline
        // script still rejects every import() expression, even nonliteral ones.
        builder.onLoad({ filter: /[/\\]platforms[/\\]adapters[/\\][a-z0-9-]+\.mjs$/ }, async ({ path }) => {
          const source = await readFile(path, "utf8");
          const contents = source.replace(
            /(\$\{(?:imports\.length|imps\.length|cntRes\.value|countRes\.value)\} (?:WASM |forbidden |runtime )?)import\(s\)/g,
            "$1imports",
          );
          return { contents, loader: "js", resolveDir: dirname(path) };
        });
        builder.onResolve({ filter: /^\/try\/player\/runtime\.mjs$/ }, () =>
          ({ path: resolve(root, "../id/examples/roc-web-wasm/web/runtime.mjs") }));
        builder.onLoad({ filter: /[/\\]system[/\\]system\.mjs$/ }, async () => {
          const source = await read("system/system.mjs", "utf8");
          if (source.split("await import(rel)").length !== 2) throw Error("Unexpected adapter loader");
          const contents = source.replace("await import(rel)", "await packagedAdapter(rel)") +
            "\nfunction packagedAdapter(path){switch(path){" + adapterTable +
            '}throw Error("Unknown packaged adapter");}\n';
          return { contents, loader: "js", resolveDir: resolve(root, "system") };
        });
      },
    }],
  });
  const code = result.outputFiles[0].text;
  if (result.outputFiles.length !== 1 || Object.values(result.metafile.outputs).some(o => o.imports.length))
    throw Error("Machine bundle has external dependencies");
  if (/\bimport\s*\(/i.test(code)) throw Error("Unbundled machine module");
  if (/<\/script/i.test(code)) throw Error("Unexpected closing script in machine bundle");
  return "(" + openConsole.toString() + ")(" +
    [ids, files, markup, css].map(quote).join(",") +
    ",({cabinetFetch,cabinetLocation,cabinetHistory,cabinetStorage})=>{" + code + "},";
}

let pending;
export async function withCartridges(application, { privateShell = false } = {}) {
  pending ??= makePayload();
  const selector = privateShell ? "history.state?.offlineConsole === true" :
    "/^#cartridges(?:\\/[a-z0-9-]+)?$/.test(location.hash)";
  return "if(" + selector + "){" +
    await pending + "false);}else{\n" + application + "\n;(" + offerConsole.toString() + ")(" + privateShell + ");}\n";
}

export async function cartridgeDocument() {
  pending ??= makePayload();
  return '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">' +
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' \'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; base-uri \'none\'; form-action \'none\'">' +
    '<title>ID · Offline cartridges</title><body><script>' + await pending + "true);</script></body>";
}
