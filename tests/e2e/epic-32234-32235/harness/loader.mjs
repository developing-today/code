// Node 22 registerHooks loader enabling direct opaque-box import of Worker
// TypeScript sources that use extensionless relative imports (e.g. ./policy).
// Uses only Node stdlib (node:module, node:fs, node:path, node:url).

import { existsSync } from "node:fs";
import { registerHooks } from "node:module";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

let installed = false;

export function installTsExtensionLoader() {
  if (installed) return;
  installed = true;
  registerHooks({
    resolve(specifier, context, nextResolve) {
      if (
        specifier.startsWith(".") &&
        context.parentURL &&
        context.parentURL.startsWith("file://") &&
        !/\.[cm]?[jt]s$/.test(specifier)
      ) {
        const parentDir = dirname(fileURLToPath(context.parentURL));
        const tsCandidate = resolve(parentDir, `${specifier}.ts`);
        if (existsSync(tsCandidate)) {
          return { url: pathToFileURL(tsCandidate).href, shortCircuit: true };
        }
        const indexCandidate = resolve(parentDir, specifier, "index.ts");
        if (existsSync(indexCandidate)) {
          return { url: pathToFileURL(indexCandidate).href, shortCircuit: true };
        }
      }
      return nextResolve(specifier, context);
    },
  });
}

installTsExtensionLoader();
