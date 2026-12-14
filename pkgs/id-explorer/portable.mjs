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
const { plays, seeds } = await import("./legacy-plays.mjs");
const { routes, replayKeys } = await import("../id/examples/roc-web-wasm/test/playthroughs.mjs");
const tapes = new Map(routes.map(([id,tape])=>[id,Array.from(tape)]));
const ids = new Set([...midway.keys(),...Object.keys(plays)]);
const games = JSON.parse(await read("player/catalog.json","utf8")).filter(g=>ids.has(g.id));
if (games.length !== ids.size) throw new Error("Incomplete game catalog");
const modules = {};
// Capture the same deterministic turns used by the host tests. Bundle the
// rendered guest views, never a player's saved game or a browser screenshot.
const { WebWasmApp, parseTickIntervals } = await import("../id/examples/roc-web-wasm/web/runtime.mjs");
const openings = {}, scenes = {};
for (const {id} of games) {
  const bytes = await read("player/apps/"+id+"-web.wasm");
  modules[id] = bytes.toString("base64");
  const guest = await WebWasmApp.instantiate(bytes,BigInt(seeds[id] ?? 0));
  const capture = ()=>id==="loomdeep" ? guest.records() :
    midway.has(id) ? guest.view() : {view:guest.view(),state:guest.records()};
  const frames = new Map();
  function record() {
    const value=capture();
    frames.set(JSON.stringify(value),value);
  }
  record();
  let now = 0;
  for(const cmd of replayKeys(guest,tapes.get(id) ?? plays[id])) {
    if (cmd==="." && midway.has(id)) {
      const [interval]=parseTickIntervals(guest.wants());
      now += interval;
      guest.sendHostEvent({cap:"time.tick",interval,now});
    } else if (cmd.startsWith('{"cap":')) guest.sendHostEvent(JSON.parse(cmd));
    else guest.update(1,cmd);
    record();
  }
  const list=[...frames.values()];
  console.log("Preview",id,list.length,"distinct positions");
  if(list.length<2) throw new Error("No visible moves in "+id);
  const last=list.length-1;
  // Keep three screens with room between positions, including the opening.
  scenes[id]=[...new Set([0,Math.ceil(last*.42),Math.ceil(last*.8)])].map(i=>list[i]);
  openings[id]=list[0];
}
await writeFile(join(dir,"player/club/openings.mjs"),"export const scenes="+JSON.stringify(scenes)+
  ";\nexport default Object.fromEntries(Object.entries(scenes).map(([k,v])=>[k,v[0]]));\n");
const arcade = await build({
  entryPoints:[join(dir,"player/player.mjs")], format:"iife", bundle:true, minify:true,
  write:false, define:{MIDWAY_EDITION:JSON.stringify({catalog:games,wasm:modules})},
});
const playerCss = await read("player/player.css","utf8")+"\n"+await read("player/boards.css","utf8");
const shell = offlinePlayer(await read("player/index.html","utf8"))
  .replace("</head>",()=>`<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'">
    <style>*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:16px system-ui}
    ${playerCss}</style></head>`)
  .replace("</body>",()=>"<script>"+arcade.outputFiles[0].text+"</script></body>");
if (/\b(?:href|src)="/.test(shell.split("<script>")[0])) throw new Error("External Midway resource");
await writeFile(join(dir,"midway.download"),shell);
