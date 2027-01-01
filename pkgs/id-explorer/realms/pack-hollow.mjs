// Usage: node realms/pack-hollow.mjs DEST. DEST is the staged try directory.
import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { build } from "esbuild";

const [, , dir, ...extra] = process.argv;
if (!dir || extra.length || dir.startsWith("-")) throw Error("Usage: node realms/pack-hollow.mjs DEST");
const path = resolve(dir, "realms");
const text = name => readFile(resolve(path, name), "utf8");
const wasm = (await readFile(resolve(path,"hollow.wasm"))).toString("base64");
const source = await text("hollow.mjs");
const fetchWasm = 'await fetch("./hollow.wasm")';
if (!source.includes(fetchWasm)) throw Error("Missing Bell Hollow Wasm entry");
const js = source.replace(fetchWasm, () =>
  'new Response(Uint8Array.from(atob("' + wasm + '"), c => c.charCodeAt(0)))');
const { outputFiles } = await build({
  stdin: { contents: js, resolveDir: path }, bundle: true, minify: true, platform: "browser",
  format: "esm", write: false, legalComments: "inline",
});
const origin = "https://id-launchpad.developing-today.workers.dev/try/";
// The hosted page uses a same-origin icon under the Worker's image
// policy. The download must carry that same icon without network access.
const icon = encodeURIComponent(await text("hollow.svg"));
let html = (await text("hollow.html"))
  .replace('href="./hollow.svg"', () => 'href="data:image/svg+xml,' + icon + '"')
  .replace('<script type="module" src="./hollow.mjs"></script>', () => '<script type="module">' + outputFiles[0].text + '</script>')
  .replaceAll('href="./expedition.html"', 'href="' + origin + 'realms/expedition.html"')
  .replaceAll('href="./"', 'href="' + origin + 'realms/"')
  .replaceAll('href="../player/', 'href="' + origin + 'player/')
  .replace(/<a\s+id="offline"[^>]*>[^<]*<\/a\s*>/, "");
for (const file of ["hollow.css","town-panel.css"]) {
  const css = await text(file);
  const tag = /<link\s+rel="stylesheet"\s+href="\.\/([^"]+)"\s*\/?>/g;
  let embedded = false;
  html = html.replace(tag, (match, href) => {
    if (href !== file) return match;
    embedded = true;
    return "<style>" + css + "</style>";
  });
  if (!embedded) throw Error("Missing Bell Hollow stylesheet " + file);
}
if (html.includes('src="./') || html.includes('href="./')) throw Error("Unbundled Bell Hollow asset");
await writeFile(resolve(dir, "hollow.download"), html);
