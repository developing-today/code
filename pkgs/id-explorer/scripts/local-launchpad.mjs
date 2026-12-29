// Run a prepared Launchpad on loopback, using only local storage.
import { replicaPackPath } from "../src/replica-sender.mjs";
import { receiptPath } from "../src/replica-receipts.mjs";
import { createRequire } from "node:module";
import { mkdir, readFile, realpath, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { extname, join, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";
import { releaseModules, root } from "./launchpad-release-bundle.mjs";

const require = createRequire(import.meta.url);
// Miniflare comes from the standalone miniflare package, not the
// wrangler-bundled copy (wrangler ban, #35124).
const { Miniflare, convertV4MiniflareOptions } = require("miniflare");
const types = { ".html": "text/html", ".mjs": "text/javascript", ".js": "text/javascript",
  ".css": "text/css", ".wasm": "application/wasm", ".json": "application/json", ".svg": "image/svg+xml",
  ".webmanifest": "application/manifest+json", ".png": "image/png", ".webp": "image/webp",
  ".jpg": "image/jpeg", ".ico": "image/x-icon", ".ftl": "text/plain", ".txt": "text/plain",
  ".woff2": "font/woff2", ".avif": "image/avif", ".gif": "image/gif", ".md": "text/markdown" };

function files(directory) {
  return async request => {
    const missing = () => new Response(null, { status: 404 });
    if (!["GET", "HEAD"].includes(request.method)) return missing();
    const path = new URL(request.url).pathname;
    if (!path.startsWith("/try/")) return missing();
    try {
      const name = decodeURIComponent(path.slice(5)) + (path.endsWith("/") ? "index.html" : "");
      if (name.includes("\\") || name.includes("\0") || name.split("/").some(p => p.startsWith("."))) return missing();
      const file = await realpath(resolve(directory, name));
      if (!file.startsWith(directory + sep)) return missing();
      const info = await stat(file);
      if (!info.isFile()) return missing();
      return new Response(request.method === "HEAD" ? null : await readFile(file), {
        headers: { "content-type": types[extname(file).toLowerCase()] || "application/octet-stream",
          "content-length": String(info.size) },
      });
    } catch { return missing(); }
  };
}

export async function launchLocal({ port = 8787, receipts, servePack, state = join(homedir(), ".local/share/id-launchpad") } = {}) {
  if (!Number.isSafeInteger(port) || port < 1024 || port > 65535)
    throw Error("Choose a port from 1024 to 65535");
  const directory = await realpath(join(root, "built/try")).catch(() => {
    throw Error("Missing built/try. Run bash build-starter.sh in the starter tools environment first.");
  });
  await mkdir(state, { recursive: true, mode: 0o700 });
  const storage = await realpath(state);
  if (storage === directory || storage.startsWith(directory + sep)) throw Error("Separate local state from assets");
  const host = "127.0.0.1", origin = "https://" + host + ":" + port;
  const entry = `
    import app from "./release.mjs";
    export { PublicLaunchpad, SuperWorld, CurrencyLedger } from "./release.mjs";
    export default { ...app, fetch(request, env, ctx) {
      const origin = ${JSON.stringify(origin)};
      if (new URL(request.url).origin !== origin ||
          (request.headers.has("Origin") && request.headers.get("Origin") !== origin))
        return new Response(null, { status: 403 });
      if (new URL(request.url).pathname === ${JSON.stringify(replicaPackPath)}) {
        if (!env.PRIVATE_PACK) return new Response(null, { status: 404 });
        return env.PRIVATE_PACK.fetch(request);
      }
      if (new URL(request.url).pathname === ${JSON.stringify(receiptPath)}) {
        if (!env.PRIVATE_RECEIPTS) return new Response(null, { status: 404 });
        return env.PRIVATE_RECEIPTS.fetch(request);
      }
      return app.fetch(request, env, ctx);
    } };
  `;
  const options = { host, port, https: true, cf: {}, liveReload: false,
    resourcePersistencePath: storage, isolatedResourcePersistencePath: storage,
    durableObjectsPersist: join(storage, "actors"), d1Persist: join(storage, "graph"),
    r2Persist: join(storage, "buckets"), cachePersist: join(storage, "cache"),
    workers: [{
      name: "local-launchpad", compatibilityDate: "2026-10-01", compatibilityFlags: ["nodejs_compat"],
      modules: [{ type: "ESModule", path: "loopback.mjs", contents: entry }, ...await releaseModules()],
      bindings: { VERSION: "local", RUN_ISSUER_ORIGIN: origin, SUPER_MOD_ACTORS: "" },
      outboundService: () => new Response("Unavailable offline", { status: 503 }),
      serviceBindings: { STARTER: files(directory),
        ...(servePack && { PRIVATE_PACK: servePack }),
        ...(receipts && { PRIVATE_RECEIPTS: receipts }) },
      durableObjects: {
        STORE: { className: "PublicLaunchpad", useSQLite: true },
        SUPER_WORLD: { className: "SuperWorld", useSQLite: true },
        LEDGER: { className: "CurrencyLedger", useSQLite: true },
      },
      d1Databases: { GRAPH: "local-graph" },
      r2Buckets: { GRAPH_BLOBS: "local-blobs", PACKAGES: "local-packages" },
    }],
  };
  const runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  try {
    await runtime.ready;
    return { runtime, origin };
  } catch (error) {
    await runtime.dispose();
    throw error;
  }
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  if (process.argv.length > 3) throw Error("Usage: node scripts/local-launchpad.mjs [port]");
  const { runtime, origin } = await launchLocal({
    port: process.argv[2] === undefined ? 8787 : Number(process.argv[2]),
    state: process.env.ID_LOCAL_STATE || undefined,
  });
  console.log("Local Launchpad " + origin + "/try/store/");
  let shuttingDown = false;
  function stop() {
    if (!shuttingDown) {
      shuttingDown = true;
      runtime.dispose().catch(() => { process.exitCode = 1; });
    }
  }
  process.once("SIGINT", stop);
  process.once("SIGTERM", stop);
}
