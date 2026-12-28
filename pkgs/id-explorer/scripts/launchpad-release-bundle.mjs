// Compile the actual release entry, keeping the validator modules as Wasm.
// The same entry and imports serve the score fixture and the local host.
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { basename, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

export const root = fileURLToPath(new URL("../", import.meta.url));

export async function releaseModules() {
  const wasm = new Map();
  const catalogFile = resolve(root, "built/try/player/catalog.json");
  const catalog = await readFile(catalogFile, "utf8");
  const rows = JSON.parse(catalog);
  const { outputFiles } = await build({
    absWorkingDir: root, entryPoints: ["src/realms-release.ts"], bundle: true,
    format: "esm", write: false, external: ["cloudflare:*", "node:*"],
    plugins: [{ name: "compiled-release", setup(builder) {
      builder.onLoad({ filter: /catalog\.json$/ }, ({ path }) =>
        path === catalogFile ? { loader: "json", contents: catalog } : undefined);
      builder.onResolve({ filter: /\.wasm$/ }, async ({ path, resolveDir }) => {
        const name = basename(path);
        const contents = await readFile(resolve(resolveDir, path));
        if (name.endsWith("-web.wasm")) {
          const matches = rows.filter(row => row.id + "-web.wasm" === name && !row.service);
          if (matches.length !== 1 ||
              createHash("sha256").update(contents).digest("hex") !== matches[0].wasmSha256)
            throw Error("Missing or mismatched staged app " + name);
        }
        if (wasm.has(name)) throw Error("Duplicate release module " + name);
        wasm.set(name, { type: "CompiledWasm", path: name, contents });
        return { path: "./" + name, external: true };
      });
    } }],
  });
  return [{ type: "ESModule", path: "release.mjs", contents: outputFiles[0].text }, ...wasm.values()];
}
