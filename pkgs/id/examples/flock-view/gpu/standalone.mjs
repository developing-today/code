// Usage: bun standalone.mjs NEW_FILE.html. Creates one file and never replaces it.
// Bundles `bench.mjs` and `../../flock-roc/migration.flock` into a standalone HTML
// page; invokes no Wasm32 guest ABI exports (`../../roc-web-wasm/ABI.md`,
// `../../roc-world/ABI.md`) directly.
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";

const file = process.argv[2];
if (process.argv.length !== 3 || !file.endsWith(".html")) {
  throw new Error("Usage: bun standalone.mjs NEW_FILE.html");
}
const read = name => readFileSync(new URL(name, import.meta.url), "utf8");
const trace = read("../../flock-roc/migration.flock");
const page = read("index.html");
const build = await Bun.build({
  entrypoints: [import.meta.dir + "/bench.mjs"], target: "browser", format: "esm", minify: true,
});
if (!build.success || build.outputs.length !== 1) throw new AggregateError(build.logs, "Cannot bundle probe");
const source = await build.outputs[0].text();
const tag = '<script type="module" src="./bench.mjs"></script>';
if (trace.includes("<") || /<\/script/i.test(source) || !page.includes(tag)) throw new Error("Unexpected markup");
const digest = createHash("sha256").update(source).digest("base64");
const policy = `<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'sha256-${digest}'; style-src 'unsafe-inline'; connect-src blob:">`;
const html = page.replace('<meta charset="utf-8">', '<meta charset="utf-8">\n' + policy)
  .replace(tag, () => `<script id="plan" type="text/plain">${trace}</script>
<script type="module">${source}</script>`);
writeFileSync(file, html, { flag: "wx" });
console.log(createHash("sha256").update(html).digest("hex"), file);
