// Usage: node portable.mjs OUTPUT_DIRECTORY (prepared static /try/ tree).
// Embed only the initial forms and program bytes, never browser state.
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { everyday } from "./src/everyday.mjs";
import { offlinePlayer } from "./offline-player.mjs";

if (process.argv.length !== 3 || !/^\.\/starter-stage\.[a-zA-Z0-9]+\/try$/.test(process.argv[2])) {
  console.error("usage: node portable.mjs ./starter-stage.<id>/try");
  process.exit(2);
}
const dir = process.argv[2];
const read = (name, encoding) => readFile(join(dir, name), encoding);
const wasm = {};
for (const name of everyday) {
  wasm[name] = await read(name + ".wasm", "base64");
}
const bundle = await build({
  entryPoints: [join(dir, "app.mjs")], format: "iife", bundle: true, minify: true,
  write: false, define: { EMBEDDED_APPS: JSON.stringify(wasm) },
});
const css = await read("style.css", "utf8");
const page = (await read("index.html", "utf8"))
  .replace(/<link rel="stylesheet" href="\.\/style\.css"\s*\/?>/, () =>
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\' \'wasm-unsafe-eval\'; style-src \'unsafe-inline\'; form-action \'none\'; base-uri \'none\'">' +
    "<style>" + css + "</style>")
  .replace('<script type="module" src="./app.mjs"></script>', "")
  .replace(/<header>[\s\S]*?<\/header>/, "<header><strong>ID · Everyday apps</strong>Offline edition</header>")
  .replace(/<nav class="utilities"[^>]*>[\s\S]*?<\/nav\s*>/, "")
  .replace(/<p id="inspect-csv">[\s\S]*?<\/p>/, "")
  .replace(/<noscript\s*>[\s\S]*?<\/noscript\s*>/, "<noscript>Enable JavaScript to use this file.</noscript>")
  .replace(/<section aria-labelledby="explore">[\s\S]*?<\/section>/, "")
  .replace("</body>", () => "<script>" + bundle.outputFiles[0].text + "</script></body>");
if (/\b(?:href|src)="(?!#)/.test(page)) throw new Error("Unexpected external link in offline edition");
await writeFile(join(dir, "everyday.download"), page);

// Table Workshop is also distributed as one self-contained file. It
// includes the bundled sample and local parser, never imported user data.
const tableBundle = await build({
  entryPoints: [join(dir, "tables/app.mjs")], format:"iife", bundle:true, minify:true, write:false,
});
const tableCss = await read("tables/workshop.css", "utf8");
const workshop = (await read("tables/index.html", "utf8"))
  .replace(/<header>[\s\S]*?<\/header>/, "<header><strong>ID · Table Workshop</strong>Offline edition</header>")
  .replace(/<p id="get-offline">[\s\S]*?<\/p>/, "")
  .replace('<link rel="stylesheet" href="./workshop.css" />', () =>
    '<meta http-equiv="Content-Security-Policy" content="default-src \'none\'; script-src \'unsafe-inline\'; style-src \'unsafe-inline\'; form-action \'none\'; base-uri \'none\'">' +
    "<style>" + tableCss + "</style>")
  .replace('<script type="module" src="./app.mjs"></script>', "")
  .replace("</body>", () => "<script>" + tableBundle.outputFiles[0].text + "</script></body>");
if (/\b(?:href|src)="(?!#)/.test(workshop)) throw new Error("Unexpected external link in offline workshop");
await writeFile(join(dir,"tables.download"),workshop);

// Use the staged player and its exact compiled game set. No third-party
// catalog entries, identity code, live rooms or external URLs travel with it.
const { midway } = await import("../id/examples/roc-web-wasm/web/midway.mjs");
const { boardGames } = await import("./player/boards.mjs");
const catalog = JSON.parse(await read("player/catalog.json","utf8"));
const games = catalog.filter(g=>midway.has(g.id));
if (games.length !== midway.size) throw new Error("Incomplete Midway catalog");
const modules = {};
// Generate the gallery from real starting positions without loading every
// game into a phone's memory. Use a fixed seed, never a user's saved state.
const { WebWasmApp } = await import("../id/examples/roc-web-wasm/web/runtime.mjs");
const openings = {};
for (const {id} of games) {
  const bytes = await read("player/apps/"+id+"-web.wasm");
  modules[id] = bytes.toString("base64");
  const guest = await WebWasmApp.instantiate(bytes,0n);
  openings[id] = id==="loomdeep" ? guest.records() : guest.view();
}
for (const {id} of catalog.filter(g=>boardGames.has(g.id) || g.id==='cloud-cobbler')) {
  const guest = await WebWasmApp.instantiate(await read("player/apps/"+id+"-web.wasm"),0n);
  openings[id] = guest.records();
}
await writeFile(join(dir,"player/club/openings.mjs"),"export default "+JSON.stringify(openings)+";\n");
const arcade = await build({
  entryPoints:[join(dir,"player/player.mjs")], format:"iife", bundle:true, minify:true,
  write:false, define:{MIDWAY_EDITION:JSON.stringify({catalog:games,wasm:modules})},
});
const playerCss = await read("player/player.css","utf8");
const shell = offlinePlayer(await read("player/index.html","utf8"))
  .replace("</head>",()=>`<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'">
    <style>*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:16px system-ui}
    ${playerCss}</style></head>`)
  .replace("</body>",()=>"<script>"+arcade.outputFiles[0].text+"</script></body>");
if (/\b(?:href|src)="/.test(shell.split("<script>")[0])) throw new Error("External Midway resource");
await writeFile(join(dir,"midway.download"),shell);
